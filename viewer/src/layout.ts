// Where things stand, computed from the flow alone (ADR-0062 §3): the longest way through the flow is a straight row;
// what only feeds a station stands behind it; what leaves the row and returns runs in front of it.
import type { Model, Part } from './model.ts';
import { roomFor } from './people.ts';
import { NO_SHAPES } from './shapes.ts';
import type { Shapes, StationShape } from './shapes.ts';

/** The distance between two places of a Buffer. */
export const PITCH = 0.78;
/** A Buffer with more places than this is drawn as a bar. */
export const PLACES = 20;

export type Side = 'back' | 'left';

/** Where an Assembly keeps the parts of one material until it takes them. */
export interface Tray {
  readonly dx: number;
  readonly dz: number;
  readonly side: Side;
}

/** What shows the state of a station with a shape of its own: a plate on the floor, by its middle and its size. */
export interface Plate {
  readonly dx: number;
  readonly dz: number;
  readonly width: number;
  readonly depth: number;
}

export interface Place {
  x: number;
  z: number;
  /** Its own shape, which stands around the middle, and the plate beside it; `null` for one with a symbol. */
  shape: StationShape | null;
  plate: Plate | null;
  /** How far it reaches from its middle to each side. */
  left: number;
  right: number;
  back: number;
  front: number;
  /** Its units flow to the front and not to the right. */
  turned: boolean;
  trays: Tray[];
  /** By material: the tray that takes it. */
  trayOf: Map<number, Tray>;
}

export interface Path {
  readonly from: number;
  readonly to: number;
  readonly points: readonly (readonly [number, number])[];
  /** The way from the start to each point. */
  readonly distance: readonly number[];
  readonly length: number;
  /** The steps it is drawn with: x, z, and how far along the path, from 0 to 1. */
  readonly steps: readonly (readonly [number, number, number])[];
}

export interface Bounds {
  left: number;
  right: number;
  back: number;
  front: number;
}

export interface Layout {
  readonly places: readonly Place[];
  readonly paths: readonly Path[];
  /** By `from` and `to`: `paths[pathOf.get(from * parts + to)]`. */
  readonly pathOf: ReadonlyMap<number, Path>;
  readonly bounds: Bounds;
}

export const isBuffer = (part: Part): boolean => part.type === 'Buffer';
/** What the panel lists under "Stations". */
export const isStation = (part: Part): boolean =>
  !['Source', 'Sink', 'Buffer', 'ShiftCalendar', 'Operator', 'Equipment'].includes(part.type);
/** What no unit comes to: it stands apart from the line. */
export const isAside = (part: Part): boolean => ['ShiftCalendar', 'Operator', 'Equipment'].includes(part.type);
/** How many places of a Buffer are drawn. */
export const drawnPlaces = (part: Part): number => Math.min(part.capacity, PLACES);

type Edge = readonly [from: number, to: number];

const BENCH = 1.25;
/** Between two that stand apart from the line. */
const BETWEEN = 1.6;
/** What a tray adds to its side of a station, and where its middle is from there. */
const TRAY = 1.1;
const GAP = 0.15;
/** A plate is this long and this deep, and stands so far from its shape. */
const PLATE = { long: 2.4, deep: 1.1, gap: 0.15 };
/** How high the symbols are, with what stands on them. */
const HEIGHTS: Readonly<Partial<Record<Part['type'], number>>> = {
  Buffer: 0.7,
  Source: 2,
  Sink: 3.2,
  Operator: 1,
  Equipment: 0.4,
};
const HEIGHT = 2.35;

/** Gives a station with a shape its room: the plate is in front, or at the right where the units flow to the front. */
function makeRoom(place: Place, shape: StationShape, turned: boolean): void {
  const [across, deep] = [shape.width / 2, shape.depth / 2];
  const half = PLATE.long / 2;
  const beside = PLATE.gap + PLATE.deep;
  place.shape = shape;
  place.plate = turned
    ? { dx: across + PLATE.gap + PLATE.deep / 2, dz: 0, width: PLATE.deep, depth: PLATE.long }
    : { dx: 0, dz: deep + PLATE.gap + PLATE.deep / 2, width: PLATE.long, depth: PLATE.deep };
  place.left = turned ? across : Math.max(across, half);
  place.right = turned ? across + beside : Math.max(across, half);
  place.back = turned ? Math.max(deep, half) : deep;
  place.front = turned ? Math.max(deep, half) : deep + beside;
}

/**
 * Whether a hand at a point of the floor, as it is seen, is on a shape or on its plate: how near that is to the person, or
 * `null`. Everybody looks along the diagonal: what is so high is seen before the floor so far behind it and to its left.
 */
export function shapeUnder({ x, z, shape, plate }: Place, floorX: number, floorZ: number): number | null {
  if (shape === null || plate === null) return null;
  const [across, deep] = [shape.width / 2, shape.depth / 2];
  const from = Math.max(0, x - across - floorX, z - deep - floorZ);
  const to = Math.min(shape.height, x + across - floorX, z + deep - floorZ);
  const onPlate =
    Math.abs(floorX - x - plate.dx) < plate.width / 2 && Math.abs(floorZ - z - plate.dz) < plate.depth / 2;
  return from <= to ? floorX + floorZ + 3 * to : onPlate ? floorX + floorZ : null;
}

/** Where a person put the middle of a component, by its id: x along the flow, y to the front. */
export type Positions = ReadonlyMap<string, { readonly x: number; readonly y: number }>;

/** What can be moved by hand. A Line is the frame around its stations and follows them. */
export const canMove = (part: Part | undefined): boolean => part !== undefined && part.type !== 'Line';

/** Lays out a model. The same model, positions and shapes always give the same layout. */
export function layOut(model: Model, positions: Positions = new Map(), shapes: Shapes = NO_SHAPES): Layout {
  const { parts } = model;
  const key = (from: number, to: number): number => from * parts.length + to;
  const stands = parts.filter((part) => part.type !== 'Line' && !isAside(part)).map((part) => part.index);
  const edges: Edge[] = model.flows.map((flow) => [flow.from, flow.to]);
  const out: number[][] = parts.map(() => []);
  const into: number[][] = parts.map(() => []);
  for (const [a, b] of edges) {
    out[a]!.push(b);
    into[b]!.push(a);
  }
  const back = findReturns(model, stands, out, into, key);
  const forward = (a: number, b: number): boolean => !back.has(key(a, b));

  const places = parts.map((part): Place => {
    const half = isBuffer(part) ? (drawnPlaces(part) * PITCH) / 2 : part.type === 'Sink' ? 1.45 : BENCH;
    const deep = isBuffer(part) ? 0.4 : BENCH;
    const place: Place = {
      x: 0,
      z: 0,
      shape: null,
      plate: null,
      left: half,
      right: half,
      back: deep,
      front: deep,
      turned: false,
      trays: [],
      trayOf: new Map(),
    };
    const shape = shapes.station(part);
    if (shape !== null) makeRoom(place, shape, false);
    return place;
  });

  const tall = (k: number): number => places[k]!.shape?.height ?? HEIGHTS[parts[k]!.type] ?? HEIGHT;
  const tallest = (some: readonly number[]): number => Math.max(0, ...some.map(tall));
  const plated = (some: readonly number[]): boolean => some.some((k) => places[k]!.plate !== null);
  /**
   * The distance to what stands in front or at the right of some stations. What is so high hides the floor as far behind
   * it and to its left: a plate there needs that much room.
   */
  const clear = (behind: readonly number[], high: number, usual: number): number =>
    plated(behind) ? Math.max(usual, high) : usual;

  /** What is connected with a shape. All else is laid out as if there were none. */
  const amongShapes = new Set<number>();
  // Every group of connected components gets rows of its own, one group in front of the other.
  const lanes = new Map<number, number>();
  let front = 0;
  for (const group of groups(stands, out, into)) front = placeGroup(group, front);

  /** Places one group whose back edge is at `start`, and returns where the next one may start. */
  function placeGroup(group: readonly number[], start: number): number {
    const chains = longestChains(group, out, forward);
    const spine = chains.shift() ?? [];
    const onSpine = new Set(spine);
    const feeds: { chain: number[]; to: number }[] = [];
    const others: { chain: number[]; from: number[]; to: number[] }[] = [];
    for (const chain of chains) {
      const from = into[chain[0]!]!.filter((k) => !chain.includes(k));
      const to = out[chain[chain.length - 1]!]!.filter((k) => !chain.includes(k));
      if (from.length === 0 && to.length === 1 && onSpine.has(to[0]!)) feeds.push({ chain, to: to[0]! });
      else others.push({ chain, from, to });
    }

    // Trays first: they make a station larger.
    for (const { to } of feeds) {
      const place = places[to]!;
      if (parts[to]!.type !== 'Assembly' || place.trays.length > 0) continue;
      place.trays.push({ dx: 0, dz: -place.back - TRAY / 2, side: 'back' });
      place.back += TRAY;
    }
    spine.forEach((k, i) => {
      const place = places[k]!;
      if (parts[k]!.type !== 'Assembly' || i === 0) return;
      place.trays.push({ dx: -place.left - TRAY / 2, dz: 0, side: 'left' });
      place.left += TRAY;
    });

    // What only feeds a station stands behind it, and flows to the front: one chain beside the other.
    const behind = new Map<number, { left: number; right: number; all: number[] }>();
    const own = plated(group);
    if (own) for (const k of group) amongShapes.add(k);
    const deepest = Math.max(...spine.map((k) => places[k]!.back));
    let rear = 0;
    for (const { chain, to } of feeds) {
      for (const k of chain) {
        const place = places[k]!;
        place.turned = true;
        if (place.shape !== null) makeRoom(place, place.shape, true);
        if (!isBuffer(parts[k]!)) continue;
        place.back = place.front = place.left;
        place.left = place.right = 0.4;
      }
      const left = Math.max(BENCH, ...chain.map((k) => places[k]!.left));
      const right = Math.max(BENCH, ...chain.map((k) => places[k]!.right));
      const beside = behind.get(to);
      const x = beside === undefined ? 0 : beside.right + clear(beside.all, tallest(chain), 0.9) + left;
      behind.set(to, { left: beside?.left ?? left, right: x + right, all: [...(beside?.all ?? []), ...chain] });
      let z = -(own ? deepest : places[to]!.back);
      let high = tallest(spine);
      for (const k of chain.toReversed()) {
        const place = places[k]!;
        z -= clear([k], high, 1.7) + place.front;
        place.x = x;
        place.z = z;
        z -= place.back;
        high = tall(k);
      }
      rear = Math.min(rear, z);
    }

    let x = 0;
    // How far to the right the row behind is taken, and by what.
    let taken = -Infinity;
    let last: readonly number[] = [];
    const placed: Place[] = [];
    spine.forEach((k, i) => {
      const place = places[k]!;
      if (i > 0) {
        const before = spine[i - 1]!;
        const line = parts[k]!.line;
        const same = line >= 0 && line === parts[before]!.line;
        const usual = same ? 1.3 : line >= 0 || parts[before]!.line >= 0 ? 2.3 : 1.6;
        // A deeper neighbour may hide the plate, as far as it reaches in front of its back edge.
        const { shape } = places[before]!;
        const reach = (place.shape === null ? BENCH : place.shape.depth / 2) - (shape?.depth ?? 0) / 2 - PLATE.gap;
        x += places[before]!.right + clear([before], Math.min(tall(k), reach), usual) + place.left;
      }
      const chains = behind.get(k);
      const itsOwn = (chains?.all ?? []).map((c) => places[c]!);
      if (chains !== undefined && own) {
        x = Math.max(x, taken + clear(last, tallest(chains.all), 0.9) + chains.left);
        taken = x + chains.right;
        last = chains.all;
      } else x += overlap([place, ...itsOwn], x, placed);
      place.x = x;
      for (const one of itsOwn) one.x += x;
      placed.push(place, ...itsOwn);
    });

    // What leaves the row, or joins it from elsewhere, stands in rows in front. Shapes push them on.
    const onRows: [number, number][][] = [];
    const rows: number[][] = [];
    const pushed = Math.max(0, ...spine.map((k) => places[k]!.front - BENCH));
    let fore = Math.max(...spine.map((k) => (places[k]!.shape === null ? BENCH : places[k]!.front))) + GAP;
    for (const { chain, from, to } of others) {
      const length = chain.reduce((sum, k) => sum + places[k]!.left + places[k]!.right + 1.6, 0);
      const starts = from.map((k) => places[k]!.x);
      const stops = to.map((k) => places[k]!.x);
      const middle =
        starts.length > 0 && stops.length > 0
          ? (Math.min(...starts) + Math.max(...stops)) / 2
          : starts.length > 0
            ? Math.max(...starts) + length / 2 + 1
            : stops.length > 0
              ? Math.min(...stops) - length / 2
              : length / 2;
      const a = middle - length / 2;
      const row = freeRow(onRows, a, a + length);
      (rows[row] ??= []).push(...chain);
      let at = a;
      for (const k of chain) {
        const place = places[k]!;
        at += 0.8 + place.left;
        place.x = at;
        at += place.right + 0.8;
      }
    }
    let ahead = pushed;
    const passed = [...spine];
    rows.forEach((row, nth) => {
      const back = Math.max(BENCH, ...row.map((k) => places[k]!.back));
      const usual = nth === 0 ? 5.4 - 2 * BENCH : 5 - 2 * BENCH;
      ahead += back - BENCH + clear(passed, tallest(row), usual) - usual;
      const z = 5.4 + nth * 5 + ahead;
      for (const k of row) {
        places[k]!.z = z;
        fore = Math.max(fore, z + (places[k]!.shape === null ? BENCH : places[k]!.front) + GAP);
      }
      ahead += Math.max(0, ...row.map((k) => places[k]!.front - BENCH));
      passed.push(...row);
    });

    // What goes back along the row runs in front of it, the shorter ways nearer.
    const inGroup = new Set(group);
    const width = ([a, b]: Edge): number => Math.abs(places[a]!.x - places[b]!.x);
    const loops = edges
      .filter(([a, b]) => !forward(a, b) && inGroup.has(a) && places[a]!.z === 0 && places[b]!.z === 0)
      .sort((p, q) => width(p) - width(q));
    const used: [number, number][][] = [];
    for (const [a, b] of loops) {
      const row = freeRow(used, Math.min(places[a]!.x, places[b]!.x), Math.max(places[a]!.x, places[b]!.x));
      lanes.set(key(a, b), 3.9 + row * 1.5 + pushed);
      fore = Math.max(fore, 4.6 + row * 1.5 + pushed);
    }

    // The group before may have plates that this one must not hide.
    const nearest = (k: number): number => places[k]!.z - places[k]!.back - rear;
    const shift = start - rear + (own ? Math.max(0, ...group.map((k) => tall(k) - nearest(k) - 3)) : 0);
    for (const k of group) places[k]!.z += shift;
    for (const [a, b] of loops) lanes.set(key(a, b), lanes.get(key(a, b))! + shift);
    return shift + fore + 3;
  }

  const moved = new Set<number>();
  const putByHand = (part: Part): void => {
    const position = positions.get(part.id);
    if (position === undefined || !canMove(part)) return;
    moved.add(part.index);
    places[part.index]!.x = position.x;
    places[part.index]!.z = position.y;
  };
  const apart = parts.filter(isAside);
  for (const part of apart) sizeApart(part, places[part.index]!);
  parts.forEach(putByHand);
  const asideByHand = apart.filter((part) => moved.has(part.index)).map((part) => places[part.index]!);
  for (const k of makeWay(stands, places, tall, moved)) moved.add(k);
  // Only what a hand has changed, or what made way for it, finds a new way; all other paths stay as they were. The usual
  // ways are made for the room that symbols take, so with shapes any of them may be blocked, and the way around them can
  // be a long one.
  const obstacles = [...stands.map((k) => places[k]!), ...asideByHand];
  const byHand = [...moved].map((k) => places[k]!);
  const near = alongX(obstacles);
  const paths = edges.map(([a, b]) => {
    const [from, to] = [places[a]!, places[b]!];
    const own = amongShapes.has(a);
    const points = route(from, to, lanes.get(key(a, b)));
    const keeps = !moved.has(a) && !moved.has(b) && crossings(points, own ? near(points) : byHand) === 0;
    return path(a, b, keeps ? points : wayAround(parts[a]!, from, parts[b]!, to, obstacles, own));
  });
  const pathOf = new Map(paths.map((p) => [key(p.from, p.to), p]));
  for (const part of parts) if (part.type === 'Line') frame(part, places);
  assignTrays(model, places, into, forward);
  placeApart(parts, places, moved);
  makeWay(
    apart.map((part) => part.index),
    places,
    tall,
    moved,
  );
  return { places, paths, pathOf, bounds: bounds(places) };
}

/** How far what makes way keeps from everything else: a path fits between. */
const ROOM = 0.9;

/**
 * Moves what would stand on something that a hand has put there, as after an edit of the model, to the nearest free place
 * where neither hides the other. Returns what was moved.
 */
export function makeWay(
  stands: readonly number[],
  places: readonly Place[],
  tall: (k: number) => number,
  byHand: ReadonlySet<number>,
): number[] {
  const fixed = [...byHand];
  // What rounding makes them overlap by does not count.
  const late = stands.filter(
    (k) => !byHand.has(k) && fixed.some((other) => !isApart(places[k]!, places[other]!, -1e-6)),
  );
  for (const k of late) {
    const place = places[k]!;
    const others = stands.filter((other) => other !== k).map((other) => places[other]!);
    const free = spots(place, others);
    const at = nearestFree(place.x, place.z, (x, z) => {
      if (!free(x, z)) return false;
      const there = { ...place, x, z };
      return fixed.every(
        (other) => !hides(places[other]!, tall(other), there) && !hides(there, tall(k), places[other]!),
      );
    });
    if (at !== null) [place.x, place.z] = at;
  }
  return late;
}

/**
 * Tells whether a place has room at a spot of the grid. It marks once what each of the others takes: a dense hall has
 * thousands of spots to ask for, and hundreds of others.
 */
function spots(place: Place, others: readonly Place[]): (x: number, z: number) => boolean {
  const side = 2 * FAR + 1;
  const taken = new Uint8Array(side * side);
  const [firstX, firstZ] = [Math.round(place.x / FINE) - FAR, Math.round(place.z / FINE) - FAR];
  const after = (edge: number, first: number): number => Math.max(0, Math.floor(edge / FINE) + 1 - first);
  const before = (edge: number, first: number): number => Math.min(side, Math.ceil(edge / FINE) - first);
  for (const { x, z, left, right, back, front } of others) {
    const from = after(z - back - place.front - ROOM, firstZ);
    const to = before(z + front + place.back + ROOM, firstZ);
    if (from >= to) continue;
    const end = before(x + right + place.left + ROOM, firstX);
    for (let column = after(x - left - place.right - ROOM, firstX); column < end; column++)
      taken.fill(1, column * side + from, column * side + to);
  }
  return (x, z) => taken[(Math.round(x / FINE) - firstX) * side + Math.round(z / FINE) - firstZ] === 0;
}

/** Whether something so high hides a part of what stands behind it or to its left, as everybody looks along the diagonal. */
function hides(place: Place, high: number, behind: Place): boolean {
  const from = Math.max(
    0,
    place.x - place.left - behind.x - behind.right,
    place.z - place.back - behind.z - behind.front,
  );
  const to = Math.min(
    high,
    place.x + place.right - behind.x + behind.left,
    place.z + place.front - behind.z + behind.back,
  );
  return from < to;
}

/** The edges that lead back: rework, and what a walk from the first components finds. */
function findReturns(
  model: Model,
  stands: readonly number[],
  out: readonly number[][],
  into: readonly number[][],
  key: (from: number, to: number) => number,
): Set<number> {
  const back = new Set(model.flows.filter((flow) => flow.rework).map((flow) => key(flow.from, flow.to)));
  const OPEN = 1;
  const DONE = 2;
  const mark = new Map<number, number>();
  const walk = (root: number): void => {
    // With a stack of its own: a line can have thousands of stations.
    const stack: [node: number, next: number][] = [[root, 0]];
    mark.set(root, OPEN);
    while (stack.length > 0) {
      const top = stack[stack.length - 1]!;
      const [node, next] = top;
      const to = out[node]![next];
      if (to === undefined) {
        mark.set(node, DONE);
        stack.pop();
        continue;
      }
      top[1]++;
      if (back.has(key(node, to))) continue;
      if (mark.get(to) === OPEN) back.add(key(node, to));
      else if (!mark.has(to)) {
        mark.set(to, OPEN);
        stack.push([to, 0]);
      }
    }
  };
  for (const k of stands) if (into[k]!.length === 0 && !mark.has(k)) walk(k);
  for (const k of stands) if (!mark.has(k)) walk(k);
  return back;
}

/** The connected components, in the order of the model file. */
function groups(stands: readonly number[], out: readonly number[][], into: readonly number[][]): number[][] {
  const seen = new Set<number>();
  const found: number[][] = [];
  for (const root of stands) {
    if (seen.has(root)) continue;
    const group = [root];
    seen.add(root);
    for (let i = 0; i < group.length; i++)
      for (const next of [...out[group[i]!]!, ...into[group[i]!]!])
        if (!seen.has(next)) {
          seen.add(next);
          group.push(next);
        }
    found.push(group.sort((a, b) => a - b));
  }
  return found;
}

/** Takes the longest chain out of a group, then the longest of what is left, until nothing is left. */
function longestChains(
  group: readonly number[],
  out: readonly number[][],
  forward: (from: number, to: number) => boolean,
): number[][] {
  // Every component after all that follow it.
  const order: number[] = [];
  const seen = new Set<number>();
  for (const root of group) {
    if (seen.has(root)) continue;
    seen.add(root);
    const stack: [node: number, next: number][] = [[root, 0]];
    while (stack.length > 0) {
      const top = stack[stack.length - 1]!;
      const to = out[top[0]]![top[1]++];
      if (to === undefined) {
        order.push(top[0]);
        stack.pop();
      } else if (!seen.has(to) && forward(top[0], to)) {
        seen.add(to);
        stack.push([to, 0]);
      }
    }
  }
  const left = new Set(group);
  const chains: number[][] = [];
  while (left.size > 0) {
    const length = new Map<number, number>();
    const next = new Map<number, number>();
    for (const k of order) {
      if (!left.has(k)) continue;
      let best = 0;
      for (const to of out[k]!) {
        const way = left.has(to) && forward(k, to) ? (length.get(to) ?? 0) : 0;
        if (way > best) {
          best = way;
          next.set(k, to);
        }
      }
      length.set(k, best + 1);
    }
    let first = -1;
    for (const k of group) if (left.has(k) && (first < 0 || length.get(k)! > length.get(first)!)) first = k;
    const chain: number[] = [];
    for (let k: number | undefined = first; k !== undefined; k = next.get(k)) chain.push(k);
    for (const k of chain) left.delete(k);
    chains.push(chain);
  }
  return chains;
}

/** The first row with room from `a` to `b`; it is taken then. */
function freeRow(rows: [number, number][][], a: number, b: number): number {
  let row = 0;
  while (rows[row]?.some(([from, to]) => from < b + 1 && to > a - 1)) row++;
  (rows[row] ??= []).push([a, b]);
  return row;
}

type Points = [number, number][];

function route(a: Place, b: Place, lane: number | undefined): Points {
  const right = a.x + a.right + GAP;
  const front = a.z + a.front + GAP;
  const left = b.x - b.left - GAP;
  const back = b.z - b.back - GAP;
  if (lane !== undefined) {
    const down = a.x + 0.5;
    const up = b.x - 0.5;
    return [
      [down, front],
      [down, lane],
      [up, lane],
      [up, b.z + b.front + GAP],
    ];
  }
  if (a.turned) {
    if (b.turned || Math.abs(a.x - b.x) < 0.01)
      return [
        [a.x, front],
        [b.x, back],
      ];
    return [
      [a.x, front],
      [a.x, back - 0.75],
      [b.x + 0.4, back - 0.75],
      [b.x + 0.4, back],
    ];
  }
  if (Math.abs(a.z - b.z) < 0.01)
    return [
      [right, a.z],
      [left, b.z],
    ];
  if (b.z > a.z) {
    const x = a.x + a.right + 0.8;
    if (b.x - b.left > x)
      return [
        [right, a.z],
        [x, a.z],
        [x, b.z],
        [left, b.z],
      ];
    // Straight in from behind, or around the corner to the nearer side.
    if (a.x > b.x - b.left - 0.5 && a.x < b.x + b.right + 0.5) {
      const down = Math.min(b.x + b.right - 0.3, Math.max(b.x - b.left + 0.3, a.x));
      return [
        [down, front],
        [down, back],
      ];
    }
    return [
      [a.x, front],
      [a.x, b.z],
      [a.x < b.x ? left : b.x + b.right + GAP, b.z],
    ];
  }
  const x = b.x - b.left - 0.8;
  return [
    [a.x + a.right < x ? right : a.x - a.left - GAP, a.z],
    [x, a.z],
    [x, b.z],
    [left, b.z],
  ];
}

/** How many of the places a path runs through. */
function crossings(points: Points, places: readonly Place[]): number {
  let count = 0;
  for (const place of places)
    for (let i = 1; i < points.length; i++) {
      const [ax, az] = points[i - 1]!;
      const [bx, bz] = points[i]!;
      const apart =
        Math.max(ax, bx) <= place.x - place.left ||
        Math.min(ax, bx) >= place.x + place.right ||
        Math.max(az, bz) <= place.z - place.back ||
        Math.min(az, bz) >= place.z + place.front;
      if (!apart) count++;
    }
  return count;
}

/**
 * How much farther to the right some places have to go, if one of them would overlap one that stands there already: past
 * all that is as far back as they are. Their own x counts from `x`.
 */
function overlap(some: readonly Place[], x: number, standing: readonly Place[]): number {
  let [overlaps, past] = [false, 0];
  for (const place of some)
    for (const other of standing) {
      if (place.z - place.back >= other.z + other.front || other.z - other.back >= place.z + place.front) continue;
      const missing = other.x + other.right - (x + place.x - place.left);
      if (missing > 1e-6) overlaps = true;
      past = Math.max(past, missing + 0.9);
    }
  return overlaps ? past : 0;
}

/** Finds the places at whose x a way runs: with hundreds of them, looking at all for every way takes too long. */
function alongX(places: readonly Place[]): (points: Points) => readonly Place[] {
  const inOrder = places.toSorted((a, b) => a.x - b.x);
  const reach = Math.max(0, ...places.map((place) => Math.max(place.left, place.right)));
  const first = (x: number): number => {
    let [low, high] = [0, inOrder.length];
    while (low < high) {
      const middle = (low + high) >> 1;
      if (inOrder[middle]!.x < x) low = middle + 1;
      else high = middle;
    }
    return low;
  };
  return (points) => {
    const xs = points.map(([x]) => x);
    return inOrder.slice(first(Math.min(...xs) - reach), first(Math.max(...xs) + reach));
  };
}

const SIDES = { right: [1, 0], left: [-1, 0], front: [0, 1], back: [0, -1] } as const;
type SideOf = keyof typeof SIDES;
/** How far a path goes straight on before its first corner. */
const STUB = 0.7;

/** The point just outside a side of a place, and the one where a path may turn. */
function port(place: Place, side: SideOf): [[number, number], [number, number]] {
  const [dx, dz] = SIDES[side];
  const x = place.x + dx * ((dx > 0 ? place.right : place.left) + GAP);
  const z = place.z + dz * ((dz > 0 ? place.front : place.back) + GAP);
  return [
    [x, z],
    [x + dx * STUB, z + dz * STUB],
  ];
}

/** Leaves out points that a path passes straight through; `null` for one that turns back on itself. */
function tidy(points: Points): Points | null {
  const kept: Points = [];
  for (const point of points) {
    const last = kept[kept.length - 1];
    if (last !== undefined && Math.abs(last[0] - point[0]) < 1e-6 && Math.abs(last[1] - point[1]) < 1e-6) continue;
    const before = kept[kept.length - 2];
    if (last !== undefined && before !== undefined) {
      const [ax, az] = [last[0] - before[0], last[1] - before[1]];
      const [bx, bz] = [point[0] - last[0], point[1] - last[1]];
      if (Math.abs(ax * bz - az * bx) < 1e-6) {
        if (ax * bx + az * bz < 0) return null;
        kept.pop();
      }
    }
    kept.push(point);
  }
  return kept;
}

/** What a corner, an unusual side and a station in the way cost, in length of path. */
const CORNER = 1.2;
const UNUSUAL = 2.5;
const BLOCKED = 1000;

/**
 * The best way between two places that may stand anywhere: short, with few corners, and through no station. If every such
 * way is blocked, `far` says whether to look for a longer one.
 */
function wayAround(a: Part, from: Place, b: Part, to: Place, obstacles: readonly Place[], far: boolean): Points {
  const leaves: SideOf = from.turned ? 'front' : 'right';
  const behind = from.turned && to.trays.some((tray) => tray.side === 'back');
  const enters: SideOf = to.turned || behind ? 'back' : 'left';
  const sides = Object.keys(SIDES) as SideOf[];
  // A Buffer is passed through from end to end.
  const outs = isBuffer(a) ? [leaves] : sides;
  const ins = isBuffer(b) ? [enters] : sides;
  let best: Points = [];
  let least = Infinity;
  for (const out of outs)
    for (const into of ins) {
      const [start, first] = port(from, out);
      const [end, last] = port(to, into);
      const xs = [
        first[0],
        last[0],
        (first[0] + last[0]) / 2,
        Math.min(from.x - from.left, to.x - to.left) - 1.2,
        Math.max(from.x + from.right, to.x + to.right) + 1.2,
      ];
      const zs = [
        first[1],
        last[1],
        (first[1] + last[1]) / 2,
        Math.min(from.z - from.back, to.z - to.back) - 1.2,
        Math.max(from.z + from.front, to.z + to.front) + 1.2,
      ];
      const ways: Points[] = [
        ...xs.map((x): Points => [
          [x, first[1]],
          [x, last[1]],
        ]),
        ...zs.map((z): Points => [
          [first[0], z],
          [last[0], z],
        ]),
      ];
      for (const way of ways) {
        const points = tidy([start, first, ...way, last, end]);
        if (points === null) continue;
        let cost = (points.length - 2) * CORNER + (out === leaves ? 0 : UNUSUAL) + (into === enters ? 0 : UNUSUAL);
        for (let i = 1; i < points.length; i++)
          cost += Math.abs(points[i]![0] - points[i - 1]![0]) + Math.abs(points[i]![1] - points[i - 1]![1]);
        if (cost >= least) continue;
        cost += crossings(points, obstacles) * BLOCKED;
        if (cost >= least) continue;
        least = cost;
        best = points;
      }
    }
  if (least < BLOCKED || !far) return best;
  return detour(port(from, leaves), port(to, enters), obstacles) ?? best;
}

/** How far from a station a way passes that has to find one between many. */
const ASIDE = 0.5;
/** So many stations are looked at then, the nearest ones. */
const NEAR = 40;
/** One step along the lines, each beside its opposite. */
const WAYS = [
  [1, 0],
  [-1, 0],
  [0, 1],
  [0, -1],
] as const;
const opposite = (way: number): number => way ^ 1;

/**
 * The best of all ways along the sides of the stations, from one port to another, or `null` if there is none. It looks at
 * thousands of corners, so it is only for a way that nothing simpler has found.
 */
function detour(
  [start, first]: ReturnType<typeof port>,
  [end, last]: ReturnType<typeof port>,
  obstacles: readonly Place[],
): Points | null {
  const [middleX, middleZ] = [(first[0] + last[0]) / 2, (first[1] + last[1]) / 2];
  const away = (place: Place): number => Math.hypot(place.x - middleX, place.z - middleZ);
  const near = obstacles.toSorted((a, b) => away(a) - away(b)).slice(0, NEAR);
  const lines = (values: number[]): number[] => [...new Set(values)].sort((a, b) => a - b);
  const xs = lines([first[0], last[0], ...near.flatMap((p) => [p.x - p.left - ASIDE, p.x + p.right + ASIDE])]);
  const zs = lines([first[1], last[1], ...near.flatMap((p) => [p.z - p.back - ASIDE, p.z + p.front + ASIDE])]);
  // A state is a crossing of two lines, and which of WAYS leads there.
  const at = (x: number, z: number, way: number): number => (x * zs.length + z) * WAYS.length + way;
  const cost = new Float64Array(at(xs.length, 0, 0)).fill(Infinity);
  const from = new Int32Array(cost.length).fill(-1);
  const wayTo = (a: readonly [number, number], b: readonly [number, number]): number =>
    WAYS.findIndex(([dx, dz]) => dx === Math.sign(b[0] - a[0]) && dz === Math.sign(b[1] - a[1]));
  const begin = at(xs.indexOf(first[0]), zs.indexOf(first[1]), wayTo(start, first));
  const into = wayTo(last, end);
  cost[begin] = 0;
  let open = [begin];
  while (open.length > 0) {
    const state = open.reduce((a, b) => (cost[b]! < cost[a]! ? b : a));
    open = open.filter((other) => other !== state);
    const way = state % WAYS.length;
    const crossing = Math.floor(state / WAYS.length);
    const [x, z] = [Math.floor(crossing / zs.length), crossing % zs.length];
    const here: [number, number] = [xs[x]!, zs[z]!];
    if (here[0] === last[0] && here[1] === last[1] && way !== opposite(into)) {
      const points: Points = [end];
      for (let one = state; one >= 0; one = from[one]!) {
        const passed = Math.floor(one / WAYS.length);
        points.push([xs[Math.floor(passed / zs.length)]!, zs[passed % zs.length]!]);
      }
      return tidy([...points, start].toReversed());
    }
    WAYS.forEach(([dx, dz], next) => {
      const [toX, toZ] = [xs[x + dx], zs[z + dz]];
      if (toX === undefined || toZ === undefined || next === opposite(way)) return;
      const to = at(x + dx, z + dz, next);
      const whole = cost[state]! + Math.abs(toX - here[0]) + Math.abs(toZ - here[1]) + (next === way ? 0 : CORNER);
      if (whole >= cost[to]! || crossings([here, [toX, toZ]], near) > 0) return;
      if (cost[to] === Infinity) open.push(to);
      cost[to] = whole;
      from[to] = state;
    });
  }
  return null;
}

/** Steps between two places on the floor that a hand can choose. */
const FINE = 0.5;

/** Where a component comes to stand that a hand lets go of: in a row with others if it is near one. */
export function settle(model: Model, layout: Layout, index: number, x: number, z: number): { x: number; y: number } {
  const near = (value: number, others: number[]): number => {
    let best = Math.round(value / FINE) * FINE;
    let least = FINE;
    for (const other of others)
      if (Math.abs(other - value) < least) {
        least = Math.abs(other - value);
        best = other;
      }
    return Math.round(best * 1000) / 1000;
  };
  const others = model.parts
    .filter((part) => part.index !== index && canMove(part) && !isAside(part))
    .map((part) => layout.places[part.index]!);
  const at = {
    x: near(
      x,
      others.map((place) => place.x),
    ),
    y: near(
      z,
      others.map((place) => place.z),
    ),
  };
  const free = room(model, layout, index);
  if (free(at.x, at.y)) return at;
  // Something stands there: the nearest place beside it.
  const beside = nearestFree(x, z, free);
  if (beside !== null) [at.x, at.y] = beside;
  return at;
}

/** The free place on the grid that is nearest to a point of the floor; `null` if there is none for a long way. */
function nearestFree(x: number, z: number, free: (x: number, z: number) => boolean): [number, number] | null {
  const [middleX, middleZ] = [Math.round(x / FINE), Math.round(z / FINE)];
  let best = Infinity;
  let found: [number, number] | null = null;
  for (let ring = 1; ring < FAR && ring * FINE <= best; ring++)
    for (let a = -ring; a <= ring; a++)
      for (let b = -ring; b <= ring; b += Math.abs(a) === ring ? 1 : 2 * ring) {
        const [toX, toZ] = [(middleX + a) * FINE, (middleZ + b) * FINE];
        const distance = Math.sqrt((toX - x) ** 2 + (toZ - z) ** 2);
        if (distance >= best || !free(toX, toZ)) continue;
        best = distance;
        found = [toX, toZ];
      }
  return found;
}

/** Some steps from where a component stands, and on over whatever stands there. */
export function nudged(model: Model, layout: Layout, index: number, dx: number, dz: number): { x: number; y: number } {
  const place = layout.places[index]!;
  const free = room(model, layout, index);
  const [x, z] = [Math.round(place.x / FINE), Math.round(place.z / FINE)];
  let steps = 1;
  while (steps < FAR && !free((x + dx * steps) * FINE, (z + dz * steps) * FINE)) steps++;
  return { x: (x + dx * steps) * FINE, y: (z + dz * steps) * FINE };
}

/** So many steps are looked at for a free place. */
const FAR = 200;

/** Tells whether a component stands on nothing else at a place. */
function room(model: Model, layout: Layout, index: number): (x: number, z: number) => boolean {
  const own = layout.places[index]!;
  const others = model.parts
    .filter((part) => part.index !== index && canMove(part))
    .map((part) => layout.places[part.index]!);
  return (x, z) => others.every((other) => isApart({ ...own, x, z }, other, 0));
}

/** Whether two places keep a distance from each other. */
const isApart = (a: Place, b: Place, distance: number): boolean =>
  a.x - a.left - distance >= b.x + b.right ||
  a.x + a.right + distance <= b.x - b.left ||
  a.z - a.back - distance >= b.z + b.front ||
  a.z + a.front + distance <= b.z - b.back;

function path(from: number, to: number, points: Points): Path {
  const distance = [0];
  for (let i = 1; i < points.length; i++)
    distance.push(distance[i - 1]! + Math.hypot(points[i]![0] - points[i - 1]![0], points[i]![1] - points[i - 1]![1]));
  const length = distance[distance.length - 1]!;
  const count = Math.max(1, Math.round(length / 0.5));
  const steps = Array.from({ length: count }, (_, i): [number, number, number] => {
    const share = (i + 0.5) / count;
    const way = share * length;
    let k = 1;
    while (k < points.length - 1 && way > distance[k]!) k++;
    const [ax, az] = points[k - 1]!;
    const [bx, bz] = points[k]!;
    const part = (way - distance[k - 1]!) / (distance[k]! - distance[k - 1]! || 1);
    return [ax + (bx - ax) * part, az + (bz - az) * part, share];
  });
  return { from, to, points, distance, length, steps };
}

/** A Line is a frame around its stations. */
function frame(line: Part, places: Place[]): void {
  const inside = line.stations.map((k) => places[k]!);
  const place = places[line.index]!;
  const box = bounds(inside);
  place.x = (box.left + box.right) / 2;
  place.z = (box.back + box.front) / 2;
  place.left = place.right = (box.right - box.left) / 2 + 0.75;
  place.back = place.front = (box.front - box.back) / 2 + 0.8;
}

/** Which tray takes which material: the one on the side it comes from. */
function assignTrays(
  model: Model,
  places: readonly Place[],
  into: readonly number[][],
  forward: (from: number, to: number) => boolean,
): void {
  for (const part of model.parts) {
    const place = places[part.index]!;
    if (part.type !== 'Assembly' || part.makes < 0 || place.trays.length === 0) continue;
    const back = place.trays.find((tray) => tray.side === 'back');
    const left = place.trays.find((tray) => tray.side === 'left');
    const behind = new Set<number>();
    for (const from of into[part.index]!)
      if (forward(from, part.index) && places[from]!.turned)
        for (const material of brings(model, into, from)) behind.add(material);
    for (const need of model.needs[part.makes] ?? []) {
      const tray = behind.has(need.material) ? (back ?? left) : (left ?? back);
      if (tray !== undefined) place.trayOf.set(need.material, tray);
    }
  }
}

/** The materials that can come out of a component. */
function brings(model: Model, into: readonly number[][], start: number): Set<number> {
  const materials = new Set<number>();
  const seen = new Set([start]);
  const queue = [start];
  for (const k of queue) {
    const part = model.parts[k]!;
    if (part.makes >= 0) {
      materials.add(part.makes);
      continue;
    }
    for (const from of into[k]!)
      if (!seen.has(from)) {
        seen.add(from);
        queue.push(from);
      }
  }
  return materials;
}

/** Gives a clock, a group of people or equipment its room. */
function sizeApart(part: Part, place: Place): void {
  const { across, deep } =
    part.people + part.pieces > 0 ? roomFor(part.people + part.pieces) : { across: 0.9, deep: 0.9 };
  place.left = place.right = across;
  place.back = place.front = deep;
}

/**
 * Clocks, and beside them the groups of people, stand at the edge of the floor, behind the first station, where no hand
 * has moved them. The equipment stands in a row of its own behind them.
 */
function placeApart(parts: readonly Part[], places: Place[], byHand: ReadonlySet<number>): void {
  const rows = [
    [...parts.filter((part) => part.type === 'ShiftCalendar'), ...parts.filter((part) => part.type === 'Operator')],
    parts.filter((part) => part.type === 'Equipment'),
  ].filter((row) => row.length > 0);
  if (rows.length === 0) return;
  const box = bounds(places.filter((_, i) => !isAside(parts[i]!)));
  for (const [i, row] of rows.entries()) {
    let left = box.left;
    for (const part of row) {
      const place = places[part.index]!;
      if (!byHand.has(part.index)) [place.x, place.z] = [left + place.left, box.back - 5 - 8 * i];
      // A group's name is wider than its floor.
      left += place.left + place.right + BETWEEN + (part.type === 'ShiftCalendar' ? 0 : 1);
    }
  }
}

export function bounds(places: readonly Place[]): Bounds {
  const box = { left: Infinity, right: -Infinity, back: Infinity, front: -Infinity };
  for (const place of places) {
    box.left = Math.min(box.left, place.x - place.left);
    box.right = Math.max(box.right, place.x + place.right);
    box.back = Math.min(box.back, place.z - place.back);
    box.front = Math.max(box.front, place.z + place.front);
  }
  return box;
}
