// One run that arrives in blocks, and the tracks around the moment shown.
import { movesWithLine, readModel } from '../model.ts';
import type { Model } from '../model.ts';
import type { ModelDocument } from '../generated/model.ts';
import { isMissed, pathKey, WAIT_REASONS } from '../run.ts';
import type {
  ComponentTrack,
  Crew,
  Gear,
  PersonState,
  PersonTrack,
  PieceState,
  PieceTrack,
  Recording,
  StateTrack,
  StationState,
  Tracks,
  VisitEnd,
  Wait,
} from '../run.ts';
import {
  delivered,
  lastAt,
  noPeople,
  noPieces,
  noTime,
  peopleSoFar,
  piecesSoFar,
  scrapped,
  sharesSoFar,
} from '../tracks.ts';
import { BeatKeeper } from './beats.ts';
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

/** How far back the tracks reach at least, in seconds of the run: a unit glides for up to 13. */
export const LOOK_BACK = 13;
/** What shines looks back a second and a half of watching (`glow.ts`), at 60 times the speed. */
const SHINES_BACK = 90;
/** Blocks that stay unpacked while the run plays on. */
const MOST_BLOCKS = 9;
/** Blocks a jump unpacks before the one it lands in. A run that does very much in few seconds shows a shorter trail. */
const BLOCKS_BACK = 5;
/** How long one picture may read, in milliseconds: for a moment that somebody waits for, and ahead of time. */
const JUMP = 30;
const AHEAD = 4;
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
  /** Per component what keeps its beats. */
  keepers: (BeatKeeper | null)[];
  /** The next block, half read. */
  more: Generator<undefined, void> | null;
}

/** Tracks around a moment, and new ones on their way that are to take their place. */
interface Window {
  tracks: Building | null;
  fresh: {
    readonly steps: Generator<undefined, Building>;
    readonly first: number;
    readonly last: number;
    /** The moment they were begun for. */
    readonly time: number;
  } | null;
}

/** What had happened at a component by a moment. */
interface Before {
  readonly delivered: number;
  readonly scrapped: number;
  /** Seconds in each state, of a group or a pool those of all its members together. */
  readonly seconds: Readonly<Record<string, number>>;
}

function beforeOf(tracks: Tracks, track: ComponentTrack, time: number): Before {
  const { crew, gear } = track;
  const so: Record<string, number> = {
    ...(crew !== null
      ? peopleSoFar(tracks, crew, time)
      : gear !== null
        ? piecesSoFar(tracks, gear, time)
        : sharesSoFar(tracks, track, time)),
  };
  const many = crew?.people.length ?? gear?.pieces.length ?? 1;
  for (const state of Object.keys(so)) so[state]! *= time * many;
  return { delivered: delivered(track, time), scrapped: scrapped(track, time), seconds: so };
}

export class BlockRecording implements Recording {
  readonly run: number;
  readonly seed: number | null;
  readonly horizon: number;
  readonly file: string | null;
  readonly model: Model;
  /** The model as the program wrote it. */
  readonly document: ModelDocument;
  readonly names: Recording['names'];
  overview: Overview;
  from = 0;
  /** What had happened at each component by `from`, once that has arrived: counts and shares leave it out. */
  #before: readonly Before[] | null = null;
  end = 0;
  complete = false;
  #packed: Uint8Array[] = [];
  #starts: number[] = [];
  #surveyed = 0;
  /** How many blocks have come since the header came last. */
  #came = 0;
  /** What is drawn. */
  #window: Window = { tracks: null, fresh: null };
  /** What a search looks through, so that the drawing keeps its own meanwhile. */
  #aside: Window = { tracks: null, fresh: null };
  /** The last moment that was ready. The tracks that are drawn hold it. */
  #ready = 0;
  /** Per component whether it moves with its Line. */
  readonly #moves: readonly boolean[];
  readonly #states: readonly (readonly string[])[];
  /** Whose beats the tracks hold. */
  #beatsOf: ReadonlySet<number>;

  constructor(header: Header) {
    this.run = header.run;
    this.seed = header.seed;
    this.horizon = header.horizon;
    this.file = header.file;
    this.document = header.doc;
    this.model = readModel(header.doc, header.materials);
    this.names = { material: header.materials, variant: header.variants, order: header.orders };
    this.#states = header.states;
    this.#moves = this.model.parts.map((part) => movesWithLine(this.model, part));
    this.overview = new Overview(this.model, header.states, header.horizon);
    this.#beatsOf = new Set(this.model.parts.keys());
  }

  /** Shows the run only from this moment on, such as the last of its days. It is said before the first block. */
  showFrom(time: number): void {
    if (time === this.from) return;
    this.from = time;
    this.overview = new Overview(this.model, this.#states, this.horizon, time);
    this.#surveyed = 0;
  }

  /** Learns what happened before the part that is shown. */
  #leaveOut(): void {
    if (this.from === 0 || this.#before !== null || this.end < this.from) return;
    this.#read(this.#aside, this.from);
    const { from } = this;
    const tracks = this.#aside.tracks!;
    tracks.begins = 0;
    this.#before = tracks.components.map((track) => beforeOf(tracks, track, from));
    this.#window = { tracks: null, fresh: null };
    this.#aside = { tracks: null, fresh: null };
  }

  /** From now on the tracks hold the beats of these components only, which makes a jump on a large line quicker. */
  beatsOf(components: ReadonlySet<number>): void {
    const more = [...components].some((component) => !this.#beatsOf.has(component));
    this.#beatsOf = components;
    if (!more) return;
    this.#window = { tracks: null, fresh: null };
    this.#aside = { tracks: null, fresh: null };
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
    if (this.#packed.length === 0 || time > this.end || isMissed(this)) return null;
    this.#leaveOut();
    this.#adopt(time);
    this.#read(this.#window, time);
    this.#ready = time;
    return this.#window.tracks;
  }

  /** The tracks around a moment for somebody who only looks for something: what `moment` tells stays as it was. */
  peek(time: number): Tracks | null {
    if (this.#packed.length === 0 || time > this.end || isMissed(this)) return null;
    this.#leaveOut();
    if (this.#holds(this.#window, time)) return this.#window.tracks;
    this.#read(this.#aside, time);
    return this.#aside.tracks;
  }

  /**
   * Works toward `time` for a few milliseconds, and tells the moment that `at` can show without a pause: `time`, or the
   * last one that was ready. When `time` is, it reads the block after it, so that playing on needs no pause either.
   */
  moment(time: number): number {
    const window = this.#window;
    if (window.tracks === null || time > this.end) return time;
    this.#adopt(time);
    const from = performance.now();
    for (;;) {
      const there = this.#holds(window, time);
      if (there) {
        this.#ready = time;
        this.#only(window, time);
        const ahead = this.#starts[window.tracks.last + 1];
        if (ahead === undefined || lastAt(this.#starts, time) < window.tracks.last) break;
        this.#toward(window, ahead, time);
      } else this.#toward(window, time);
      if (performance.now() - from >= (there ? AHEAD : JUMP)) break;
    }
    if (this.#holds(window, time)) this.#ready = time;
    return this.#ready;
  }

  /** What a search has found is often where the clock goes next. */
  #adopt(time: number): void {
    if (this.#holds(this.#window, time) || !this.#holds(this.#aside, time)) return;
    this.#window.tracks = this.#aside.tracks;
    this.#window.fresh = null;
    this.#aside.tracks = null;
  }

  /** All at once, until the window holds the moment. */
  #read(window: Window, time: number): void {
    if (this.#holds(window, time)) return;
    this.#only(window, time);
    while (!this.#holds(window, time)) this.#toward(window, time);
  }

  /** The blocks for a moment: the one it lies in, and how far back the tracks must reach. */
  #blocksFor(time: number): { last: number; back: number } {
    const last = Math.max(0, lastAt(this.#starts, time));
    const reach = this.#beatsOf.size > 0 ? SHINES_BACK : LOOK_BACK;
    return { last, back: Math.max(0, last - BLOCKS_BACK, lastAt(this.#starts, time - reach)) };
  }

  /** Gives up new tracks on their way that would not hold this moment. */
  #only(window: Window, time: number): void {
    const { last, back } = this.#blocksFor(time);
    if (window.fresh !== null && (window.fresh.first > back || window.fresh.last < last)) window.fresh = null;
  }

  #holds({ tracks }: Window, time: number): boolean {
    const { last, back } = this.#blocksFor(time);
    return tracks !== null && tracks.first <= back && last <= tracks.last;
  }

  /** One piece of work so that the tracks come to hold a moment, and with `also` still hold another. */
  #toward(window: Window, time: number, also = time): void {
    const { last } = this.#blocksFor(time);
    const { back } = this.#blocksFor(also);
    const { tracks } = window;
    // Playing on adds a block; a jump, or too many blocks, start again.
    if (tracks !== null && tracks.first <= back && last === tracks.last + 1 && last - tracks.first < MOST_BLOCKS) {
      tracks.more ??= this.#append(tracks);
      if (tracks.more.next().done === true) tracks.more = null;
      return;
    }
    // One that has begun is finished also when the clock has moved on: a hand on the time bar would never see any.
    window.fresh ??= { steps: this.#begin(back, last), first: back, last, time: also };
    const { done, value } = window.fresh.steps.next();
    if (done !== true) return;
    // A hand that has moved on sees the moment for which it was begun; but a clock that has played on does not go back.
    const { time: begun } = window.fresh;
    window.tracks = value;
    if (window === this.#window && !this.#holds(window, this.#ready)) this.#ready = begun;
    window.fresh = null;
  }

  /** New tracks from one block to another. */
  *#begin(first: number, last: number): Generator<undefined, Building> {
    const tracks = yield* this.#open(first);
    while (tracks.last < last) yield* this.#append(tracks);
    return tracks;
  }

  /** What the full state of a block says, and its changes. */
  *#open(index: number): Generator<undefined, Building> {
    const block = blocks.decode(this.#packed[index]!);
    const { full } = block;
    const moment = blocks.moments(block.origin);
    // Read by name once: there are thousands of units.
    const {
      about,
      advance: advanceOf,
      arrived,
      cycle: cycles,
      delivered,
      far,
      from: fromOf,
      hasCycle,
      lasts,
      material,
      order: orderOf,
      scrapped,
      since: sinces,
      state: stateOf,
      times,
      unit: unitOf,
      units,
      variant,
      working: works,
    } = columnsOf(full);
    const tracks: Building = {
      from: block.start,
      till: block.end,
      begins: this.from,
      first: index,
      last: index,
      components: [],
      units: { material: [], variant: [], orders: [] },
      passes: new Map(this.model.flows.map((flow) => [pathKey(flow.from, flow.to), []])),
      living: new Map(),
      keepers: [],
      more: null,
    };
    yield;
    let time = 0;
    let row = 0;
    let cycle = 0;
    let wait = 0;
    let person = 0;
    // Who has a piece can be at a component that comes later in the model.
    const held: [track: PieceTrack, since: number, state: string, unit: number][] = [];
    for (const [i, part] of this.model.parts.entries()) {
      if (i % 32 === 31) yield;
      const states = this.#states[i]!;
      const since = moment(-sinces[i]!);
      const working = works[i]! > 0;
      const state = states[stateOf[i]!];
      const stop = blocks.ownStop(state, about[i]!);
      const begin = <S extends string>(): StateTrack<S> => ({
        at: [since],
        state: [state as S],
        since: [since],
        stop: [stop],
        working: [working],
      });
      const before = noTime();
      const crew: Crew | null = part.type === 'Operator' ? { people: [], before: noPeople() } : null;
      const gear: Gear | null = part.type === 'Equipment' ? { pieces: [], before: noPieces() } : null;
      states.forEach((name, k) => {
        if (crew !== null) crew.before[name as PersonState] = times[time + k]! * NANO;
        else if (gear !== null) gear.before[name as PieceState] = times[time + k]! * NANO;
        else if (part.type !== 'Line' && part.type !== 'ShiftCalendar')
          before[this.#station(i, name)] += times[time + k]! * NANO;
      });
      time += states.length;
      const gone = this.#before?.[i];
      const all: Partial<Record<string, number>> = crew?.before ?? gear?.before ?? before;
      for (const [name, seconds] of Object.entries(gone?.seconds ?? {})) all[name]! -= seconds;
      const advance = advanceOf[i]!;
      const component: ComponentTrack = {
        station: null,
        line: part.type === 'Line' ? begin() : null,
        calendar: part.type === 'ShiftCalendar' ? begin() : null,
        crew,
        gear,
        before,
        waits: { at: [block.start], wait: [readWait(block.waits, wait)] },
        visits: { arrived: [], left: [], leftMax: [], unit: [], from: [], end: [] },
        cycles: { start: [], work: [], done: [], end: [], unit: [] },
        beats: null,
        deliveredBefore: delivered[i]! - (gone?.delivered ?? 0),
        scrappedBefore: scrapped[i]! - (gone?.scrapped ?? 0),
        advances: advance > 0 ? [moment(1 - advance)] : [],
      };
      wait += 2 + block.waits[wait + 1]!;
      for (let k = 0; k < part.people; k++, person += 4) {
        const [does, since, station, task] = block.people.subarray(person, person + 4);
        const track: PersonTrack = { at: [], state: [], station: [], task: [] };
        // A person does nothing yet before the first event says so.
        if (does! > 0) goesOn(track, moment(-since!), this.#states[i]![does! - 1]!, station!, task!);
        crew?.people.push(track);
      }
      for (let k = 0; k < part.pieces; k++, person += 4) {
        const [does, since, unit] = block.people.subarray(person, person + 4);
        const track: PieceTrack = { at: [], state: [], unit: [] };
        if (does! > 0) held.push([track, moment(-since!), this.#states[i]![does! - 1]!, unit!]);
        gear?.pieces.push(track);
      }
      const isStation = crew === null && gear === null && component.line === null && component.calendar === null;
      if (state !== undefined && isStation) component.station = { ...begin(), state: [this.#station(i, state)] };
      tracks.components.push(component);
      for (let k = 0; k < units[i]!; k++, row++) {
        const unit = tracks.units.material.length;
        tracks.units.material.push(material[row]!);
        tracks.units.variant.push(variant[row]!);
        const order = orderOf[row]!;
        tracks.units.orders.push(order > 0 ? [order] : []);
        const living: Living = { component: i, visit: component.visits.arrived.length, unit, cycle: -1 };
        tracks.living.set(unitOf[row]!, living);
        arrive(component, moment(-arrived[row]!), unit, fromOf[row]! - 1);
        if (hasCycle[row]! > 0) {
          living.cycle = component.cycles.start.length;
          startCycle(component, moment(-cycles[cycle]!), cycles[cycle + 1]! * NANO, cycles[cycle + 2]! * NANO, unit);
          cycle += 3;
        }
      }
      const { station, cycles: open } = component;
      const keeper =
        station === null || !this.#beatsOf.has(i)
          ? null
          : new BeatKeeper(block.start, working, far[i]! * NANO, lasts[i]! * NANO, open);
      tracks.keepers.push(keeper);
      component.beats = keeper?.beats ?? null;
    }
    for (const [track, since, state, unit] of held) staysWith(track, since, state, tracks.living, unit);
    for (let i = 0; i < block.orders.length; i += 2)
      tracks.units.orders[tracks.living.get(block.orders[i]!)!.unit]!.push(block.orders[i + 1]!);
    yield* this.#apply(tracks, block);
    return tracks;
  }

  *#append(tracks: Building): Generator<undefined, void> {
    const block = blocks.decode(this.#packed[tracks.last + 1]!);
    yield;
    yield* this.#apply(tracks, block);
    tracks.last = block.index;
    tracks.till = block.end;
  }

  /** The changes of a block. Until all are in, the tracks hold what they held. */
  *#apply(tracks: Building, block: blocks.Block): Generator<undefined, void> {
    const { components, units, living, keepers } = tracks;
    // The first visit of each component whose end changed: `leftMax` is rebuilt from there.
    const changed = new Map<ComponentTrack, number>();
    const leave = (unit: Living, time: number, end: VisitEnd): void => {
      const component = components[unit.component]!;
      component.visits.left[unit.visit] = time;
      component.visits.end[unit.visit] = end;
      changed.set(component, Math.min(changed.get(component) ?? Infinity, unit.visit));
      if (unit.cycle >= 0 && component.cycles.end[unit.cycle] === Infinity) component.cycles.end[unit.cycle] = time;
      if (unit.cycle >= 0) keepers[unit.component]?.finish(time, unit.cycle);
      unit.cycle = -1;
    };
    yield* blocks.inPieces(block, (table, columns, row, time) => {
      const first = columns[1]![row]!;
      switch (table) {
        case blocks.STATE: {
          const component = components[first]!;
          const name = this.#states[first]![columns[2]![row]!]!;
          const track: StateTrack<string> | null = component.station ?? component.line ?? component.calendar;
          if (track === null) break;
          const state = component.station === null ? name : this.#station(first, name);
          const i = track.state.length - 1;
          const stop = blocks.ownStop(state, columns[4]![row]!);
          // One stop can follow another at once.
          track.since.push(track.state[i] === state && track.stop[i] === stop ? track.since[i]! : time);
          track.stop.push(stop);
          track.at.push(time);
          track.state.push(state);
          track.working.push(columns[3]![row]! > 0);
          keepers[first]?.state(time, columns[3]![row]! > 0);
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
          keepers[unit.component]?.start(time, unit.cycle, columns[2]![row]! * NANO);
          break;
        }
        case blocks.CYCLE_END: {
          const unit = living.get(first)!;
          if (unit.cycle >= 0) {
            components[unit.component]!.cycles.end[unit.cycle] = time;
            keepers[unit.component]?.finish(time, unit.cycle);
          }
          unit.cycle = -1;
          break;
        }
        case blocks.UNIT_END: {
          leave(living.get(first)!, time, ENDS[columns[2]![row]!] ?? 'consumed');
          living.delete(first);
          break;
        }
        case blocks.PERSON: {
          const [, , who, does, station, task] = columns;
          const { crew, gear } = components[first]!;
          const state = this.#states[first]![does![row]! - 1]!;
          if (gear !== null) staysWith(gear.pieces[who![row]!]!, time, state, living, station![row]!);
          else goesOn(crew!.people[who![row]!]!, time, state, station![row]!, task![row]!);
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
    return state === 'blocked' && this.#moves[component]! ? 'held' : (state as StationState);
  }
}

/** The columns of a full state by their names. */
const columnsOf = (full: readonly Float64Array[]): Readonly<Record<keyof typeof blocks.FULL, Float64Array>> =>
  Object.fromEntries(Object.entries(blocks.FULL).map(([name, i]) => [name, full[i]!])) as Record<
    keyof typeof blocks.FULL,
    Float64Array
  >;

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

/** From `time` on a person does this. Station and task are the numbers of a block. */
function goesOn(track: PersonTrack, time: number, state: string, station: number, task: number): void {
  track.at.push(time);
  track.state.push(state as PersonState);
  track.station.push(station - 1);
  track.task.push(blocks.taskOf(task));
}

/** From `time` on a piece of equipment does this. The unit that has it is a number of a block, or 0. */
function staysWith(
  track: PieceTrack,
  time: number,
  state: string,
  living: ReadonlyMap<number, Living>,
  unit: number,
): void {
  track.at.push(time);
  track.state.push(state as PieceState);
  track.unit.push(living.get(unit - 1)?.unit ?? -1);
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
