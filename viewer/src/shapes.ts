// The shapes of a person's own, from the file beside the model (ADR-0066). The program has checked the file and sends its
// solids as numbers; here each shape becomes triangles, once.
import type { LoadError } from './connection.ts';
import type { ComponentType, Part } from './model.ts';

/** To the right, to the front and up: from the middle of the station on the floor, or of a unit's underside. */
export type Three = readonly [right: number, front: number, up: number];

export type Course = 'swing' | 'hold' | 'round';

/** Eight corners, four in a round and the four that they lead to; or two round ends (`from`, `to`, `across`, `up`). */
export type Solid =
  | { readonly block: readonly number[] }
  | { readonly round: readonly number[]; readonly taper: number };

export type Motion = { readonly course: Course } & (
  | { readonly slide: Three }
  | { readonly axis: 'right' | 'front' | 'up'; readonly around: Three; readonly degrees: number }
);

export interface Piece {
  readonly solids: readonly Solid[];
  /** How far it stands out: plain, soft or strong. */
  readonly tone: number;
  readonly lit?: boolean;
  /** Which of the motions it follows. */
  readonly moves?: number;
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
  readonly way: Float32Array;
  readonly look: Float32Array;
  readonly index: Uint16Array;
}

export interface StationShape {
  readonly width: number;
  readonly depth: number;
  readonly height: number;
  /** Where a unit lies while it is worked on. */
  readonly work: Three;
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

export class Shapes {
  readonly #stations: ReadonlyMap<string, StationShape>;
  readonly #units: ReadonlyMap<string, UnitShape>;
  readonly #others: UnitShape | null;

  constructor({ shapes, stations, units, other_units: others }: Omit<ShapesFile, 'file' | 'errors'>) {
    const described = new Map(
      Object.entries(shapes).map(([name, { size, work, motions, parts }]): [string, StationShape] => {
        const [width, depth, height] = size;
        const mesh = triangles(parts, motions, (part) => [STATION_TONES[part.tone]!, part.lit === true ? 1 : 0]);
        return [name, { width, depth, height, work, mesh }];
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

const COURSES: Readonly<Record<Course, number>> = { swing: 1, hold: 2, round: 3 };
const AXES = { right: 1, front: 2, up: 3 } as const;

/** Turns parts into triangles; `tones` gives how far each goes to the ink by itself, and how much of the light it takes. */
export function triangles(
  parts: readonly Piece[],
  motions: readonly Motion[],
  tones: (part: Piece) => readonly [tone: number, light: number],
): Mesh {
  const made = { corner: [], normal: [], inside: [], way: [], look: [], index: [] } as Record<keyof Mesh, number[]>;
  let count = 0;
  for (const part of parts) {
    const motion = part.moves === undefined ? undefined : motions[part.moves]!;
    const turns = motion !== undefined && 'axis' in motion;
    const way =
      motion === undefined
        ? [0, 0, 0, 0]
        : 'axis' in motion
          ? [...vectors(motion.around)[0]!, (motion.degrees * Math.PI) / 180]
          : [...vectors(motion.slide)[0]!, 0];
    const how = motion === undefined ? 0 : COURSES[motion.course] + 4 * ('axis' in motion ? AXES[motion.axis] : 0);
    const look = [how, ...tones(part)];
    const add = (corner: Vector, normal: Vector, inside: readonly number[]): number => {
      made.corner.push(...corner);
      made.normal.push(...normal);
      made.inside.push(...inside);
      made.way.push(...way);
      made.look.push(...look);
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
  return { ...(packed as unknown as Omit<Mesh, 'index'>), index: new Uint16Array(index) };
}
