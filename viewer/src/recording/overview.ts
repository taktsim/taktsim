// The whole run at a glance: how every component spent each stretch of it, for the strip, and where the stops began.
// It takes the blocks one by one as they arrive, and keeps a few bytes per stretch however long the run is.
import type { Model } from '../model.ts';
import type { CalendarState, LineState, StationState } from '../run.ts';
import * as blocks from './blocks.ts';

/** What a state looks like on the strip. The order counts: of two that took equally long, the later one shows. */
export const LOOKS = ['dark', 'lit', 'off', 'break', 'stopped', 'held', 'blocked', 'setup', 'down'] as const;
export type Look = (typeof LOOKS)[number];
const LIT = LOOKS.indexOf('lit');
const DOWN = LOOKS.indexOf('down');

const LOOK_OF: Readonly<Record<StationState | LineState | CalendarState, Look>> = {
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
  setup: 'setup',
  down: 'down',
  stopped: 'stopped',
  planned_stop: 'stopped',
  break: 'break',
  off: 'off',
};
/** The looks that begin a stop to jump to. */
const STOPS: readonly number[] = (['down', 'setup', 'stopped'] as const).map((look) => LOOKS.indexOf(look));

/** The looks that count as lost time. */
const LOST: readonly number[] = (['down', 'setup', 'blocked'] as const).map((look) => LOOKS.indexOf(look));

/** Stretches of the run: more than a wide screen has points. */
export const STRETCHES = 2048;

/** One component over the whole run, one entry per stretch. */
export interface Course {
  /** The share of working time, or how full the Buffer was at most; 255 is all. */
  readonly level: Uint8Array;
  /** Index into `LOOKS`: a breakdown however short, otherwise what took more than half of the stretch, or 0. */
  readonly look: Uint8Array;
}

/** The start of a breakdown, a changeover or a planned stop. */
export interface Stop {
  readonly time: number;
  readonly component: number;
}

export class Overview {
  /** Up to where the run has been read, in seconds. */
  till = 0;
  readonly courses: readonly Course[];
  /** Oldest first. */
  readonly stops: Stop[] = [];
  /** Seconds each component was down, changing over or stuck. */
  readonly lost: Float64Array;
  readonly #stretch: number;
  readonly #looks: readonly (readonly number[])[];
  readonly #places: readonly number[];
  /** Per component: the look it has now, or how many units a Buffer holds. */
  readonly #now: Float64Array;
  /** Up to where the component has been read. */
  readonly #at: Float64Array;
  /** Per component and look: seconds in the stretch under way; for a Buffer the most units in it. */
  readonly #sum: Float64Array;

  constructor(model: Model, states: readonly (readonly string[])[], horizon: number) {
    const count = model.parts.length;
    this.#stretch = (horizon > 0 ? horizon : 1) / STRETCHES;
    this.courses = model.parts.map(() => ({ level: new Uint8Array(STRETCHES), look: new Uint8Array(STRETCHES) }));
    this.lost = new Float64Array(count);
    this.#looks = model.parts.map((part, i) =>
      states[i]!.map((name) => {
        const held = name === 'blocked' && part.line >= 0 && part.type !== 'Source';
        return LOOKS.indexOf(held ? 'held' : LOOK_OF[name as StationState]);
      }),
    );
    this.#places = model.parts.map((part) => (part.type === 'Buffer' ? part.capacity : 0));
    this.#now = new Float64Array(count).fill(-1);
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
        const look = this.#looks[i]![full[blocks.FULL.state]![i]!] ?? -1;
        this.#turn(i, look, block.start);
      }
      row += units;
    });
    blocks.eachChange(block, (table, columns, change, time) => {
      const first = columns[1]![change]!;
      const second = columns[2]![change]!;
      if (table === blocks.STATE) {
        this.#spend(first, time);
        this.#turn(first, this.#looks[first]![second] ?? -1, time);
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

  #turn(component: number, look: number, time: number): void {
    if (this.#now[component] === look) return;
    this.#now[component] = look;
    if (STOPS.includes(look)) this.stops.push({ time, component });
  }

  /** Counts what the component does now, up to `time`, and writes the stretches that end before. */
  #spend(component: number, time: number): void {
    const now = this.#now[component]!;
    const row = component * LOOKS.length;
    const buffer = this.#places[component]! > 0;
    let at = this.#at[component]!;
    if (now >= 0 && !buffer && LOST.includes(now)) this.lost[component]! += time - at;
    for (;;) {
      const end = (this.#index(at) + 1) * this.#stretch;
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
    return Math.min(STRETCHES - 1, Math.floor(time / this.#stretch + 1e-6));
  }

  #write(component: number, stretch = this.#index(this.#at[component]!)): void {
    const { level, look } = this.courses[component]!;
    const row = component * LOOKS.length;
    const places = this.#places[component]!;
    if (places > 0) {
      level[stretch] = Math.min(255, Math.ceil((this.#sum[row]! / places) * 255));
      return;
    }
    let all = 0;
    let most = 0;
    for (let k = 0; k < LOOKS.length; k++) {
      all += this.#sum[row + k]!;
      if (this.#sum[row + k]! >= this.#sum[row + most]!) most = k;
    }
    if (all <= 0) return;
    level[stretch] = Math.round((this.#sum[row + LIT]! / all) * 255);
    look[stretch] = this.#sum[row + DOWN]! > 0 ? DOWN : this.#sum[row + most]! * 2 > all ? most : 0;
  }
}
