// The arrays between the scene and the graphics chip: filled anew for each picture, never allocated for one.
import type { Mesh } from './shapes.ts';

/** Boxes, beams or lamps: `origins` has four numbers for each, `sizes` three. */
export interface Batch {
  count: number;
  readonly most: number;
  readonly origins: Float32Array;
  /** `null` for lamps, which are flat. */
  readonly sizes: Float32Array | null;
  /** Colours as four bytes: red, green, blue, strength. */
  readonly edges: Uint32Array;
  readonly lights: Uint32Array;
}

/** One shape of a person's own, and where it stands: each time with its own light and its own moment of the cycle. */
export interface Copies {
  readonly mesh: Mesh;
  /** `origins`: x, y, z, and how far it has risen from the floor; `sizes`: how far each course of a motion is. */
  readonly batch: Batch;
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

/** Room for copies of a shape. */
export const makeCopies = (mesh: Mesh, most: number): Copies => ({ mesh, batch: batch(most, false) });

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
  to: Batch,
  x: number,
  y: number,
  z: number,
  risen: number,
  courses: Readonly<Float64Array> | null,
  edge: number,
  light: number,
): boolean {
  if (to.count >= to.most || to.sizes === null) return false;
  const i = to.count++;
  to.origins[i * 4] = x;
  to.origins[i * 4 + 1] = y;
  to.origins[i * 4 + 2] = z;
  to.origins[i * 4 + 3] = risen;
  for (let course = 0; course < 3; course++) to.sizes[i * 3 + course] = courses?.[course] ?? 0;
  to.edges[i] = edge;
  to.lights[i] = light;
  return true;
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
