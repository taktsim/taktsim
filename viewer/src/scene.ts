// What is drawn at a moment, as plain arrays of boxes, beams and lamps. The look is spec §14.
import { addBox, addCopy, addLamp, makeBatches, makeCopies, setMoment } from './batch.ts';
import type { Batch, Batches, Copies } from './batch.ts';
import { project } from './camera.ts';
import type { Camera, Size } from './camera.ts';
import type { Colour, LightMap } from './draw.ts';
import { dark, Glow, GROWN, lightsAt, noLights, WORK } from './glow.ts';
import { drawnPlaces, isBuffer, PITCH, PLACES } from './layout.ts';
import type { Layout, Path, Place, Side } from './layout.ts';
import type { ComponentType, Model, Part } from './model.ts';
import { ease, outAt } from './motion.ts';
import { pathKey } from './run.ts';
import type { CalendarState, ComponentTrack, LineState, StationState, Tracks } from './run.ts';
import { ALL, STEP, TOP } from './shaders.ts';
import { MOTIONS, NO_SHAPES } from './shapes.ts';
import type { Mesh, Shapes, StationShape, UnitShape } from './shapes.ts';
import type { Theme } from './theme.ts';
import {
  countInside,
  cycleProgress,
  delivered,
  lastAt,
  noTime,
  openCycle,
  scrapped,
  shares,
  stateIndex,
} from './tracks.ts';

/** Of the units that have left a component, how many of the latest are drawn on their way at most. */
const MOST_GLIDING = 400;
/** From this speed on, a station's light is its share of working time over the last half second of watching. */
export const FAST = 600;

export interface Frame {
  /** Seconds of the run. */
  time: number;
  /** Milliseconds of the person's clock, for what moves by itself. */
  now: number;
  /** Seconds of the run in one second of watching. */
  speed: number;
  /** A paused view shows the exact state, and nothing in it moves by itself. */
  paused: boolean;
  theme: Theme;
  /** The person asked for less motion. */
  calm: boolean;
  camera: Camera;
  size: Size;
  /** When each component began to rise from the floor, in the time of `now`. */
  born: readonly number[];
}

/** How long a unit is under way in the drawing, in seconds of the run: the trace only knows when it arrives. */
export const glideTime = (speed: number): number => Math.min(13, Math.max(1.2, speed * 0.32));

function pack(colour: Colour, strength: number): number {
  const byte = (x: number): number => Math.round(Math.max(0, Math.min(1, x)) * 255);
  return (byte(colour[0]) | (byte(colour[1]) << 8) | (byte(colour[2]) << 16) | (byte(strength) << 24)) >>> 0;
}

function packMixed(a: Colour, b: Colour, share: number, strength: number): number {
  const at = (i: 0 | 1 | 2): number => Math.round((a[i] + (b[i] - a[i]) * share) * 255);
  return (at(0) | (at(1) << 8) | (at(2) << 16) | (Math.round(strength * 255) << 24)) >>> 0;
}

/** A box of a symbol: middle, bottom, size; `lamp` marks the surface that is lit while the station works. */
interface Piece {
  readonly x: number;
  readonly y: number;
  readonly z: number;
  readonly width: number;
  readonly height: number;
  readonly depth: number;
  readonly lamp: boolean;
}

const piece = (x: number, y: number, z: number, width: number, height: number, depth: number, lamp = false): Piece => ({
  x,
  y,
  z,
  width,
  height,
  depth,
  lamp,
});

const bench = piece(0, 0, 0, 2.4, 0.42, 2.4);
const SYMBOLS: Readonly<Record<Exclude<ComponentType, 'Buffer' | 'Line'>, readonly Piece[]>> = {
  Machine: [
    bench,
    piece(0, 0.42, 0, 1.7, 0.1, 1.5, true),
    piece(0, 0.42, -1.02, 2.4, 1.7, 0.34),
    piece(0, 1.86, -0.72, 2.4, 0.26, 0.26),
  ],
  Assembly: [
    bench,
    piece(0, 0.42, 0, 1.7, 0.1, 1.5, true),
    ...[-1.08, 1.08].flatMap((x) => [-1.08, 1.08].map((z) => piece(x, 0.42, z, 0.2, 1.75, 0.2))),
    piece(0, 2.17, -1.08, 2.36, 0.18, 0.2),
    piece(0, 2.17, 1.08, 2.36, 0.18, 0.2),
    piece(-1.08, 2.17, 0, 0.2, 0.18, 1.96),
    piece(1.08, 2.17, 0, 0.2, 0.18, 1.96),
  ],
  Split: [
    bench,
    piece(0, 0.42, 0, 1.7, 0.1, 1.5, true),
    piece(0, 0.42, -1.02, 2.4, 1.7, 0.34),
    piece(0, 1.86, -0.72, 2.4, 0.26, 0.26),
    // three exits
    ...[-0.75, 0, 0.75].map((z) => piece(1.32, 0, z, 0.24, 0.3, 0.42)),
  ],
  Inspection: [
    bench,
    piece(0, 0.42, 0, 1.9, 0.1, 1.3, true),
    piece(0, 0.42, -1, 0.5, 1.7, 0.3),
    piece(0, 0.42, 1, 0.5, 1.7, 0.3),
    piece(0, 2.12, 0, 0.5, 0.3, 2.3),
  ],
  Source: [
    piece(0, 0, 0, 1.9, 0.22, 1.9),
    piece(-0.45, 0.22, 0, 1, 0.18, 1.5, true),
    piece(-0.1, 0.22, -0.85, 0.24, 1.5, 0.24),
    piece(-0.1, 0.22, 0.85, 0.24, 1.5, 0.24),
    piece(-0.1, 1.72, 0, 0.24, 0.24, 1.94),
  ],
  Sink: [piece(0, 0, 0, 2.9, 0.12, 2.6), piece(0, 0.12, 0, 2.7, 0.06, 2.4, true)],
  ShiftCalendar: [piece(0, 0, 0, 1.7, 0.2, 0.7), piece(0, 0.2, 0, 1.6, 1.6, 0.2)],
};

/** The unit of each shape: width, height, depth. Small part, plate, bar, sheet, then what is built, larger each time. */
const SHAPES: readonly (readonly [number, number, number])[] = [
  [0.2, 0.2, 0.2],
  [0.5, 0.1, 0.36],
  [0.78, 0.14, 0.3],
  [0.34, 0.05, 0.44],
  [0.5, 0.3, 0.44],
  [0.66, 0.26, 0.6],
  [0.66, 0.26, 0.6],
];

/** The light of a state: how strong, its colour, its pattern. */
interface Light {
  strength: number;
  colour: Colour;
  kind: number;
  /** How much the edges take the colour on. */
  edge: number;
}

const DARK_INK: Colour = [0.04, 0.04, 0.04];
/** The most units of one material that a tray shows. */
const ON_TRAY = 32;
/** Units on the pile of a Sink: per row, rows per layer, and the most layers drawn. */
const PILE = { across: 6, deep: 5, layers: 14 };
const LAYER = PILE.across * PILE.deep;
/** How high the plate that shows a state is, and where the steps of the cycle are on its edge. */
const PLATE = { height: 0.2, rim: 0.13, lamp: 0.03, low: 0.03, step: 0.14 };
/** Units with a shape are seen as such from this zoom on; below it they are boxes of the same size. */
const NEAR = 7;
/** So many units of one shape are drawn as such, and more as boxes. */
const UNITS = 4000;
/** A motion that is over in less than so many seconds of watching is too fast to follow, and rests. */
const TOO_FAST = 0.1;

/** How units lie on a tray: how many along it and across it, how far apart, how high a layer is, and how many at most. */
interface Stack {
  readonly along: number;
  readonly across: number;
  readonly pitchAlong: number;
  readonly pitchAcross: number;
  readonly layer: number;
  readonly most: number;
}

function stackOf(shape: number, own: UnitShape | null, side: Side): Stack {
  if (own === null) {
    const [width, height] = SHAPES[shape]!;
    const layer = height + 0.03;
    return width < 0.4
      ? { along: 4, across: 2, pitchAlong: 0.38, pitchAcross: 0.34, layer, most: ON_TRAY }
      : { along: 2, across: 2, pitchAlong: 0.8, pitchAcross: 0.38, layer, most: ON_TRAY };
  }
  // The tray is 1.7 long and 0.8 wide, and what lies on it no higher than a person can look over.
  const [length, breadth] = side === 'left' ? [own.depth, own.width] : [own.width, own.depth];
  const fit = (room: number, size: number, most: number): number =>
    Math.max(1, Math.min(most, Math.floor(room / (size + 0.06))));
  const [along, across] = [fit(1.7, length, 4), fit(0.8, breadth, 2)];
  const layer = own.height + 0.03;
  const most = Math.min(ON_TRAY, along * across * Math.max(1, Math.floor(1.3 / layer)));
  return { along, across, pitchAlong: 1.6 / along, pitchAcross: 0.76 / across, layer, most };
}

/** The arrays for a model whose stations and units have these shapes. */
export function batchesFor(model: Model, shapes: Shapes): Batches {
  const stations = model.parts.flatMap((part) => shapes.station(part)?.mesh ?? []);
  const times = new Map<Mesh, number>();
  for (const mesh of stations) times.set(mesh, (times.get(mesh) ?? 0) + 1);
  const units = new Set(model.materials.flatMap((material) => shapes.unit(material)?.mesh ?? []));
  const most = Math.min(UNITS, model.parts.length * 60);
  return makeBatches(model.parts.length, stations.length, [
    ...[...times].map(([mesh, count]) => makeCopies(mesh, count, true)),
    ...[...units].map((mesh) => makeCopies(mesh, most, false)),
  ]);
}

export class SceneBuilder {
  readonly #model: Model;
  readonly #layout: Layout;
  readonly #batches: Batches;
  readonly #share = noTime();
  readonly #position = new Float64Array(3);
  readonly #start = new Float64Array(3);
  readonly #waiting: Float64Array;
  readonly #copies: ReadonlyMap<Mesh, Copies>;
  /** By material: the shape of its units, and how they lie on a tray. */
  readonly #ofUnits: readonly (UnitShape | null)[];
  readonly #stacks: Readonly<Record<Side, readonly Stack[]>>;
  /** How far out each motion of a shape is, and how bright its lit parts are. */
  readonly #outs = new Float64Array(MOTIONS);
  readonly #lights = noLights();
  readonly #glow = new Glow();

  // Set for each picture.
  #frame!: Frame;
  #tracks: Tracks | null = null;
  #middle = [0, 0] as [number, number];
  #half = [0, 0] as [number, number];
  #pulse = 1;
  #glide = 1;
  #plain = 0;
  #dark = 0;
  #ink = 0;
  #outline = 0;
  /** What boxes are put into: other than the units, what stands on the floor may not hide a plate. */
  #to: Batch;

  /** `batches` are those of `batchesFor` with the same shapes, and `layout` was laid out with them. */
  constructor(model: Model, layout: Layout, batches: Batches, shapes: Shapes = NO_SHAPES) {
    this.#model = model;
    this.#layout = layout;
    this.#batches = batches;
    this.#to = batches.boxes;
    this.#waiting = new Float64Array(model.materials.length);
    this.#copies = new Map(batches.copies.map((copies) => [copies.mesh, copies]));
    this.#ofUnits = model.materials.map((material) => shapes.unit(material));
    const stacks = (side: Side): Stack[] => this.#ofUnits.map((own, i) => stackOf(model.shapes[i]!, own, side));
    this.#stacks = { left: stacks('left'), back: stacks('back') };
  }

  /** Fills the batches with the picture at a moment; without tracks, the line as it stands before the run. */
  build(tracks: Tracks | null, frame: Frame): void {
    const { copies, standing, plates, boxes, beams, lamps } = this.#batches;
    standing.count = plates.count = boxes.count = beams.count = lamps.count = 0;
    for (const { batch } of copies) batch.count = 0;
    const { theme, camera, size, now, calm, paused, speed } = frame;
    this.#frame = frame;
    this.#tracks = tracks;
    this.#middle = project(camera.x, camera.z);
    this.#half = [size.width / 2 / camera.zoom, size.height / 2 / camera.zoom];
    this.#pulse = calm || paused ? 1 : 0.72 + 0.28 * Math.sin(now / 170);
    this.#glide = calm ? 1e-6 : glideTime(speed);
    this.#plain = pack(theme.line, 0.95);
    this.#dark = pack(theme.ink, 0);
    this.#ink = pack(theme.ink, 1);
    this.#outline = pack(theme.ground, 0.8);
    for (const path of this.#layout.paths) this.#path(path);
    for (const part of this.#model.parts) {
      const place = this.#layout.places[part.index]!;
      const age = now - frame.born[part.index]!;
      const rise = calm ? 1 : ease(age / 800);
      const reach = Math.max(place.left, place.right, place.back, place.front) + 3.5;
      if (rise <= 0 || !this.#seen(place.x, place.z, reach)) continue;
      const track = tracks?.components[part.index] ?? null;
      this.#to = standing.most > 0 ? standing : boxes;
      if (part.type === 'Line') this.#line(part, place, track, rise);
      else if (isBuffer(part)) this.#buffer(part, place, track, rise);
      else if (part.type === 'ShiftCalendar') this.#calendar(place, track, rise);
      else this.#station(part, place, track, rise, age);
      this.#to = boxes;
      if (track !== null && (calm || age > 900) && part.type !== 'Line' && part.type !== 'ShiftCalendar')
        this.#units(part, place, track);
    }
  }

  #seen(x: number, z: number, reach: number): boolean {
    const [right, up] = project(x, z);
    return (
      Math.abs(right - this.#middle[0]) < this.#half[0] + reach &&
      Math.abs(up - this.#middle[1]) < this.#half[1] + reach + 1.5
    );
  }

  /** The steps of a path light up as a unit passes. */
  #path(path: Path): void {
    const { now, time, speed, born, theme, calm } = this.#frame;
    if (!calm && now - Math.max(born[path.from]!, born[path.to]!) < 500) return;
    const passes = this.#tracks?.passes.get(pathKey(path.from, path.to));
    const last = passes === undefined ? -1 : lastAt(passes, time);
    const fade = Math.max(1.6, speed * 0.16);
    for (const [x, z, share] of path.steps) {
      if (!this.#seen(x, z, 1)) continue;
      let light = 0;
      for (let i = last, looked = 0; i >= 0 && looked < 16; i--, looked++) {
        const ago = time - passes![i]! - share * this.#glide * 0.8;
        if (ago > fade * 4) break;
        if (ago >= 0) light += Math.exp(-ago / fade);
      }
      this.#box(x, 0, z, 0.3, 0.05, 0.3, this.#plain, pack(theme.ink, light), TOP.plain);
    }
  }

  #box(
    x: number,
    y: number,
    z: number,
    w: number,
    h: number,
    d: number,
    edge: number,
    light: number,
    kind: number,
    to: Batch = this.#to,
  ): void {
    addBox(to, x, y, z, w, h, d, edge, light, kind);
  }

  /** How a station is lit: in play at high speed by its shares, otherwise by its state. */
  #light(part: Part, track: ComponentTrack): Light {
    const { theme, time, speed, paused } = this.#frame;
    const station = track.station;
    const light: Light = { strength: 0, colour: theme.ink, kind: TOP.plain, edge: 0 };
    if (station === null) return light;
    const window = Math.max(0.4, speed * 0.09);
    const from = Math.max(this.#tracks!.from, time - (speed >= FAST ? speed * 0.5 : window));
    const share = shares(station, paused ? time : from, time, this.#share);
    let state = station.state[stateIndex(station, time)]!;
    if (speed >= FAST && !paused) {
      if (share.down > 0) state = 'down';
      else for (const name in share) if (share[name as StationState] > share[state]) state = name as StationState;
    }
    switch (state) {
      case 'busy':
      case 'idle':
      case 'starved':
        light.strength = share.busy * 0.95;
        light.edge = light.strength;
        break;
      case 'waiting':
        light.strength = part.type === 'Source' ? 0.35 : 0;
        light.edge = light.strength;
        break;
      case 'down':
        light.strength = this.#pulse;
        light.colour = theme.signal;
        light.kind = TOP.crossed;
        light.edge = 0.55 + 0.45 * this.#pulse;
        break;
      case 'blocked':
        if (part.type !== 'Source') this.#halfLit(light, TOP.hatched);
        break;
      case 'held':
        this.#halfLit(light, TOP.plain);
        break;
      case 'setup':
        this.#halfLit(light, TOP.dotted);
        break;
      case 'stopped':
        light.strength = 0.22;
        light.colour = theme.muted;
        light.kind = TOP.dotted;
        break;
      case 'off':
        break;
    }
    return light;
  }

  #halfLit(light: Light, kind: number): void {
    light.strength = 0.55;
    light.colour = this.#frame.theme.muted;
    light.kind = kind;
    light.edge = 1;
  }

  #station(part: Part, place: Place, track: ComponentTrack | null, rise: number, age: number): void {
    const { theme, time, now, calm, paused, speed, camera } = this.#frame;
    const dark = theme.name === 'dark';
    const { x, z } = place;
    const light =
      track === null ? { strength: 0, colour: theme.ink, kind: TOP.plain, edge: 0 } : this.#light(part, track);
    const station = track?.station ?? null;
    const down = station !== null && station.state[stateIndex(station, time)] === 'down';
    if (station !== null && !this.#tooFar()) {
      // Light spills on the floor from what works or has failed, and from nothing else.
      const grown = calm ? 1 : ease((age - 300) / 900);
      if (down) {
        const since = (time - station.since[stateIndex(station, time)]!) / Math.max(speed, 1);
        const ring = since < 1.7 && !calm && !paused ? 0.8 + since * 9 : 0;
        const strength = calm || paused ? 0.6 : 0.55 + 0.15 * Math.sin(now / 170);
        addLamp(this.#batches.lamps, x, z, 9, ring, pack(theme.signal, strength * grown));
      } else if (this.#share.busy > 0.01) {
        addLamp(this.#batches.lamps, x, z, 7, 0, pack(theme.ink, this.#share.busy * 0.42 * grown));
      }
    }
    const edge = packMixed(theme.line, light.colour, light.edge, 0.9);
    const lamp = pack(light.colour, light.strength);
    const progress = track === null ? -1 : this.#howFar(place, track);
    if (place.shape !== null) {
      this.#shine(part, place.shape, track);
      this.#move(place.shape, track, progress);
      const copies = this.#copies.get(place.shape.mesh)!;
      if (addCopy(copies, x, 0, z, rise, edge, pack(theme.ink, this.#lights[WORK]!)))
        setMoment(copies, this.#outs, this.#lights, lamp);
      const { dx, dz, width, depth } = place.plate!;
      const { plates } = this.#batches;
      const [top, rim] = [PLATE.height * rise, 2 * PLATE.rim];
      this.#box(x + dx, 0, z + dz, width, top, depth, edge, this.#dark, TOP.plain, plates);
      this.#box(x + dx, top, z + dz, width - rim, PLATE.lamp * rise, depth - rim, edge, lamp, light.kind, plates);
    } else
      for (const p of SYMBOLS[part.type as keyof typeof SYMBOLS]) {
        const [dx, dz, w, d] = place.turned ? [p.z, p.x, p.depth, p.width] : [p.x, p.z, p.width, p.depth];
        this.#box(x + dx, p.y * rise, z + dz, w, p.height * rise, d, edge, p.lamp ? lamp : this.#dark, light.kind);
      }
    for (const tray of place.trays) {
      const [w, d] = tray.side === 'left' ? [0.8, 1.7] : [1.7, 0.8];
      this.#box(x + tray.dx, 0, z + tray.dz, w, 0.5 * rise, d, this.#plain, this.#dark, TOP.plain);
    }
    if (rise < 1) return;
    const working = station !== null && this.#share.busy > 0.3;
    const tool = pack(theme.ink, working ? 0.9 : 0);
    if (place.shape !== null) {
      // What moves there is in its shape.
    } else if (part.type === 'Machine' || part.type === 'Split') {
      const head = progress < 0 ? -0.8 : -0.8 + 1.6 * progress;
      this.#box(x + head, 1.35, z - 0.35, 0.46, 0.5, 0.9, edge, tool, ALL.plain);
      if (working && dark)
        this.#box(x + head, 0.55, z, 0.07, 0.85, 0.5, 0, pack(theme.ink, 0.75), ALL.plain, this.#batches.beams);
    } else if (part.type === 'Assembly') {
      const y = progress < 0 ? 1.5 : 1.5 - 0.62 * Math.abs(Math.sin(progress * Math.PI * 4));
      this.#box(x, y, z, 0.8, 0.3, 0.8, edge, tool, ALL.plain);
      this.#box(x, y + 0.3, z, 0.12, 1.87 - y, 0.12, edge, this.#dark, TOP.plain);
    } else if (part.type === 'Inspection') {
      if (working && progress >= 0 && dark)
        this.#box(
          x - 0.75 + 1.5 * progress,
          0.5,
          z,
          0.05,
          1.6,
          1.7,
          0,
          pack(theme.ink, 0.34),
          ALL.plain,
          this.#batches.beams,
        );
    }
    if (part.type === 'Sink') this.#pile(place, track);
    else if (part.type !== 'Source' && camera.zoom > 8) this.#progress(part, place, track, progress);
    if (part.document.type === 'Inspection' && part.document.scrap_rate !== undefined) this.#scrap(place, track);
  }

  /** How far the cycle is, or, for the parts of a shape, the way from one unit that is ready to the next; below 0 none. */
  #howFar({ shape }: Place, track: ComponentTrack): number {
    const { time } = this.#frame;
    const { beats } = track;
    if (shape !== null && beats !== null) {
      const i = Math.max(0, lastAt(beats.at, time));
      return Math.min(1, beats.far[i]! + beats.rate[i]! * (time - beats.at[i]!));
    }
    const cycle = openCycle(track, time);
    return cycle < 0 ? -1 : cycleProgress(this.#tracks!, track, cycle, time);
  }

  /**
   * Sets how far out each motion of a shape is. Without a unit in work each is where a cycle begins; and how large a lit
   * part is, is part of its light.
   */
  #move({ motions }: StationShape, track: ComponentTrack | null, progress: number): void {
    const { calm, paused, speed, time } = this.#frame;
    const beats = track?.beats ?? null;
    const lasts = beats === null ? 0 : beats.lasts[Math.max(0, lastAt(beats.at, time))]!;
    const rests = progress < 0 || calm || (!paused && lasts < TOO_FAST * speed);
    motions.forEach(({ motion, shines }, i) => {
      this.#outs[i] = shines ? this.#lights[GROWN + i]! : outAt(motion, rests ? 0 : progress);
    });
  }

  /** Sets how bright its lit parts are: exactly in a paused view, and in play so that none flashes too often. */
  #shine(part: Part, shape: StationShape, track: ComponentTrack | null): void {
    const { calm, paused, time } = this.#frame;
    if (track === null) dark(shape, this.#lights);
    else if (paused) lightsAt(track, shape, time, calm, this.#lights);
    else this.#glow.at(part.index, track, shape, this.#frame, this.#tracks!.from, this.#lights);
  }

  #tooFar(): boolean {
    return this.#frame.camera.zoom < 2;
  }

  /** Eight steps on the front show how far the cycle is, or, with room for several units, how many are in work. */
  #progress(part: Part, place: Place, track: ComponentTrack | null, progress: number): void {
    let steps = 8;
    let lit = Math.max(0, progress) * 8;
    if (part.capacity > 1) {
      let inWork = 0;
      if (track !== null) {
        const { start, end } = track.cycles;
        for (let i = lastAt(start, this.#frame.time), looked = 0; i >= 0 && looked < part.capacity * 2; i--, looked++)
          if (end[i]! > this.#frame.time) inWork++;
      }
      steps = Math.min(8, part.capacity);
      lit = (inWork / part.capacity) * steps;
    }
    const pitch = 2 / (steps > 1 ? steps - 1 : 1);
    const long = Math.min(0.5, pitch * 0.7);
    const { plate } = place;
    for (let i = 0; i < steps; i++) {
      const way = steps > 1 ? i * pitch - 1 : 0;
      if (plate !== null) {
        // On the edge that everybody sees, from left to right.
        const [dx, dz, w, d] = place.turned
          ? [plate.dx + plate.width / 2, plate.dz - way, 0.05, long]
          : [plate.dx + way, plate.dz + plate.depth / 2, long, 0.05];
        const light = i < lit ? this.#ink : this.#dark;
        const { plates } = this.#batches;
        this.#box(place.x + dx, PLATE.low, place.z + dz, w, PLATE.step, d, this.#plain, light, ALL.plain, plates);
        continue;
      }
      this.#box(
        place.x + way,
        0.13,
        place.z + 1.2,
        long,
        0.2,
        0.05,
        this.#plain,
        i < lit ? this.#ink : this.#dark,
        ALL.plain,
      );
    }
  }

  #pile(place: Place, track: ComponentTrack | null): void {
    if (track === null) return;
    const { theme, time } = this.#frame;
    const count = Math.min(delivered(track, time - this.#glide), LAYER * PILE.layers);
    // Whole layers are one box each: a day's work must not cost a box per unit.
    const layers = Math.max(0, Math.floor(count / LAYER) - 1);
    for (let i = 0; i < layers; i++)
      this.#box(place.x, 0.18 + i * 0.2, place.z, 2.46, 0.18, 2.04, this.#outline, pack(theme.ink, 0.8), ALL.plain);
    for (let i = layers * LAYER; i < count; i++) {
      const row = i % LAYER;
      const y = 0.18 + Math.floor(i / LAYER) * 0.2;
      const x = place.x - 1.05 + (row % PILE.across) * 0.42;
      const z = place.z - 0.84 + Math.floor(row / PILE.across) * 0.42;
      this.#box(x, y, z, 0.36, 0.18, 0.36, this.#outline, pack(theme.ink, 0.95 - 0.0625 * ((i * 7) % 5)), ALL.plain);
    }
  }

  /** Where scrap collects: behind the station; behind a shape at its right, where it hides least. */
  #scrapAt({ x, z, shape }: Place): readonly [x: number, z: number] {
    return shape === null ? [x, z - 3.1] : [x + shape.width / 2 - 0.65, z - shape.depth / 2 - 1.85];
  }

  #scrap(place: Place, track: ComponentTrack | null): void {
    const { theme, time } = this.#frame;
    const [middleX, middleZ] = this.#scrapAt(place);
    this.#box(middleX, 0, middleZ, 1.3, 0.1, 1.3, this.#plain, this.#dark, TOP.plain);
    if (track === null) return;
    const count = Math.min(54, scrapped(track, time - this.#glide));
    for (let i = 0; i < count; i++) {
      const x = middleX - 0.4 + (i % 3) * 0.4;
      const z = middleZ - 0.4 + (Math.floor(i / 3) % 3) * 0.4;
      this.#box(
        x,
        0.1 + Math.floor(i / 9) * 0.24,
        z,
        0.3,
        0.22,
        0.3,
        pack(theme.muted, 1),
        pack(theme.muted, 0.5),
        TOP.hatched,
      );
    }
  }

  #buffer(part: Part, place: Place, track: ComponentTrack | null, rise: number): void {
    const places = drawnPlaces(part);
    const along = place.turned ? place.front : place.right;
    if (part.capacity <= PLACES) {
      for (let i = 0; i < places; i++) {
        const s = (i - (places - 1) / 2) * PITCH;
        const [dx, dz] = place.turned ? [0, s] : [s, 0];
        this.#box(place.x + dx, 0, place.z + dz, 0.66, 0.08 * rise, 0.66, this.#plain, this.#dark, TOP.plain);
      }
      return;
    }
    const [w, d] = place.turned ? [0.66, along * 2] : [along * 2, 0.66];
    this.#box(place.x, 0, place.z, w, 0.08 * rise, d, this.#plain, this.#dark, TOP.plain);
    if (track === null || rise < 1) return;
    const length = along * 2 * Math.min(1, countInside(track, this.#frame.time) / part.capacity);
    const from = along - length / 2;
    const [dx, dz, fw, fd] = place.turned ? [0, from, 0.5, length] : [from, 0, length, 0.5];
    if (length > 0) this.#box(place.x + dx, 0.08, place.z + dz, fw, 0.24, fd, this.#outline, this.#ink, ALL.plain);
  }

  /** Lit while the line runs; its front edge counts the takt. */
  #line(part: Part, place: Place, track: ComponentTrack | null, rise: number): void {
    const { theme, time } = this.#frame;
    const line = track?.line ?? null;
    const state: LineState = line === null ? 'empty' : line.state[stateIndex(line, time)]!;
    const look = LINE_LOOK[state];
    const colour = state === 'down' ? theme.signal : state === 'running' ? theme.ink : theme.muted;
    const strength = look.strength * (state === 'down' ? this.#pulse : 1);
    const light = pack(colour, strength * rise);
    const edge = packMixed(theme.line, colour, strength, 0.95);
    const h = 0.14 * rise;
    const width = place.left + place.right;
    const depth = place.back + place.front;
    this.#box(place.x, 0, place.z - place.back, width, h, 0.16, edge, light, look.kind);
    this.#box(place.x - place.left, 0, place.z, 0.16, h, depth - 0.16, edge, light, look.kind);
    this.#box(place.x + place.right, 0, place.z, 0.16, h, depth - 0.16, edge, light, look.kind);
    const advance = track === null ? -1 : lastAt(track.advances, time);
    const takt = advance < 0 || part.takt === 0 ? 0 : Math.min(1, (time - track!.advances[advance]!) / part.takt);
    const steps = Math.max(1, Math.round(width / STEP));
    const pitch = width / steps;
    const step = state === 'down' ? pack(theme.signal, this.#pulse) : pack(theme.ink, 0.92);
    for (let i = 0; i < steps; i++) {
      const on = part.takt > 0 ? (i + 0.5) / steps <= takt && state !== 'empty' : false;
      const x = place.x - place.left + (i + 0.5) * pitch;
      this.#box(
        x,
        0,
        place.z + place.front,
        pitch * 0.78,
        h * 1.3,
        0.4,
        this.#plain,
        on ? step : this.#dark,
        ALL.plain,
      );
    }
  }

  /** A clock whose face is lit in working time; twelve steps around it, and a hand for the hour of the run. */
  #calendar(place: Place, track: ComponentTrack | null, rise: number): void {
    const { theme, time } = this.#frame;
    const calendar = track?.calendar ?? null;
    const state: CalendarState = calendar === null ? 'off' : calendar.state[stateIndex(calendar, time)]!;
    const look = CALENDAR_LOOK[state];
    const light = pack(state === 'working' ? theme.ink : theme.muted, look.strength);
    const edge = packMixed(theme.line, theme.ink, look.strength, 0.9);
    for (const p of SYMBOLS.ShiftCalendar)
      this.#box(
        place.x + p.x,
        p.y * rise,
        place.z + p.z,
        p.width,
        p.height * rise,
        p.depth,
        edge,
        this.#dark,
        TOP.plain,
      );
    if (rise < 1) return;
    const front = place.z + 0.14;
    for (let i = 0; i < 12; i++) {
      const angle = (i / 12) * Math.PI * 2;
      const [x, y] = [Math.sin(angle) * 0.6, Math.cos(angle) * 0.6];
      this.#box(place.x + x, 0.95 + y, front, 0.12, 0.12, 0.06, this.#dark, light, look.kind);
    }
    const hour = ((time / 3600) % 12) / 12;
    for (let i = 0; i < 4; i++) {
      const way = i * 0.11;
      const [x, y] = [Math.sin(hour * Math.PI * 2) * way, Math.cos(hour * Math.PI * 2) * way];
      this.#box(place.x + x, 0.95 + y, front, 0.1, 0.1, 0.08, this.#dark, light, look.kind);
    }
  }

  // ---------- units ----------

  #units(part: Part, place: Place, track: ComponentTrack): void {
    const { time, calm } = this.#frame;
    const { visits } = track;
    const glide = this.#glide;
    const waiting = this.#waiting.fill(0);
    const buffer = isBuffer(part);
    // The bar of a large Buffer shows its fill; only what arrives is drawn as units.
    const bar = buffer && part.capacity > PLACES;
    const p = this.#position;
    let before = 0;
    const last = lastAt(visits.arrived, time);
    const first = lastAt(visits.leftMax, time - glide) + 1;
    // Units stand in the order in which they leave, the next one at the exit.
    const back = part.leaves === 'last';
    for (let n = first; n <= last; n++) {
      const i = back ? first + last - n : n;
      const unit = visits.unit[i]!;
      const material = Math.max(0, this.#tracks!.units.material[unit]! - 1);
      const left = visits.left[i]!;
      const gone = left <= time;
      const age = time - visits.arrived[i]!;
      const leaving = gone ? ease((time - left) / glide) : 0;
      if (buffer) {
        // The others move up while one leaves.
        if (gone) {
          before += 1 - leaving;
          continue;
        }
        if (bar && age >= glide) continue;
        this.#placeInBuffer(part, place, bar ? 0 : before, p);
        // In front of the others comes in what leaves first: they move back meanwhile.
        before += back && age < glide && !calm ? ease(age / glide) : 1;
      } else if (place.trayOf.has(material) && material !== part.makes) {
        const nth = waiting[material]!;
        waiting[material] = nth + 1 - leaving;
        // Of a load of hundreds only so many are drawn that the tray is as full as the load is complete.
        const every = Math.max(
          1,
          this.#model.needs[part.makes]!.find((need) => need.material === material)!.quantity /
            this.#stacks[place.trayOf.get(material)!.side][material]!.most,
        );
        const spot = Math.floor(nth / every);
        if (nth > 0 && Math.floor((nth - 1) / every) === spot) continue;
        this.#placeOnTray(place, material, spot, p);
        if (gone) {
          // From the tray to the bench, in a small arc.
          const way = ease((time - left) / (glide * 0.85));
          if (way >= 1) continue;
          const [right, front, up] = place.shape?.work ?? [0, 0, 0.55];
          p[0]! += (place.x + right - p[0]!) * way;
          p[1]! += (place.z + front - p[1]!) * way;
          p[2]! += (up - p[2]!) * way + Math.sin(way * Math.PI) * 0.4;
          this.#unit(unit, material, p);
          continue;
        }
      } else if (gone) {
        // What rushes through in one instant must not take the room of the line itself. What is still here stays.
        if (n < last - MOST_GLIDING) continue;
        if (visits.end[i] === 'scrapped' && leaving < 1) {
          const [x, z] = this.#scrapAt(place);
          this.#atWork(place, p);
          p[0]! += (x - p[0]!) * leaving;
          p[1]! += (z - p[1]!) * leaving;
          this.#unit(unit, material, p);
        }
        // What a Sink took in glides to the pile; there the pile shows it.
        if (part.type !== 'Sink' || age >= glide) continue;
        this.#placeOnBench(part, place, track, p);
      } else this.#placeOnBench(part, place, track, p);

      const from = visits.from[i]!;
      if (from < 0) {
        // Made here: it is there once its parts have arrived.
        if (part.type === 'Assembly' && age < glide * 0.7) continue;
      } else if (age < glide && !calm) {
        const path = this.#layout.pathOf.get(from * this.#model.parts.length + part.index);
        if (path !== undefined) {
          this.#leave(from);
          along(path, this.#start, p, ease(age / glide));
        }
      }
      this.#unit(unit, material, p);
    }
  }

  #placeInBuffer(part: Part, place: Place, before: number, out: Float64Array): void {
    const s = ((drawnPlaces(part) - 1) / 2 - Math.min(before, drawnPlaces(part) - 1)) * PITCH;
    out[0] = place.x + (place.turned ? 0 : s);
    out[1] = place.z + (place.turned ? s : 0);
    out[2] = 0.1;
  }

  #placeOnTray(place: Place, material: number, nth: number, out: Float64Array): void {
    const tray = place.trayOf.get(material)!;
    const { along, across, pitchAlong, pitchAcross, layer } = this.#stacks[tray.side][material]!;
    const u = ((nth % along) - (along - 1) / 2) * pitchAlong;
    const v = ((Math.floor(nth / along) % across) - (across - 1) / 2) * pitchAcross;
    const [dx, dz] = tray.side === 'left' ? [v, u] : [u, v];
    out[0] = place.x + tray.dx + dx;
    out[1] = place.z + tray.dz + dz;
    out[2] = 0.5 + Math.floor(nth / (along * across)) * layer;
  }

  /** Where a unit lies that a station works on. */
  #atWork(place: Place, out: Float64Array): void {
    const [right, front, up] = place.shape?.work ?? [0, 0, 0.53];
    out[0] = place.x + right;
    out[1] = place.z + front;
    out[2] = up;
  }

  #placeOnBench(part: Part, place: Place, track: ComponentTrack, out: Float64Array): void {
    this.#atWork(place, out);
    if (part.type !== 'Source' && part.type !== 'Sink') return;
    const source = part.type === 'Source' ? 0.2 : 0;
    out[0] = place.x + (place.turned ? 0 : source);
    out[1] = place.z + (place.turned ? source : 0);
    if (part.type === 'Sink') {
      const layers = Math.floor(delivered(track, this.#frame.time - this.#glide) / LAYER);
      out[2] = 0.3 + Math.min(PILE.layers, layers) * 0.2;
    } else out[2] = 0.4;
  }

  /** Where a unit starts when it leaves a component. */
  #leave(component: number): void {
    const part = this.#model.parts[component]!;
    const place = this.#layout.places[component]!;
    if (isBuffer(part)) this.#placeInBuffer(part, place, 0, this.#start);
    else this.#atWork(place, this.#start);
  }

  #unit(unit: number, material: number, at: Float64Array): void {
    const x = at[0]!;
    const z = at[1]!;
    if (!this.#seen(x, z, 1)) return;
    const shape = this.#model.shapes[material]!;
    const own = this.#ofUnits[material] ?? null;
    const [w, h, d] = own === null ? SHAPES[shape]! : [own.width, own.height, own.depth];
    const near = this.#frame.camera.zoom >= NEAR;
    if (own === null || !near || !addCopy(this.#copies.get(own.mesh)!, x, at[2]!, z, 1, this.#outline, this.#ink))
      this.#box(x, at[2]!, z, w, h, d, this.#outline, this.#ink, ALL.plain);
    if (!near) return;
    const top = at[2]! + h;
    const built = this.#model.needs[material]!.length > 0;
    if (own === null && shape >= 5 && built) {
      this.#box(x - 0.08, top, z, 0.34, 0.2, 0.44, this.#outline, this.#ink, ALL.plain);
      if (shape === 6) this.#box(x - 0.08, top + 0.2, z, 0.24, 0.05, 0.3, this.#outline, this.#ink, ALL.plain);
    }
    // One mark for the first variant, two for the second, up to three.
    const variant = this.#tracks!.units.variant[unit]!;
    if (!this.#model.variants || variant === 0 || !(shape === 2 || shape >= 5)) return;
    const mark = pack(this.#frame.theme.name === 'dark' ? DARK_INK : this.#frame.theme.ground, 1);
    const [right, front, up] = own?.mark ?? [w / 2 - 0.12, -0.02, h];
    for (let i = 0; i < Math.min(3, variant); i++)
      this.#box(x + right, at[2]! + up, z + front - 0.18 + i * 0.18, 0.1, 0.02, 0.1, this.#outline, mark, TOP.plain);
  }
}

const LINE_LOOK: Readonly<Record<LineState, { strength: number; kind: number }>> = {
  empty: { strength: 0, kind: ALL.plain },
  running: { strength: 0.8, kind: ALL.plain },
  overrun: { strength: 0.45, kind: ALL.plain },
  blocked: { strength: 0.45, kind: ALL.hatched },
  down: { strength: 1, kind: ALL.plain },
  setup: { strength: 0.45, kind: ALL.dotted },
  stopped: { strength: 0.22, kind: ALL.dotted },
  off: { strength: 0, kind: ALL.plain },
};

const CALENDAR_LOOK: Readonly<Record<CalendarState, { strength: number; kind: number }>> = {
  working: { strength: 0.9, kind: ALL.plain },
  break: { strength: 0.45, kind: ALL.hatched },
  planned_stop: { strength: 0.35, kind: ALL.dotted },
  off: { strength: 0.18, kind: ALL.plain },
};

/** Moves `to` back to where a unit is on its way: from `start`, along the path, to `to`. */
function along(path: Path, start: Float64Array, to: Float64Array, way: number): void {
  const { points, distance, length } = path;
  const first = points[0]!;
  const last = points[points.length - 1]!;
  const before = Math.hypot(first[0] - start[0]!, first[1] - start[1]!);
  const after = Math.hypot(to[0]! - last[0], to[1]! - last[1]);
  let s = way * (before + length + after);
  const low = 0.3;
  if (s < before) {
    const k = s / before;
    to[0] = start[0]! + (first[0] - start[0]!) * k;
    to[1] = start[1]! + (first[1] - start[1]!) * k;
    to[2] = start[2]! + (low - start[2]!) * k;
    return;
  }
  s -= before;
  if (s <= length) {
    let i = 1;
    while (i < points.length - 1 && s > distance[i]!) i++;
    const a = points[i - 1]!;
    const b = points[i]!;
    const k = (s - distance[i - 1]!) / (distance[i]! - distance[i - 1]! || 1);
    to[0] = a[0] + (b[0] - a[0]) * k;
    to[1] = a[1] + (b[1] - a[1]) * k;
    to[2] = low;
    return;
  }
  const k = after > 0 ? (s - length) / after : 1;
  to[0] = last[0] + (to[0]! - last[0]) * k;
  to[1] = last[1] + (to[1]! - last[1]) * k;
  to[2] = low + (to[2]! - low) * k;
}

/** The picture of the light on the floor: a step for each pixel, and some floor around the line. */
export function lightMap(layout: Layout): LightMap {
  const around = 10;
  const { left, right, back, front } = layout.bounds;
  const x = Math.floor((left - around) / STEP) * STEP;
  const z = Math.floor((back - around) / STEP) * STEP;
  const columns = Math.min(4096, Math.ceil((right + around - x) / STEP));
  const rows = Math.min(4096, Math.ceil((front + around - z) / STEP));
  return { x, z, width: columns * STEP, depth: rows * STEP, columns, rows };
}
