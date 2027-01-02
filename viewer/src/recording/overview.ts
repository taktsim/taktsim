// The whole run at a glance: how every component spent each stretch of it, for the strip, and where the stops began.
// It takes the blocks one by one as they arrive, and keeps a few bytes per stretch however long the run is.
import { movesWithLine } from '../model.ts';
import type { Model } from '../model.ts';
import { CHANGEOVER, CYCLE, LOAD, REPAIR, UNLOAD } from '../run.ts';
import type { CalendarState, LineState, StationState } from '../run.ts';
import * as blocks from './blocks.ts';

/** What a state looks like on the strip. */
export const LOOKS = [
  'dark',
  'lit',
  'off',
  'break',
  'stopped',
  'held',
  'blocked',
  'unattended',
  'unequipped',
  'setup',
  'down',
] as const;
export type Look = (typeof LOOKS)[number];
export const LIT = LOOKS.indexOf('lit');
const DOWN = LOOKS.indexOf('down');

export const LOOK_OF: Readonly<Record<StationState | LineState | CalendarState, Look>> = {
  idle: 'dark',
  starved: 'dark',
  waiting: 'dark',
  empty: 'dark',
  busy: 'lit',
  running: 'lit',
  working: 'lit',
  held: 'held',
  overrun: 'held',
  blocked: 'blocked',
  unattended: 'unattended',
  unequipped: 'unequipped',
  setup: 'setup',
  down: 'down',
  stopped: 'stopped',
  planned_stop: 'stopped',
  break: 'break',
  off: 'off',
};
/** The looks that begin a stop to jump to. */
const STOPS: readonly number[] = (['down', 'setup', 'stopped', 'unattended'] as const).map((look) =>
  LOOKS.indexOf(look),
);

/** The looks that count as lost time. */
const LOST: readonly number[] = (['down', 'setup', 'blocked', 'unattended', 'unequipped'] as const).map((look) =>
  LOOKS.indexOf(look),
);

/** Stretches of the run: more than a wide screen has points. */
export const STRETCHES = 2048;

/** What rounding can add to a stretch or take from it, as a share of it. */
const HAIR = 1e-9;

/** One component over the whole run, one entry per stretch. */
export interface Course {
  /** Per look its share of the time, 255 is all; none for a look that never came. `dark` is what the others leave. */
  readonly shares: (Uint8Array | undefined)[];
  /** How full a Buffer was at most; 255 is full. None for anything else. */
  readonly fill: Uint8Array | null;
}

/**
 * What a column of the strip shows that stands for some stretches: a breakdown however short, otherwise what took more
 * than half of the time. Where nothing did, the look is `dark` or `lit`, and the level is the share of work, 0 to 1.
 */
export function column(course: Course, first: number, end: number): { look: Look; level: number } {
  if (course.fill !== null) {
    let most = 0;
    for (let k = first; k < end; k++) most = Math.max(most, course.fill[k]!);
    return { look: 'dark', level: most / 255 };
  }
  const all = (end - first) * 255;
  let look: Look = 'dark';
  let level = 0;
  for (let i = LIT; i < LOOKS.length; i++) {
    const shares = course.shares[i];
    if (shares === undefined) continue;
    let sum = 0;
    for (let k = first; k < end; k++) sum += shares[k]!;
    if (i === LIT) level = sum / all;
    if (sum * 2 > all || (i === DOWN && sum > 0)) look = LOOKS[i]!;
  }
  return { look, level };
}

/** What people do in each cycle. */
const STEPS: readonly number[] = [LOAD, CYCLE, UNLOAD];

/**
 * Whether one look goes on with the stop of the other: it waits for people, and then they are there, or they leave and it
 * waits for others.
 */
function sameStop(look: Look | undefined, stop: number, then: Look | undefined, next: number): boolean {
  if (look === 'unattended' && then === 'unattended') return stop === next;
  const [waits, works, does] = look === 'unattended' ? [stop, next, then] : [next, stop, look];
  if (look !== 'unattended' && then !== 'unattended') return false;
  if (waits === REPAIR) return does === 'down' && works < 0;
  return waits === CHANGEOVER ? does === 'setup' : waits === works;
}

/** The start of a breakdown, a changeover or a planned stop, or of the wait for the people it needs. */
export interface Stop {
  readonly time: number;
  readonly component: number;
}

export class Overview {
  /** Up to where the run has been read, in seconds. */
  till = 0;
  /** Where the stretches and the stops to jump to begin: later than the run where only its last day is of interest. */
  readonly from: number;
  readonly courses: readonly Course[];
  /** Oldest first. */
  readonly stops: Stop[] = [];
  /** Seconds each component was down, changing over, stuck, or without the people or the equipment it needs. */
  readonly lost: Float64Array;
  readonly #stretch: number;
  readonly #looks: readonly (readonly number[])[];
  readonly #places: readonly number[];
  /** Per component: the look it has now, or how many units a Buffer holds. */
  readonly #now: Float64Array;
  /** Per component: which of its own stops holds it up, or -1. */
  readonly #stop: Float64Array;
  /** Up to where the component has been read. */
  readonly #at: Float64Array;
  /** Per component and look: seconds in the stretch under way; for a Buffer the most units in it. */
  readonly #sum: Float64Array;

  constructor(model: Model, states: readonly (readonly string[])[], horizon: number, from = 0) {
    const count = model.parts.length;
    this.from = from;
    this.#stretch = (horizon > from ? horizon - from : 1) / STRETCHES;
    this.courses = model.parts.map((part) => ({
      shares: [],
      fill: part.type === 'Buffer' ? new Uint8Array(STRETCHES) : null,
    }));
    this.lost = new Float64Array(count);
    this.#looks = model.parts.map((part, i) =>
      states[i]!.map((name) => {
        return LOOKS.indexOf(name === 'blocked' && movesWithLine(model, part) ? 'held' : LOOK_OF[name as StationState]);
      }),
    );
    this.#places = model.parts.map((part) => (part.type === 'Buffer' ? part.capacity : 0));
    this.#now = new Float64Array(count).fill(-1);
    this.#stop = new Float64Array(count).fill(-1);
    this.#at = new Float64Array(count);
    this.#sum = new Float64Array(count * LOOKS.length);
  }

  add(bytes: Uint8Array): void {
    const block = blocks.decode(bytes, [blocks.STATE, blocks.MOVE]);
    const { full } = block;
    const inBuffer = new Map<number, number>();
    let row = 0;
    this.#places.forEach((places, i) => {
      const units = full[blocks.FULL.units]![i]!;
      if (places > 0) {
        for (let k = 0; k < units; k++) inBuffer.set(full[blocks.FULL.unit]![row + k]!, i);
        this.#now[i] = units;
      } else {
        this.#turn(i, full[blocks.FULL.state]![i]!, full[blocks.FULL.about]![i]!, block.start);
      }
      row += units;
    });
    blocks.eachChange(block, (table, columns, change, time) => {
      const first = columns[1]![change]!;
      const second = columns[2]![change]!;
      if (table === blocks.STATE) {
        this.#spend(first, time);
        this.#turn(first, second, columns[4]![change]!, time);
        return;
      }
      const from = inBuffer.get(first);
      if (from !== undefined) {
        this.#spend(from, time);
        this.#now[from]!--;
        inBuffer.delete(first);
      }
      if (this.#places[second]! > 0) {
        this.#spend(second, time);
        this.#now[second]!++;
        inBuffer.set(first, second);
      }
    });
    for (let i = 0; i < this.#places.length; i++) {
      this.#spend(i, block.end);
      this.#write(i);
    }
    this.till = block.end;
  }

  #turn(component: number, state: number, about: number, time: number): void {
    const look = this.#looks[component]![state] ?? -1;
    const stop = blocks.ownStop(LOOKS[look], about);
    // The state comes first, and in the same instant the task that the people are missing for. Nothing begins between them.
    if (LOOKS[look] === 'unattended' && stop === -1) return;
    // One stop can follow another at once: each has a start to jump to.
    if (this.#now[component] === look && this.#stop[component] === stop) return;
    // When a stop ends, or the calendar begins one during it, the state's note comes later:
    // until then the look stays and names no stop, which is no start.
    const same = sameStop(LOOKS[this.#now[component]!], this.#stop[component]!, LOOKS[look], stop);
    const begins = (this.#now[component] !== look || stop !== -1) && !same;
    this.#now[component] = look;
    this.#stop[component] = stop;
    // As a stop ends, its station can wait once more for the people of the stop, and in the same instant go on with
    // something else: what took no time was no start.
    if (!same) this.#takeBack(component, time);
    // People who are part of each cycle are waited for all the time: that is lost time, but nothing to jump to.
    if (time >= this.from && begins && STOPS.includes(look) && !STEPS.includes(stop))
      this.stops.push({ time, component });
  }

  /** Forgets the start that a component has at this very instant, if it has one. */
  #takeBack(component: number, time: number): void {
    for (let i = this.stops.length - 1; i >= 0 && this.stops[i]!.time === time; i--)
      if (this.stops[i]!.component === component) this.stops.splice(i, 1);
  }

  /** Counts what the component does now, up to `time`, and writes the stretches that end before. */
  #spend(component: number, time: number): void {
    const now = this.#now[component]!;
    const row = component * LOOKS.length;
    const buffer = this.#places[component]! > 0;
    let at = Math.max(this.from, this.#at[component]!);
    // Before that only the look is kept, which may go on.
    if (time <= this.from) {
      this.#at[component] = time;
      return;
    }
    if (now >= 0 && !buffer && LOST.includes(now)) this.lost[component]! += time - at;
    for (;;) {
      const end = this.from + (this.#index(at) + 1) * this.#stretch;
      const last = time < end || this.#index(at) === STRETCHES - 1;
      if (buffer) this.#sum[row] = Math.max(this.#sum[row]!, now);
      else if (now >= 0) this.#sum[row + now]! += (last ? time : end) - at;
      if (last) break;
      this.#at[component] = at = end;
      this.#write(component, this.#index(end) - 1);
      this.#sum.fill(0, row, row + LOOKS.length);
    }
    this.#at[component] = time;
  }

  /** The stretch a moment is in. A moment that a division puts a hair before its stretch belongs to it. */
  #index(time: number): number {
    return Math.min(STRETCHES - 1, Math.max(0, Math.floor((time - this.from) / this.#stretch + HAIR)));
  }

  #write(component: number, stretch = this.#index(this.#at[component]!)): void {
    const { shares, fill } = this.courses[component]!;
    const row = component * LOOKS.length;
    if (fill !== null) {
      fill[stretch] = Math.min(255, Math.ceil((this.#sum[row]! / this.#places[component]!) * 255));
      return;
    }
    let all = 0;
    for (let k = 0; k < LOOKS.length; k++) all += this.#sum[row + k]!;
    if (all <= 0) return;
    for (let k = LIT; k < LOOKS.length; k++) {
      const share = this.#sum[row + k]! / all;
      if (share <= 4 * HAIR && shares[k] === undefined) continue;
      // A breakdown never rounds to nothing.
      const least = k === DOWN && share > 4 * HAIR ? 1 : 0;
      (shares[k] ??= new Uint8Array(STRETCHES))[stretch] = Math.max(least, Math.round(share * 255));
    }
  }
}
