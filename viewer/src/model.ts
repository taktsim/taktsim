// The model as the drawing sees it, read from the canonical model document.
import type { Component, ModelDocument, StationStop } from './generated/model.ts';

export type ComponentType = Component['type'];

export interface Part {
  readonly index: number;
  readonly id: string;
  readonly type: ComponentType;
  readonly document: Component;
  /** Places of a Buffer, or units a station works on at once. */
  readonly capacity: number;
  /** The Line it belongs to, or -1. */
  readonly line: number;
  /** The stations of a Line. */
  readonly stations: readonly number[];
  /** Seconds between two advances of a Line; 0 without a takt. */
  readonly takt: number;
  /** Index into `Model.materials` of what a Source creates or an Assembly makes, or -1. */
  readonly makes: number;
  /** Its kinds of stop, as `StateTrack.stop` numbers them. */
  readonly stops: readonly StationStop[];
  /** How many people a group has; 0 for everything else. */
  readonly people: number;
  /** How many pieces there are of an Equipment; 0 for everything else. */
  readonly pieces: number;
  /** Which unit of a Buffer leaves next: the first or the last that came, or `null` where more than that decides. */
  readonly leaves: 'first' | 'last' | null;
}

export interface Flow {
  readonly from: number;
  readonly to: number;
  /** An Inspection sends back what must be worked on again. */
  readonly rework: boolean;
}

export interface Need {
  readonly material: number;
  readonly quantity: number;
}

/** From a moment of the run on, in seconds since its start, local time is that moment plus `zero`, in seconds since 1970. */
export interface Offset {
  readonly from: number;
  readonly zero: number;
}

export interface Model {
  readonly name: string;
  /** How local time follows from the time of the run, by `from`; empty for a model without `experiment.start`. */
  readonly local: readonly Offset[];
  readonly parts: readonly Part[];
  readonly byId: ReadonlyMap<string, Part>;
  readonly flows: readonly Flow[];
  /** Materials and products by name; a model without any has one entry, ''. */
  readonly materials: readonly string[];
  /** For each material the shape it is drawn with: 0 to 3 for what is bought, 4 to 6 for what is built. */
  readonly shapes: readonly number[];
  /** For each material its parts list; empty for what is bought. */
  readonly needs: readonly (readonly Need[])[];
  /** Whether any Source gives its units variants. */
  readonly variants: boolean;
}

const SECONDS: Readonly<Record<string, number>> = { ms: 0.001, s: 1, min: 60, h: 3600, d: 86400 };

/** The number at the start of a quantity such as `20 parts`. */
export const count = (text: string | undefined, otherwise: number): number =>
  text === undefined ? otherwise : Number.parseFloat(text);

/** Seconds of a duration such as `1.5min`. */
export function seconds(text: string): number {
  const match = /^([\d.eE+-]+?)\s*(ms|min|s|h|d)$/.exec(text.trim());
  const unit = match?.[2];
  return match === null || unit === undefined ? Number.NaN : Number(match[1]) * SECONDS[unit]!;
}

/** An instant as the model writes it, such as `2026-03-02T06:00:00+01:00`, and its offset from UTC; both in seconds. */
function instant(text: string): { readonly utc: number; readonly offset: number } {
  const [, date, time, fraction, sign, hours, minutes] = /^(.{10}).(.{8})(\.\d+)?(?:[Zz]|([+-])(\d\d):(\d\d))$/.exec(
    text,
  )!;
  const offset = sign === undefined ? 0 : (sign === '-' ? -60 : 60) * (Number(hours) * 60 + Number(minutes));
  return { utc: Date.parse(`${date!}T${time!}Z`) / 1000 + Number(fraction ?? 0) - offset, offset };
}

/** The offsets of a run: the one its start is written with, then each of `offset_changes`. */
function offsets(experiment?: ModelDocument['experiment']): Offset[] {
  const { start, offset_changes: changes = [] } = experiment ?? {};
  if (start === undefined) return [];
  const begin = instant(start);
  return [begin, ...changes.map(instant)].map(({ utc, offset }) => ({
    from: utc - begin.utc,
    zero: begin.utc + offset,
  }));
}

/** What a sum of fractions of a second leaves. */
const SAME = 1e-7;

/** The local time at a moment of the run, in seconds since 1970 as if it were UTC; `null` in a model without a start. */
export function localAt(local: readonly Offset[], time: number): number | null {
  const offset = local.findLast(({ from }) => from <= time + SAME) ?? local[0];
  return offset === undefined ? null : offset.zero + time + SAME;
}

const ends = (end: string | readonly string[]): readonly string[] => (typeof end === 'string' ? [end] : end);

function* edges(document: ModelDocument): Generator<[string, string]> {
  for (const entry of document.flow ?? []) {
    if (Array.isArray(entry)) {
      for (let i = 1; i < entry.length; i++) yield [entry[i - 1] as string, entry[i] as string];
      continue;
    }
    const edge = entry as { from: string | string[]; to?: string | string[]; split?: Record<string, string> };
    for (const from of ends(edge.from))
      for (const to of ends(edge.to ?? Object.keys(edge.split ?? {}))) yield [from, to];
  }
}

/** Reads a model document that the loader has accepted; `materials` are its materials and products as the recording numbers them. */
export function readModel(document: ModelDocument, materials: readonly string[]): Model {
  const components = document.components ?? [];
  const products = new Map((document.products ?? []).map((product) => [product.id, product.bom] as const));
  const number = new Map(materials.map((id, i) => [id, i]));
  const needs = materials.map((id) =>
    (products.get(id) ?? []).map((line) => ({
      material: number.get(line.material) ?? -1,
      quantity: count(line.qty, 1),
    })),
  );

  const index = new Map(components.map((component, i) => [component.id, i]));
  const at = (id: string): number => index.get(id) ?? -1;
  const lineOf = new Map<string, number>();
  for (const component of components)
    if (component.type === 'Line') for (const id of component.stations) lineOf.set(id, at(component.id));

  // Several edges, a split or a choice give units a target of their own; a rule at the station replaces the Buffer's
  // discipline (ADR-0023); an Assembly of several materials asks for the one it lacks.
  const leaves = (component: Component): Part['leaves'] => {
    if (component.type !== 'Buffer' || component.discipline === 'priority') return null;
    let edgesOut = 0;
    for (const entry of document.flow ?? []) {
      const chain = Array.isArray(entry);
      const from = chain ? entry.slice(0, -1) : ends((entry as { from: string | string[] }).from);
      if (!from.includes(component.id)) continue;
      edgesOut++;
      if (!chain && Object.keys(entry).some((key) => key !== 'from' && key !== 'to')) return null;
    }
    if (edgesOut > 1) return null;
    for (const [from, to] of edges(document)) {
      if (from !== component.id) continue;
      const target = components[at(to)];
      if (document.control?.dispatch?.[to] !== undefined) return null;
      if (target?.type === 'Assembly' && (products.get(target.produces)?.length ?? 0) > 1) return null;
    }
    return component.discipline === 'lifo' ? 'last' : 'first';
  };

  const parts = components.map((component, i): Part => {
    const makes =
      component.type === 'Source' ? component.material : component.type === 'Assembly' ? component.produces : undefined;
    return {
      index: i,
      id: component.id,
      type: component.type,
      document: component,
      capacity: 'capacity' in component ? count(component.capacity, 1) : 1,
      line: lineOf.get(component.id) ?? -1,
      stations: component.type === 'Line' ? component.stations.map(at) : [],
      takt: component.type === 'Line' && component.takt !== undefined ? seconds(component.takt) : 0,
      makes: makes === undefined ? -1 : (number.get(makes) ?? -1),
      stops: 'stops' in component ? (component.stops ?? []) : [],
      people: component.type === 'Operator' ? component.people : 0,
      pieces: component.type === 'Equipment' ? component.count : 0,
      leaves: leaves(component),
    };
  });

  const flows: Flow[] = [...edges(document)].map(([from, to]) => ({ from: at(from), to: at(to), rework: false }));
  for (const part of parts) {
    const back = part.document.type === 'Inspection' ? part.document.rework_to : undefined;
    if (back === undefined) continue;
    const to = at(back);
    const known = flows.findIndex((flow) => flow.from === part.index && flow.to === to);
    if (known >= 0) flows.splice(known, 1);
    flows.push({ from: part.index, to, rework: true });
  }

  return {
    name: document.model.name,
    local: offsets(document.experiment),
    parts,
    byId: new Map(parts.map((part) => [part.id, part])),
    flows,
    materials: materials.length > 0 ? materials : [''],
    shapes: materials.length > 0 ? shapes(needs) : [5],
    needs: materials.length > 0 ? needs : [[]],
    variants: components.some((component) => component.type === 'Source' && component.variants !== undefined),
  };
}

/** What is built looks bigger with each level; of what is bought, what many go into one product is small. */
function shapes(needs: readonly (readonly Need[])[]): number[] {
  const level = (material: number): number =>
    1 + needs[material]!.reduce((deepest, need) => Math.max(deepest, level(need.material)), 0);
  const most = needs.map(() => 1);
  for (const list of needs)
    for (const need of list) most[need.material] = Math.max(most[need.material]!, need.quantity);
  return needs.map((list, material) => {
    if (list.length > 0) return Math.min(6, 2 + level(material));
    return most[material]! >= 4 ? 0 : most[material]! >= 2 ? 1 : 2;
  });
}

/** Whether a finished unit leaves this station only when its Line moves. Without a takt each station passes on by itself. */
export const movesWithLine = (model: Model, part: Part): boolean =>
  part.type !== 'Source' && (model.parts[part.line]?.takt ?? 0) > 0;
