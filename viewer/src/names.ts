// Where a name goes that would cover a plate: names give way (ADR-0066 §4), as a plate is the only light that shows the
// state of a station with a shape of its own. It knows no page, so that it is tested without one.
import { project } from './camera.ts';
import type { Camera, Size } from './camera.ts';
import type { Layout } from './layout.ts';
import { DOWN, SIDE } from './shaders.ts';

/** Where a name is, in pixels of the drawing. */
export interface Box {
  readonly left: number;
  readonly top: number;
  readonly width: number;
  readonly height: number;
}

/** The ways a name can go: down, up, to the left and to the right. Of two that are as long, the first is taken. */
const WAYS = [
  [0, 1],
  [0, -1],
  [-1, 0],
  [1, 0],
] as const;
/** What separates two things as they are seen: a line upright or level, or along an edge of a plate. */
const LINES = [
  [1, 0],
  [0, 1],
  [DOWN, SIDE],
  [DOWN, -SIDE],
] as const;
/** As high as a plate is with its lamp. */
const HIGH = 0.23;
/** So many pixels stay free around a plate. */
const FREE = 2;
/** A name that would have to go farther could be taken for another's: so many pixels, or units of the floor near by. */
const FARTHEST = 64;
const FARTHEST_NEAR = 1.6;
/** So much shorter another way must be before a name takes it, so that it does not go to and fro as its words change. */
const SHORTER = 12;

/** How far something reaches along each of the `LINES`: from and to, one after the other. */
type Reach = Float64Array;
const REACH = 2 * LINES.length;

/** Writes it from its corners, x and y one after the other, for the thing at place `at` of a list. */
function setReach(into: Reach, at: number, corners: readonly number[]): void {
  LINES.forEach(([a, b], line) => {
    let [from, to] = [Infinity, -Infinity];
    for (let i = 0; i < corners.length; i += 2) {
      const along = a * corners[i]! + b * corners[i + 1]!;
      from = Math.min(from, along);
      to = Math.max(to, along);
    }
    into[at * REACH + 2 * line] = from;
    into[at * REACH + 2 * line + 1] = to;
  });
}

const cover = (one: Box, other: Box): boolean =>
  one.left < other.left + other.width &&
  other.left < one.left + one.width &&
  one.top < other.top + other.height &&
  other.top < one.top + one.height;

/** Where a name goes, and which of the ways that is; -1 if it stays. */
export interface Given {
  readonly dx: number;
  readonly dy: number;
  readonly way: number;
}
const STAYS: Given = { dx: 0, dy: 0, way: -1 };

export class Plates {
  readonly #layout: Layout;
  /** What the plates were taken from: a layout gets new places when a hand moves something or the shapes change. */
  #places: Layout['places'] = [];
  /** Each plate for a camera at the middle of the floor, with one pixel per unit, from the left to the right. */
  #plates: Reach = new Float64Array(0);
  #count = 0;
  /** The same in pixels of the picture. */
  #seen: Reach = new Float64Array(0);
  /** The widest plate, in units and in pixels. */
  #widest = 0;
  #wide = 0;
  #farthest = FARTHEST;
  /** The name that is looked at, and the plates it could meet on its way. */
  readonly #name: Reach = new Float64Array(REACH);
  #near = new Int32Array(0);
  #nearCount = 0;
  /** How many times a name was held against a plate since `look`: a test bounds it. */
  looked = 0;

  constructor(layout: Layout) {
    this.#layout = layout;
  }

  #take({ places }: Layout): void {
    this.#places = places;
    const all = places.flatMap(({ x, z, plate }) => {
      if (plate === null) return [];
      const corners = [-1, 1].flatMap((a) =>
        [-1, 1].flatMap((b) =>
          [0, HIGH].flatMap((y) => {
            const [right, up] = project(x + plate.dx + (a * plate.width) / 2, z + plate.dz + (b * plate.depth) / 2, y);
            return [right, -up];
          }),
        ),
      );
      const reach = new Float64Array(REACH);
      setReach(reach, 0, corners);
      return [reach];
    });
    all.sort((a, b) => a[0]! - b[0]!);
    this.#count = all.length;
    this.#plates = new Float64Array(all.length * REACH);
    all.forEach((reach, i) => {
      this.#plates.set(reach, i * REACH);
    });
    this.#seen = new Float64Array(all.length * REACH);
    this.#near = new Int32Array(all.length);
    this.#widest = Math.max(0, ...all.map((reach) => reach[1]! - reach[0]!));
  }

  /** Whether there is any plate that a name could cover, as of the last `look`. */
  get any(): boolean {
    return this.#count > 0;
  }

  /** Where the plates are now. */
  look(camera: Camera, { width, height }: Size): void {
    if (this.#places !== this.#layout.places) this.#take(this.#layout);
    const [right, up] = project(camera.x, camera.z);
    const [x, y] = [width / 2 - right * camera.zoom, height / 2 + up * camera.zoom];
    this.#farthest = Math.max(FARTHEST, FARTHEST_NEAR * camera.zoom);
    this.#wide = this.#widest * camera.zoom;
    this.looked = 0;
    for (let line = 0; line < LINES.length; line++) {
      const move = LINES[line]![0] * x + LINES[line]![1] * y;
      for (let i = 2 * line; i < this.#seen.length; i += REACH) {
        this.#seen[i] = this.#plates[i]! * camera.zoom + move;
        this.#seen[i + 1] = this.#plates[i + 1]! * camera.zoom + move;
      }
    }
  }

  /** Whether a name there covers part of a plate. */
  covered(box: Box): boolean {
    this.#setName(box);
    for (let i = this.#firstAt(box.left); i < this.#count && this.#seen[i * REACH]! < box.left + box.width; i++)
      if (this.#meets(i, 0, 0, 0)) return true;
    return false;
  }

  /**
   * Where a name goes that covers a plate: the shortest way on which it comes to cover none, and no other name if there
   * is such a way. `null` if that is too far, unless it has to be shown. `before` is the way it went in the last picture.
   */
  giveWay(box: Box, names: readonly Box[], before: number, must: boolean): Given | null {
    if (!this.covered(box)) return STAYS;
    let best = -1;
    let bestFar = 0;
    let least = Infinity;
    for (let way = 0; way < WAYS.length; way++) {
      const [x, y] = WAYS[way]!;
      const far = this.#farOn(box, x, y, must ? Infinity : this.#farthest);
      if (far === Infinity) continue;
      const there = { ...box, left: box.left + x * far, top: box.top + y * far };
      const others = names.some((name) => cover(there, name)) ? 2 * this.#farthest : 0;
      const costs = far + others - (way === before ? SHORTER : 0);
      if (costs < least) [best, bestFar, least] = [way, far, costs];
    }
    return best < 0 ? null : { dx: WAYS[best]![0] * bestFar, dy: WAYS[best]![1] * bestFar, way: best };
  }

  #setName({ left, top, width, height }: Box): void {
    setReach(this.#name, 0, [left, top, left + width, top, left, top + height, left + width, top + height]);
  }

  /** The first plate that may reach to the right of `left`. */
  #firstAt(left: number): number {
    let low = 0;
    let high = this.#count;
    while (low < high) {
      const middle = (low + high) >> 1;
      if (this.#seen[middle * REACH]! > left - this.#wide) high = middle;
      else low = middle + 1;
    }
    return low;
  }

  /** Whether the name meets a plate when it has gone so far one way. */
  #meets(plate: number, x: number, y: number, far: number): boolean {
    this.looked++;
    for (let line = 0; line < LINES.length; line++) {
      const move = (LINES[line]![0] * x + LINES[line]![1] * y) * far;
      const at = plate * REACH + 2 * line;
      if (this.#name[2 * line]! + move >= this.#seen[at + 1]! || this.#seen[at]! >= this.#name[2 * line + 1]! + move)
        return false;
    }
    return true;
  }

  /** How far a name goes one way until it covers no plate; `Infinity` if that is farther than `most`. */
  #farOn({ left, top, width, height }: Box, x: number, y: number, most: number): number {
    // Only what lies on the strip that it goes along can be in its way.
    const [from, to] = [x < 0 ? left - most : left, left + width + (x > 0 ? most : 0)];
    const [above, below] = [y < 0 ? top - most : top, top + height + (y > 0 ? most : 0)];
    this.#nearCount = 0;
    for (let i = this.#firstAt(from); i < this.#count && this.#seen[i * REACH]! < to; i++) {
      this.looked++;
      const [upper, lower] = [this.#seen[i * REACH + 2]!, this.#seen[i * REACH + 3]!];
      if (this.#seen[i * REACH + 1]! > from && upper < below && lower > above) this.#near[this.#nearCount++] = i;
    }
    let far = 0;
    // Each plate is left behind once, so that this ends.
    for (let met = true; met;) {
      met = false;
      for (let k = 0; k < this.#nearCount; k++) {
        const plate = this.#near[k]!;
        if (!this.#meets(plate, x, y, far)) continue;
        met = true;
        far += this.#past(plate, x, y, far) + FREE;
        if (far > most) return Infinity;
        // It never comes back to this one.
        this.#near[k--] = this.#near[--this.#nearCount]!;
      }
    }
    return far;
  }

  /** How much farther it goes until it has left a plate behind. */
  #past(plate: number, x: number, y: number, far: number): number {
    let least = Infinity;
    for (let line = 0; line < LINES.length; line++) {
      const goes = LINES[line]![0] * x + LINES[line]![1] * y;
      const at = plate * REACH + 2 * line;
      if (goes > 0) least = Math.min(least, (this.#seen[at + 1]! - this.#name[2 * line]!) / goes - far);
      else if (goes < 0) least = Math.min(least, (this.#name[2 * line + 1]! - this.#seen[at]!) / -goes - far);
    }
    return least;
  }
}
