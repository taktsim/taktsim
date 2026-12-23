// The arrays between the scene and the graphics chip: filled anew for each picture, never allocated for one.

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

export interface Batches {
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

/** Room for a model of so many components. What does not fit is left out of the picture, not out of the run. */
export const makeBatches = (components: number): Batches => ({
  boxes: batch(Math.max(9_000, Math.min(120_000, components * 60)), false),
  beams: batch(Math.max(64, components), false),
  lamps: batch(Math.max(64, components), true),
});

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

export function addLamp(to: Batch, x: number, z: number, reach: number, ring: number, light: number): void {
  if (to.count >= to.most) return;
  const i = to.count++;
  to.origins[i * 4] = x;
  to.origins[i * 4 + 1] = z;
  to.origins[i * 4 + 2] = reach;
  to.origins[i * 4 + 3] = ring;
  to.lights[i] = light;
}
