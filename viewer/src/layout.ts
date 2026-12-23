// Where things stand, computed from the flow alone (ADR-0062 §3): the longest way through the flow is a straight row;
// what only feeds a station stands behind it; what leaves the row and returns runs in front of it.
import type { Model, Part } from './model.ts';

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

export interface Place {
  x: number;
  z: number;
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
/** How many places of a Buffer are drawn. */
export const drawnPlaces = (part: Part): number => Math.min(part.capacity, PLACES);

type Edge = readonly [from: number, to: number];

const BENCH = 1.25;
const WITH_TRAY = 2.35;
const GAP = 0.15;

/** Where a person put the middle of a component, by its id: x along the flow, y to the front. */
export type Positions = ReadonlyMap<string, { readonly x: number; readonly y: number }>;

/** What can be moved by hand. A Line is the frame around its stations and follows them. */
export const canMove = (part: Part | undefined): boolean => part !== undefined && part.type !== 'Line';

/** Lays out a model. The same model and positions always give the same layout. */
export function layOut(model: Model, positions: Positions = new Map()): Layout {
  const { parts } = model;
  const key = (from: number, to: number): number => from * parts.length + to;
  const stands = parts
    .filter((part) => part.type !== 'Line' && part.type !== 'ShiftCalendar')
    .map((part) => part.index);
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
    return {
      x: 0,
      z: 0,
      left: half,
      right: half,
      back: deep,
      front: deep,
      turned: false,
      trays: [],
      trayOf: new Map(),
    };
  });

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
      if (parts[to]!.type !== 'Assembly') continue;
      place.back = WITH_TRAY;
      if (!place.trays.some((tray) => tray.side === 'back')) place.trays.push({ dx: 0, dz: -1.8, side: 'back' });
    }
    spine.forEach((k, i) => {
      if (parts[k]!.type !== 'Assembly' || i === 0) return;
      places[k]!.left = WITH_TRAY;
      places[k]!.trays.push({ dx: -1.8, dz: 0, side: 'left' });
    });

    let x = 0;
    let rear = 0;
    let fore = 1.4;
    spine.forEach((k, i) => {
      const place = places[k]!;
      if (i > 0) {
        const before = spine[i - 1]!;
        const line = parts[k]!.line;
        const same = line >= 0 && line === parts[before]!.line;
        x += places[before]!.right + (same ? 1.3 : line >= 0 || parts[before]!.line >= 0 ? 2.3 : 1.6) + place.left;
      }
      place.x = x;
    });

    // What only feeds a station stands behind it, and flows to the front.
    const behind = new Map<number, number>();
    for (const { chain, to } of feeds) {
      const target = places[to]!;
      const nth = behind.get(to) ?? 0;
      behind.set(to, nth + 1);
      let z = -target.back;
      for (const k of [...chain].reverse()) {
        const place = places[k]!;
        const half = place.left;
        z -= 1.7 + half;
        place.turned = true;
        place.x = target.x + nth * 3.4;
        place.z = z;
        z -= half;
        if (isBuffer(parts[k]!)) {
          place.back = place.front = half;
          place.left = place.right = 0.4;
        }
      }
      rear = Math.min(rear, z);
    }

    // What leaves the row, or joins it from elsewhere, stands in rows in front.
    const taken: [number, number][][] = [];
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
      const row = freeRow(taken, a, a + length);
      let at = a;
      for (const k of chain) {
        const place = places[k]!;
        at += 0.8 + place.left;
        place.x = at;
        place.z = 5.4 + row * 5;
        at += place.right + 0.8;
        fore = Math.max(fore, place.z + 1.4);
      }
    }

    // What goes back along the row runs in front of it, the shorter ways nearer.
    const inGroup = new Set(group);
    const width = ([a, b]: Edge): number => Math.abs(places[a]!.x - places[b]!.x);
    const loops = edges
      .filter(([a, b]) => !forward(a, b) && inGroup.has(a) && places[a]!.z === 0 && places[b]!.z === 0)
      .sort((p, q) => width(p) - width(q));
    const used: [number, number][][] = [];
    for (const [a, b] of loops) {
      const row = freeRow(used, Math.min(places[a]!.x, places[b]!.x), Math.max(places[a]!.x, places[b]!.x));
      lanes.set(key(a, b), 3.9 + row * 1.5);
      fore = Math.max(fore, 4.6 + row * 1.5);
    }

    const shift = start - rear;
    for (const k of group) places[k]!.z += shift;
    for (const [a, b] of loops) lanes.set(key(a, b), lanes.get(key(a, b))! + shift);
    return start + fore - rear + 3;
  }

  const moved = new Set<number>();
  const putByHand = (part: Part): void => {
    const position = positions.get(part.id);
    if (position === undefined || !canMove(part)) return;
    moved.add(part.index);
    places[part.index]!.x = position.x;
    places[part.index]!.z = position.y;
  };
  for (const part of parts) if (part.type !== 'ShiftCalendar') putByHand(part);
  // Only what a hand has changed finds a new way; all other paths stay as they were.
  const obstacles = stands.map((k) => places[k]!);
  const inTheWay = [...moved].map((k) => places[k]!);
  const paths = edges.map(([a, b]) => {
    const [from, to] = [places[a]!, places[b]!];
    const points = route(from, to, lanes.get(key(a, b)));
    const keeps = !moved.has(a) && !moved.has(b) && crossings(points, inTheWay) === 0;
    return path(a, b, keeps ? points : wayAround(parts[a]!, from, parts[b]!, to, obstacles));
  });
  const pathOf = new Map(paths.map((p) => [key(p.from, p.to), p]));
  for (const part of parts) if (part.type === 'Line') frame(part, places);
  assignTrays(model, places, into, forward);
  placeCalendars(parts, places);
  for (const part of parts) if (part.type === 'ShiftCalendar') putByHand(part);
  return { places, paths, pathOf, bounds: bounds(places) };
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

/** The best way between two places that may stand anywhere: short, with few corners, and through no station. */
function wayAround(a: Part, from: Place, b: Part, to: Place, obstacles: readonly Place[]): Points {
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
  return best;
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
    .filter((part) => part.index !== index && canMove(part) && part.type !== 'ShiftCalendar')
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
  const [middleX, middleZ] = [Math.round(x / FINE), Math.round(z / FINE)];
  let best = Infinity;
  for (let ring = 1; ring < FAR && ring * FINE <= best; ring++)
    for (let i = -ring; i <= ring; i++)
      for (const [a, b] of [
        [i, -ring],
        [i, ring],
        [-ring, i],
        [ring, i],
      ] as const) {
        const [toX, toZ] = [(middleX + a) * FINE, (middleZ + b) * FINE];
        const distance = Math.hypot(toX - x, toZ - z);
        if (distance >= best || !free(toX, toZ)) continue;
        best = distance;
        [at.x, at.y] = [toX, toZ];
      }
  return at;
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
  return (x, z) =>
    others.every(
      (other) =>
        x - own.left >= other.x + other.right ||
        x + own.right <= other.x - other.left ||
        z - own.back >= other.z + other.front ||
        z + own.front <= other.z - other.back,
    );
}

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

/** Clocks stand at the edge of the floor, behind the first station. */
function placeCalendars(parts: readonly Part[], places: Place[]): void {
  const calendars = parts.filter((part) => part.type === 'ShiftCalendar');
  if (calendars.length === 0) return;
  const box = bounds(places.filter((_, i) => parts[i]!.type !== 'ShiftCalendar'));
  calendars.forEach((part, i) => {
    const place = places[part.index]!;
    place.left = place.right = place.back = place.front = 0.9;
    place.x = box.left + 0.9 + i * 3.4;
    place.z = box.back - 5;
  });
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

/** Where a component goes that is put back: `null` for its own place, or the nearest one beside it if that is taken now. */
export function ownPlace(model: Model, positions: Positions, index: number): { x: number; y: number } | null {
  const layout = layOut(model, new Map([...positions].filter(([id]) => id !== model.parts[index]!.id)));
  const { x, z } = layout.places[index]!;
  return room(model, layout, index)(x, z) ? null : settle(model, layout, index, x, z);
}
