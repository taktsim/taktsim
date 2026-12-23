// How far a station is from one unit that is ready to the next, kept as the changes of a block arrive. The program does
// the same to say where a block starts (`taktsim-run/src/way.rs`), so that a moment looks alike however one comes to it.
import type { Beats, Cycles } from '../run.ts';

/** Keeps the beats of one station. All its cycles go on together while it works: what it has worked is its clock. */
export class BeatKeeper {
  readonly beats: Beats = { at: [], far: [], rate: [], lasts: [] };
  #clock = 0;
  #working: boolean;
  /** When the clock says that each cycle in work is over, and the number of each. */
  readonly #goals: number[] = [];
  readonly #cycles: number[] = [];
  /** The least of them. */
  #next = Infinity;
  /** The last note. */
  #at: number;
  #far: number;
  #rate = 0;
  #lasts: number;

  /** Where it stands when the tracks begin, with the cycles that are in work then. */
  constructor(
    time: number,
    working: boolean,
    far: number,
    lasts: number,
    { work, done }: Pick<Cycles, 'work' | 'done'>,
  ) {
    this.#working = working;
    this.#at = time;
    this.#far = work.length > 0 ? far : -1;
    this.#lasts = lasts;
    for (let cycle = 0; cycle < work.length; cycle++) this.#add(cycle, work[cycle]! - done[cycle]!);
    this.#note();
  }

  state(time: number, working: boolean): void {
    this.#turn(time);
    this.#working = working;
    this.#note();
  }

  start(time: number, cycle: number, work: number): void {
    this.#turn(time);
    this.#add(cycle, this.#clock + work);
    if (this.#far <= 0) {
      this.#far = 0;
      this.#lasts = this.#next - this.#clock;
    }
    this.#note();
  }

  finish(time: number, cycle: number): void {
    this.#turn(time);
    const which = this.#cycles.indexOf(cycle);
    this.#cycles.splice(which, 1);
    this.#goals.splice(which, 1);
    this.#next = Infinity;
    for (const goal of this.#goals) this.#next = Math.min(this.#next, goal);
    this.#far = this.#goals.length > 0 ? 0 : -1;
    this.#lasts = this.#next - this.#clock;
    this.#note();
  }

  #add(cycle: number, goal: number): void {
    this.#goals.push(goal);
    this.#cycles.push(cycle);
    this.#next = Math.min(this.#next, goal);
  }

  /** Lets the clock run on to `time`. */
  #turn(time: number): void {
    const passed = time - this.#at;
    if (passed === 0) return;
    this.#at = time;
    if (this.#working) this.#clock += passed;
    this.#far = Math.min(1, this.#far + this.#rate * passed);
  }

  #note(): void {
    const { at, far, rate, lasts } = this.beats;
    const left = this.#next - this.#clock;
    this.#rate = this.#working && this.#far >= 0 && this.#far < 1 && left > 0 ? (1 - this.#far) / left : 0;
    // Of several changes at one moment the last holds.
    const last = at.length - 1;
    if (last >= 0 && at[last] === this.#at) {
      far[last] = this.#far;
      rate[last] = this.#rate;
      lasts[last] = this.#lasts;
      return;
    }
    at.push(this.#at);
    far.push(this.#far);
    rate.push(this.#rate);
    lasts.push(this.#lasts);
  }
}
