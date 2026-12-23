// The arrays between the scene and the graphics chip: filled anew for each picture, never allocated for one.
import { MOTIONS } from './shapes.ts';
import type { Mesh } from './shapes.ts';

/** Boxes, beams or lamps: `origins` has four numbers for each, `sizes` three. */
export interface Batch {
  count: number;
  readonly most: number;
  readonly origins: Float32Array;
  /** `null` for lamps, which are flat, and for shapes, which have their own. */
  readonly sizes: Float32Array | null;
  /** Colours as four bytes: red, green, blue, strength. */
  readonly edges: Uint32Array;
  readonly lights: Uint32Array;
}

/** What each station with a shape has of its own: for each motion how far out it is and how bright, and its state. */
export interface Moments {
  readonly outs: readonly [Float32Array, Float32Array];
  /** From 0 to 255. */
  readonly glows: readonly [Uint8Array, Uint8Array];
  readonly states: Uint32Array;
}

/** One shape of a person's own, and where it stands: each time with its own light and its own moment of the cycle. */
export interface Copies {
  readonly mesh: Mesh;
  /** `origins`: x, y, z, and how far it has risen from the floor. */
  readonly batch: Batch;
  /** `null` for units, which do not move. */
  readonly moments: Moments | null;
}

export interface Batches {
  readonly copies: readonly Copies[];
  /** Where there are plates: all else that stands on the floor. It is drawn before them, so that it hides none. */
  readonly standing: Batch;
  /** The plates that show the state of stations with a shape. */
  readonly plates: Batch;
  readonly boxes: Batch;
  readonly beams: Batch;
  readonly lamps: Batch;
}

function batch(most: number, flat: boolean): Batch {
  return {
    count: 0,
    most,
    origins: new Float32Array(most * 4),
    sizes: flat ? null : new Float32Array(most * 3),
    edges: new Uint32Array(flat ? 0 : most),
    lights: new Uint32Array(most),
  };
}

/** Room for copies of a shape: of a station, or of a unit. */
export const makeCopies = (mesh: Mesh, most: number, moves: boolean): Copies => ({
  mesh,
  batch: { ...batch(most, true), edges: new Uint32Array(most) },
  moments: moves
    ? {
        outs: [new Float32Array(most * 4), new Float32Array(most * 4)],
        glows: [new Uint8Array(most * 4), new Uint8Array(most * 4)],
        states: new Uint32Array(most),
      }
    : null,
});

/** Boxes of one plate: itself, and the steps of the cycle on its edge. */
const PLATE = 10;

/**
 * Room for a model of so many components, `plated` of them with a plate. What does not fit is left out of the picture, not
 * out of the run.
 */
export const makeBatches = (components: number, plated = 0, copies: readonly Copies[] = []): Batches => {
  const boxes = Math.max(9_000, Math.min(120_000, components * 60));
  return {
    copies,
    standing: batch(plated > 0 ? boxes : 0, false),
    plates: batch(plated * PLATE, false),
    boxes: batch(boxes, false),
    beams: batch(Math.max(64, components), false),
    lamps: batch(Math.max(64, components), true),
  };
};

export function addBox(
  to: Batch,
  x: number,
  y: number,
  z: number,
  width: number,
  height: number,
  depth: number,
  edge: number,
  light: number,
  kind: number,
): void {
  if (to.count >= to.most || height <= 0 || to.sizes === null) return;
  const i = to.count++;
  to.origins[i * 4] = x;
  to.origins[i * 4 + 1] = y;
  to.origins[i * 4 + 2] = z;
  to.origins[i * 4 + 3] = kind;
  to.sizes[i * 3] = width;
  to.sizes[i * 3 + 1] = height;
  to.sizes[i * 3 + 2] = depth;
  to.edges[i] = edge;
  to.lights[i] = light;
}

/** One more copy of a shape; `false` if there is no room for it. */
export function addCopy(
  { batch: to }: Copies,
  x: number,
  y: number,
  z: number,
  risen: number,
  edge: number,
  light: number,
): boolean {
  if (to.count >= to.most) return false;
  const i = to.count++;
  to.origins[i * 4] = x;
  to.origins[i * 4 + 1] = y;
  to.origins[i * 4 + 2] = z;
  to.origins[i * 4 + 3] = risen;
  to.edges[i] = edge;
  to.lights[i] = light;
  return true;
}

/** The moment of the station that was added last. */
export function setMoment(
  { batch: { count }, moments }: Copies,
  outs: Readonly<Float64Array>,
  glows: Readonly<Float64Array>,
  state: number,
): void {
  if (moments === null || count === 0) return;
  for (let motion = 0; motion < MOTIONS; motion++) {
    const [half, at] = [motion < 4 ? 0 : 1, (count - 1) * 4 + (motion % 4)] as const;
    moments.outs[half][at] = outs[motion]!;
    moments.glows[half][at] = Math.round(glows[motion]! * 255);
  }
  moments.states[count - 1] = state;
}

export function addLamp(to: Batch, x: number, z: number, reach: number, ring: number, light: number): void {
  if (to.count >= to.most) return;
  const i = to.count++;
  to.origins[i * 4] = x;
  to.origins[i * 4 + 1] = z;
  to.origins[i * 4 + 2] = reach;
  to.origins[i * 4 + 3] = ring;
  to.lights[i] = light;
}
