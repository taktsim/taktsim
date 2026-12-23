// One run that arrives in blocks, and the tracks around the moment shown.
import { movesWithLine, readModel } from '../model.ts';
import type { Model } from '../model.ts';
import type { ModelDocument } from '../generated/model.ts';
import { pathKey, WAIT_REASONS } from '../run.ts';
import type { ComponentTrack, Recording, StateTrack, StationState, Tracks, VisitEnd, Wait } from '../run.ts';
import { lastAt, noTime } from '../tracks.ts';
import * as blocks from './blocks.ts';
import { Overview } from './overview.ts';

export interface Header {
  run: number;
  build?: string;
  file: string | null;
  seed: number | null;
  /** Seconds. */
  horizon: number;
  doc: ModelDocument;
  /** The names of the states of each component; empty for one without. */
  states: string[][];
  variants: string[];
  materials: string[];
  orders: string[];
}

/** The longest a unit glides, in seconds of the run: the tracks reach at least so far back. */
export const LOOK_BACK = 13;
/** Blocks that stay unpacked while the run plays on. */
const MOST_BLOCKS = 9;
/** Blocks a jump unpacks before the one it lands in. A run that does very much in few seconds shows a shorter trail. */
const BLOCKS_BACK = 5;
const NANO = 1e-9;

/** A unit that is in the line at the end of the tracks. */
interface Living {
  component: number;
  visit: number;
  unit: number;
  cycle: number;
}

interface Building extends Tracks {
  first: number;
  last: number;
  living: Map<number, Living>;
}

export class BlockRecording implements Recording {
  readonly run: number;
  readonly seed: number | null;
  readonly horizon: number;
  readonly file: string | null;
  readonly model: Model;
  readonly names: Recording['names'];
  readonly overview: Overview;
  end = 0;
  complete = false;
  #packed: Uint8Array[] = [];
  #starts: number[] = [];
  #surveyed = 0;
  /** How many blocks have come since the header came last. */
  #came = 0;
  #tracks: Building | null = null;
  readonly #states: readonly (readonly string[])[];

  constructor(header: Header) {
    this.run = header.run;
    this.seed = header.seed;
    this.horizon = header.horizon;
    this.file = header.file;
    this.model = readModel(header.doc, header.materials);
    this.names = { material: header.materials, variant: header.variants, order: header.orders };
    this.#states = header.states;
    this.overview = new Overview(this.model, header.states, header.horizon);
  }

  /** The same run comes from its start once more: the blocks that are here already are passed over. */
  again(): void {
    this.#came = 0;
  }

  add(bytes: Uint8Array): void {
    const { index, start, end } = blocks.peek(bytes);
    const known = this.#starts[this.#came];
    if (index !== this.#came || (known !== undefined && known !== start))
      throw new Error(`block ${String(index)} came as number ${String(this.#came)}`);
    this.#came++;
    if (known !== undefined) return;
    this.#packed.push(bytes);
    this.#starts.push(start);
    this.end = end;
  }

  /** Reads one more block into the overview, if one waits; `false` when there is none. */
  survey(): boolean {
    const next = this.#packed[this.#surveyed];
    if (next === undefined) return false;
    this.#surveyed++;
    this.overview.add(next);
    return true;
  }

  at(time: number): Tracks | null {
    if (this.#packed.length === 0 || time > this.end) return null;
    const last = Math.max(0, lastAt(this.#starts, time));
    let tracks = this.#tracks;
    // Playing on adds a block; a jump back, a long one forward, or too many blocks start again.
    const fits = tracks !== null && tracks.last <= last && last - tracks.last <= 1 && last - tracks.first < MOST_BLOCKS;
    const back = Math.max(0, last - BLOCKS_BACK, lastAt(this.#starts, time - LOOK_BACK));
    const covered = tracks !== null && tracks.last === last && tracks.first <= back;
    if (tracks === null || (!covered && !(fits && tracks.last < last))) {
      tracks = this.#begin(back);
      this.#tracks = tracks;
    }
    while (tracks.last < last) this.#append(tracks, blocks.decode(this.#packed[tracks.last + 1]!));
    return tracks;
  }

  #begin(index: number): Building {
    const block = blocks.decode(this.#packed[index]!);
    const { full } = block;
    const moment = blocks.moments(block.origin);
    const column = (name: keyof typeof blocks.FULL): Float64Array => full[blocks.FULL[name]]!;
    const tracks: Building = {
      from: block.start,
      till: block.end,
      first: index,
      last: index,
      components: [],
      units: { material: [], variant: [], orders: [] },
      passes: new Map(this.model.flows.map((flow) => [pathKey(flow.from, flow.to), []])),
      living: new Map(),
    };
    let time = 0;
    let row = 0;
    let cycle = 0;
    let wait = 0;
    this.model.parts.forEach((part, i) => {
      const states = this.#states[i]!;
      const since = moment(-column('since')[i]!);
      const working = column('working')[i]! > 0;
      const state = states[column('state')[i]!];
      const begin = <S extends string>(): StateTrack<S> => ({
        at: [since],
        state: [state as S],
        since: [since],
        working: [working],
      });
      const before = noTime();
      states.forEach((name, k) => {
        if (part.type !== 'Line' && part.type !== 'ShiftCalendar')
          before[this.#station(i, name)] += column('times')[time + k]! * NANO;
      });
      time += states.length;
      const advance = column('advance')[i]!;
      const component: ComponentTrack = {
        station: null,
        line: part.type === 'Line' ? begin() : null,
        calendar: part.type === 'ShiftCalendar' ? begin() : null,
        before,
        waits: { at: [block.start], wait: [readWait(block.waits, wait)] },
        visits: { arrived: [], left: [], leftMax: [], unit: [], from: [], end: [] },
        cycles: { start: [], work: [], done: [], end: [], unit: [] },
        deliveredBefore: column('delivered')[i]!,
        scrappedBefore: column('scrapped')[i]!,
        advances: advance > 0 ? [moment(1 - advance)] : [],
      };
      wait += 2 + block.waits[wait + 1]!;
      if (state !== undefined && component.line === null && component.calendar === null)
        component.station = { at: [since], state: [this.#station(i, state)], since: [since], working: [working] };
      tracks.components.push(component);
      for (let k = 0; k < column('units')[i]!; k++, row++) {
        const unit = tracks.units.material.length;
        tracks.units.material.push(column('material')[row]!);
        tracks.units.variant.push(column('variant')[row]!);
        const order = column('order')[row]!;
        tracks.units.orders.push(order > 0 ? [order] : []);
        const living: Living = { component: i, visit: component.visits.arrived.length, unit, cycle: -1 };
        tracks.living.set(column('unit')[row]!, living);
        arrive(component, moment(-column('arrived')[row]!), unit, column('from')[row]! - 1);
        if (column('hasCycle')[row]! > 0) {
          const values = column('cycle');
          living.cycle = component.cycles.start.length;
          startCycle(component, moment(-values[cycle]!), values[cycle + 1]! * NANO, values[cycle + 2]! * NANO, unit);
          cycle += 3;
        }
      }
    });
    for (let i = 0; i < block.orders.length; i += 2)
      tracks.units.orders[tracks.living.get(block.orders[i]!)!.unit]!.push(block.orders[i + 1]!);
    this.#apply(tracks, block);
    return tracks;
  }

  #append(tracks: Building, block: blocks.Block): void {
    tracks.last = block.index;
    tracks.till = block.end;
    this.#apply(tracks, block);
  }

  #apply(tracks: Building, block: blocks.Block): void {
    const { components, units, living } = tracks;
    // The first visit of each component whose end changed: `leftMax` is rebuilt from there.
    const changed = new Map<ComponentTrack, number>();
    const leave = (unit: Living, time: number, end: VisitEnd): void => {
      const component = components[unit.component]!;
      component.visits.left[unit.visit] = time;
      component.visits.end[unit.visit] = end;
      changed.set(component, Math.min(changed.get(component) ?? Infinity, unit.visit));
      if (unit.cycle >= 0 && component.cycles.end[unit.cycle] === Infinity) component.cycles.end[unit.cycle] = time;
      unit.cycle = -1;
    };
    blocks.eachChange(block, (table, columns, row, time) => {
      const first = columns[1]![row]!;
      switch (table) {
        case blocks.STATE: {
          const component = components[first]!;
          const name = this.#states[first]![columns[2]![row]!]!;
          const track: StateTrack<string> | null = component.station ?? component.line ?? component.calendar;
          if (track === null) break;
          const state = component.station === null ? name : this.#station(first, name);
          const i = track.state.length - 1;
          track.since.push(track.state[i] === state ? track.since[i]! : time);
          track.at.push(time);
          track.state.push(state);
          track.working.push(columns[3]![row]! > 0);
          break;
        }
        case blocks.MOVE: {
          const to = columns[2]![row]!;
          let unit = living.get(first);
          let from = -1;
          if (unit === undefined) {
            unit = { component: to, visit: 0, unit: units.material.length, cycle: -1 };
            living.set(first, unit);
            units.material.push(0);
            units.variant.push(0);
            units.orders.push([]);
          } else {
            from = unit.component;
            leave(unit, time, 'moved');
            tracks.passes.get(pathKey(from, to))?.push(time);
          }
          unit.component = to;
          unit.visit = components[to]!.visits.arrived.length;
          arrive(components[to]!, time, unit.unit, from);
          break;
        }
        case blocks.ATTRIBUTES: {
          const { unit } = living.get(first)!;
          units.variant[unit] = columns[2]![row]!;
          units.material[unit] = columns[3]![row]!;
          const order = columns[4]![row]!;
          units.orders[unit] = order > 0 ? [order, ...units.orders[unit]!.slice(1)] : [];
          break;
        }
        case blocks.FURTHER_ORDER:
          units.orders[living.get(first)!.unit]!.push(columns[2]![row]!);
          break;
        case blocks.WAIT: {
          const { waits } = components[first]!;
          waits.at.push(time);
          const from = row > 0 ? columns[3]![row - 1]! : 0;
          waits.wait.push(asWait(columns[2]![row]!, columns[4]!.subarray(from, columns[3]![row])));
          break;
        }
        case blocks.CYCLE_START: {
          const unit = living.get(first)!;
          const component = components[unit.component]!;
          unit.cycle = component.cycles.start.length;
          startCycle(component, time, columns[2]![row]! * NANO, 0, unit.unit);
          break;
        }
        case blocks.CYCLE_END: {
          const unit = living.get(first)!;
          if (unit.cycle >= 0) components[unit.component]!.cycles.end[unit.cycle] = time;
          unit.cycle = -1;
          break;
        }
        case blocks.UNIT_END: {
          leave(living.get(first)!, time, ENDS[columns[2]![row]!] ?? 'consumed');
          living.delete(first);
          break;
        }
        case blocks.ADVANCE:
          components[first]!.advances.push(time);
          break;
        default:
          throw new Error(`table ${String(table)}`);
      }
    });
    for (const [{ visits }, from] of changed) {
      let most = from > 0 ? visits.leftMax[from - 1]! : -Infinity;
      for (let i = from; i < visits.left.length; i++) visits.leftMax[i] = most = Math.max(most, visits.left[i]!);
    }
  }

  /** A finished station of a Line with a takt is not stuck, it waits for the Line to move. */
  #station(component: number, state: string): StationState {
    const part = this.model.parts[component]!;
    return state === 'blocked' && movesWithLine(this.model, part) ? 'held' : (state as StationState);
  }
}

/** The wait of the component whose numbers begin at `from`. */
function readWait(waits: Float64Array, from: number): Wait | null {
  return asWait(waits[from]!, waits.subarray(from + 2, from + 2 + waits[from + 1]!));
}

function asWait(reason: number, on: Float64Array): Wait | null {
  if (reason === 0) return null;
  const name = WAIT_REASONS[reason - 1];
  if (name === undefined) throw new Error(`reason ${String(reason)}`);
  return { reason: name, on: [...on] };
}

const ENDS: readonly VisitEnd[] = ['consumed', 'delivered', 'scrapped'];

function arrive({ visits }: ComponentTrack, time: number, unit: number, from: number): void {
  visits.arrived.push(time);
  visits.left.push(Infinity);
  visits.leftMax.push(Infinity);
  visits.unit.push(unit);
  visits.from.push(from);
  visits.end.push(null);
}

function startCycle({ cycles }: ComponentTrack, time: number, work: number, done: number, unit: number): void {
  cycles.start.push(time);
  cycles.work.push(work);
  cycles.done.push(done);
  cycles.end.push(Infinity);
  cycles.unit.push(unit);
}
