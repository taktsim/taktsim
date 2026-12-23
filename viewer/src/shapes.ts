// The shapes of a person's own, from the file beside the model (ADR-0066). The program has checked the file and sends its
// solids as numbers; here each shape becomes triangles, once.
import type { LoadError } from './connection.ts';
import type { ComponentType, Part } from './model.ts';
import { meanOut, risesOf } from './motion.ts';
import type { Motion, Three } from './motion.ts';

/** Eight corners, four in a round and the four that they lead to; or two round ends (`from`, `to`, `across`, `up`). */
export type Solid =
  | { readonly block: readonly number[] }
  | { readonly round: readonly number[]; readonly taper: number };

export interface Piece {
  readonly solids: readonly Solid[];
  /** How far it stands out: plain, soft or strong; or glass or mesh, to look through. */
  readonly tone: number;
  /** Whether it shines while the station works; or the motion that it shines with. */
  readonly lit?: boolean | number;
  /** A signal lamp has the light and the colour of the state. */
  readonly signal?: boolean;
  /** Which of the motions it follows, one after the other. */
  readonly moves?: readonly number[];
}

/** What the program says of the file. */
export interface ShapesFile {
  readonly file: string;
  /** Why the file does not load; the shapes are then the last ones that did. */
  readonly errors: readonly LoadError[];
  readonly shapes: Readonly<
    Record<
      string,
      { readonly size: Three; readonly work: Three; readonly motions: readonly Motion[]; readonly parts: Piece[] }
    >
  >;
  readonly stations: Readonly<Record<string, string>>;
  readonly units: Readonly<Record<string, { readonly parts: readonly Piece[] }>>;
  readonly other_units?: { readonly parts: readonly Piece[] };
}

/** Triangles for the chip: for each corner, what `shaders.ts` says beside `shapeVertex`. */
export interface Mesh {
  readonly corner: Float32Array;
  readonly normal: Float32Array;
  readonly inside: Float32Array;
  readonly look: Float32Array;
  readonly moves: Float32Array;
  readonly index: Uint16Array;
  /** Of each motion of the shape: what it does, and the way. The same for all corners. */
  readonly kinds: Float32Array;
  readonly ways: Float32Array;
}

/** How many motions a shape has at most, and how many a part follows. */
export const MOTIONS = 8;
const JOINTS = 3;

/** A motion of a shape, with what is known of it once and for all. */
export interface Moving {
  readonly motion: Motion;
  /** How far out it is over a whole cycle. */
  readonly mean: number;
  /** How often in a cycle a light that follows it goes up. */
  readonly rises: number;
  /** Whether lit parts grow with it, which flash like a light if it goes fast. */
  readonly shines: boolean;
}

export interface StationShape {
  readonly width: number;
  readonly depth: number;
  readonly height: number;
  /** Where a unit lies while it is worked on. */
  readonly work: Three;
  readonly motions: readonly Moving[];
  readonly mesh: Mesh;
}

export interface UnitShape {
  readonly width: number;
  readonly depth: number;
  readonly height: number;
  /** Where the mark of its variant lies: to the right, to the front and up. */
  readonly mark: Three;
  readonly mesh: Mesh;
}

/** What shows by its symbol how much it holds keeps that symbol, whatever the file says. */
const CAN_HAVE: ReadonlySet<ComponentType> = new Set(['Machine', 'Assembly', 'Split', 'Inspection']);

/** How far the tones of a station's parts go from its dark faces to the ink, and how bright those of a unit are. */
const STATION_TONES = [0, 0.09, 0.2];
const UNIT_TONES = [1, 0.62, 0.2];
/** The tones from here on are of what one looks through: glass, and mesh. */
const THROUGH = 3;

export class Shapes {
  readonly #stations: ReadonlyMap<string, StationShape>;
  readonly #units: ReadonlyMap<string, UnitShape>;
  readonly #others: UnitShape | null;

  constructor({ shapes, stations, units, other_units: others }: Omit<ShapesFile, 'file' | 'errors'>) {
    const described = new Map(
      Object.entries(shapes).map(([name, { size, work, motions, parts }]): [string, StationShape] => {
        const [width, depth, height] = size;
        const shines = ({ lit, signal }: Piece): number => (signal === true || (lit ?? false) !== false ? 1 : 0);
        const mesh = triangles(parts, motions, (part) => [STATION_TONES[part.tone] ?? 0, shines(part)]);
        const moving = motions.map((motion, i) => ({
          motion,
          mean: meanOut(motion),
          rises: risesOf(motion),
          shines: 'grow' in motion && parts.some((part) => shines(part) > 0 && part.moves?.includes(i) === true),
        }));
        return [name, { width, depth, height, work, motions: moving, mesh }];
      }),
    );
    this.#stations = new Map(Object.entries(stations).map(([id, name]) => [id, described.get(name)!]));
    this.#units = new Map(Object.entries(units).map(([id, { parts }]) => [id, unitShape(parts)]));
    this.#others = others === undefined ? null : unitShape(others.parts);
  }

  /** The shape of a station, or `null` for its symbol. */
  station(part: Pick<Part, 'id' | 'type'>): StationShape | null {
    return CAN_HAVE.has(part.type) ? (this.#stations.get(part.id) ?? null) : null;
  }

  /** The shape of a unit of a material, or `null` for the box that the page draws by itself. */
  unit(material: string): UnitShape | null {
    return this.#units.get(material) ?? this.#others;
  }
}

export const NO_SHAPES = new Shapes({ shapes: {}, stations: {}, units: {} });

/** The width of the mark for up to three variants, and its length. */
const MARK = [0.1, 0.46] as const;

function unitShape(parts: readonly Piece[]): UnitShape {
  const mesh = triangles(parts, [], (part) => [0, UNIT_TONES[part.tone]!]);
  const boxes = parts.flatMap((part) => part.solids.map((solid) => reach(corners(solid))));
  const whole = reach(boxes.flatMap(({ low, high }) => [low, high]));
  // On the highest solid that has room for the mark; without one, on the highest.
  const roomy = boxes.filter(({ low, high }) => high[0] - low[0] >= MARK[0] && high[2] - low[2] >= MARK[1]);
  const { low, high } = (roomy.length > 0 ? roomy : boxes).reduce((a, b) => (b.high[1] > a.high[1] ? b : a));
  return {
    width: 2 * Math.max(whole.high[0], -whole.low[0]),
    depth: 2 * Math.max(whole.high[2], -whole.low[2]),
    height: whole.high[1],
    mark: [(low[0] + high[0]) / 2, (low[2] + high[2]) / 2, high[1]],
    mesh,
  };
}

// ---------- triangles ----------

/** A point or a way in the drawing: x to the right, y up, z to the front. */
type Vector = readonly [x: number, y: number, z: number];

/** How many corners stand for a round edge, as the program counts them. */
const RIM = 24;
/** What is shorter is no side. */
const NOTHING = 1e-5;

const plus = (a: Vector, b: Vector, by = 1): Vector => [a[0] + b[0] * by, a[1] + b[1] * by, a[2] + b[2] * by];
const minus = (a: Vector, b: Vector): Vector => plus(a, b, -1);
const dot = (a: Vector, b: Vector): number => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
const cross = (a: Vector, b: Vector): Vector => [
  a[1] * b[2] - a[2] * b[1],
  a[2] * b[0] - a[0] * b[2],
  a[0] * b[1] - a[1] * b[0],
];
const long = (a: Vector): number => Math.hypot(...a);
const unit = (a: Vector): Vector => plus([0, 0, 0], a, 1 / (long(a) || 1));
const average = (points: readonly Vector[]): Vector =>
  points.reduce((sum, point) => plus(sum, point, 1 / points.length), [0, 0, 0]);
/** Whether a side that looks this way can be seen: everybody looks from the front, the right and above. */
const seen = (normal: Vector): boolean => normal[0] + normal[1] + normal[2] > 1e-6;

/** The points in a row of numbers, each to the right, to the front and up. */
const vectors = (numbers: readonly number[]): Vector[] =>
  Array.from({ length: numbers.length / 3 }, (_, i) => [numbers[i * 3]!, numbers[i * 3 + 2]!, numbers[i * 3 + 1]!]);

/** The corners of a solid; of a round one, the first end and then the second. */
function corners(solid: Solid): Vector[] {
  if ('block' in solid) return vectors(solid.block);
  const [from, to, across, up] = vectors(solid.round) as [Vector, Vector, Vector, Vector];
  const rim = (middle: Vector, size: number): Vector[] =>
    Array.from({ length: RIM }, (_, i) => {
      const angle = (i / RIM) * 2 * Math.PI;
      return plus(plus(middle, across, Math.cos(angle) * size), up, Math.sin(angle) * size);
    });
  return [...rim(from, 1), ...rim(to, solid.taper)];
}

function reach(points: readonly Vector[]): { low: Vector; high: Vector } {
  const over = (of: (...values: number[]) => number): Vector =>
    [0, 1, 2].map((axis) => of(...points.map((point) => point[axis]!))) as unknown as Vector;
  return { low: over(Math.min), high: over(Math.max) };
}

/** What a motion does, as `shaders.ts` knows it. */
const SLIDES = 0;
const AXES = { right: 1, front: 2, up: 3 } as const;
const GROWS = 4;

/** Four numbers for each motion: how far it slides, or a place, and the angle or the size at the start. */
function waysOf(motions: readonly Motion[]): Pick<Mesh, 'kinds' | 'ways'> {
  const [kinds, ways] = [new Float32Array(MOTIONS), new Float32Array(MOTIONS * 4)];
  motions.forEach((motion, i) => {
    const [kind, place, last] =
      'slide' in motion
        ? [SLIDES, motion.slide, 0]
        : 'axis' in motion
          ? [AXES[motion.axis], motion.around, (motion.degrees * Math.PI) / 180]
          : [GROWS, motion.around, motion.grow];
    kinds[i] = kind;
    ways.set([...vectors(place)[0]!, last], i * 4);
  });
  return { kinds, ways };
}

/** Turns parts into triangles; `tones` gives how far each goes to the ink by itself, and how much of the light it takes. */
export function triangles(
  parts: readonly Piece[],
  motions: readonly Motion[],
  tones: (part: Piece) => readonly [tone: number, light: number],
): Mesh {
  const made = { corner: [], normal: [], inside: [], look: [], moves: [], index: [] } as Record<
    Exclude<keyof Mesh, 'kinds' | 'ways'>,
    number[]
  >;
  let count = 0;
  for (const part of parts) {
    const joints = part.moves ?? [];
    const turns = joints.some((at) => 'axis' in motions[at]!);
    const moves = Array.from({ length: JOINTS }, (_, i) => joints[i] ?? -1);
    // A light follows a motion, the work (-1) or the state (-2).
    const follows = part.signal === true ? -2 : typeof part.lit === 'number' ? part.lit : -1;
    const look = [...tones(part), follows, Math.max(0, part.tone - THROUGH + 1)];
    const add = (corner: Vector, normal: Vector, inside: readonly number[]): number => {
      made.corner.push(...corner);
      made.normal.push(...normal);
      made.inside.push(...inside);
      made.look.push(...look);
      made.moves.push(...moves);
      return count++;
    };

    /** A flat side. What nobody can ever see is left out. */
    const flat = (points: readonly Vector[], middle: Vector): void => {
      // Corners that fall together, as at the low side of a wedge, are one.
      let side = points.filter((point, i) => long(minus(point, points[(i + 1) % points.length]!)) > NOTHING);
      if (side.length < 3) return;
      let normal = unit(cross(minus(side[1]!, side[0]!), minus(side[2]!, side[0]!)));
      if (dot(normal, minus(side[0]!, middle)) < 0) {
        side = side.toReversed();
        normal = minus([0, 0, 0], normal);
      }
      if (!turns && !seen(normal)) return;
      // How far each corner is from each edge, as a part of the farthest one: the outline is drawn where that is 0.
      const from = side.map((start, edge) => {
        const along = unit(minus(side[(edge + 1) % side.length]!, start));
        const away = side.map((point) => long(cross(along, minus(point, start))));
        const most = Math.max(...away);
        return away.map((distance) => (most > NOTHING ? distance / most : 1));
      });
      const at = side.map((point, i) =>
        add(
          point,
          normal,
          [0, 1, 2, 3].map((edge) => from[edge]?.[i] ?? 1),
        ),
      );
      for (let i = 1; i + 1 < at.length; i++) made.index.push(at[0]!, at[i]!, at[i + 1]!);
    };

    const round = (solid: Extract<Solid, { readonly round: unknown }>): void => {
      const [from, to, across, up] = vectors(solid.round) as [Vector, Vector, Vector, Vector];
      const all = corners(solid);
      const ends = [all.slice(0, RIM), all.slice(RIM)] as const;
      const axis = minus(to, from);
      const right = dot(cross(across, up), axis) > 0;
      const triangle = (a: number, b: number, c: number): void => {
        made.index.push(...(right ? [a, b, c] : [a, c, b]));
      };
      const tip = solid.taper * Math.max(long(across), long(up)) < NOTHING;
      const normals = Array.from({ length: RIM }, (_, i) => {
        const angle = (i / RIM) * 2 * Math.PI;
        // Where the ellipse looks to, over how far that side is from the middle.
        const out = plus(
          plus([0, 0, 0], across, Math.cos(angle) / dot(across, across)),
          up,
          Math.sin(angle) / dot(up, up),
        );
        return unit(plus(unit(out), axis, (1 - solid.taper) / long(out) / dot(axis, axis)));
      });
      const rings = ends.map((end, nth) =>
        end.map((point, i) => add(point, normals[i]!, nth === 0 ? [0, 1, 1, 1] : [1, tip ? 1 : 0, 1, 1])),
      ) as [number[], number[]];
      for (let i = 0; i < RIM; i++) {
        const next = (i + 1) % RIM;
        if (!turns && !seen(plus(normals[i]!, normals[next]!))) continue;
        triangle(rings[0][i]!, rings[0][next]!, rings[1][next]!);
        if (!tip) triangle(rings[0][i]!, rings[1][next]!, rings[1][i]!);
      }
      ends.forEach((end, nth) => {
        const normal = unit(plus([0, 0, 0], axis, nth === 0 ? -1 : 1));
        if ((nth === 1 && tip) || (!turns && !seen(normal))) return;
        const middle = add(nth === 0 ? from : to, normal, [1, 1, 1, 1]);
        const rim = end.map((point) => add(point, normal, [0, 1, 1, 1]));
        for (let i = 0; i < RIM; i++) {
          const [a, b] = [rim[i]!, rim[(i + 1) % RIM]!];
          if (nth === 0) triangle(middle, b, a);
          else triangle(middle, a, b);
        }
      });
    };

    for (const solid of part.solids) {
      if ('round' in solid) {
        round(solid);
        continue;
      }
      const c = corners(solid);
      const middle = average(c);
      flat(c.slice(0, 4), middle);
      flat(c.slice(4), middle);
      for (let i = 0; i < 4; i++) flat([c[i]!, c[(i + 1) % 4]!, c[4 + ((i + 1) % 4)]!, c[4 + i]!], middle);
    }
  }
  const { index, ...numbers } = made;
  const packed = Object.fromEntries(Object.entries(numbers).map(([name, list]) => [name, new Float32Array(list)]));
  return {
    ...(packed as unknown as Omit<Mesh, 'index' | 'kinds' | 'ways'>),
    index: new Uint16Array(index),
    ...waysOf(motions),
  };
}
