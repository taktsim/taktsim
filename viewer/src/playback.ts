// What plays: the versions of the model, the moment, and what is wrong with the last edit. It knows no page, so that
// every order in which things can arrive is tested.
import type { LoadError } from './error.ts';
import type { Model } from './model.ts';
import { isMissed } from './run.ts';

/**
 * How long an edited line waits for the moment that was watched, in milliseconds, before it is shown without it. The
 * server needs up to 0.3 s to see the edit and to begin the run, and an edit is to be seen within 1 s (spec §14).
 */
export const PATIENCE = 400;

/** What playback needs of a recording. */
export interface Playable {
  /** Seconds of the run that have arrived. */
  readonly end: number;
  /** The first moment that is shown; without it the start. */
  readonly from?: number;
  /** Nothing more comes. */
  complete: boolean;
  /** Where its local time comes from. */
  readonly model?: Pick<Model, 'local'>;
  /** The same run comes from its start once more. */
  again(): void;
}

/** What is wrong with the last edit. It holds until the server says otherwise, whatever else happens. */
export interface Problem {
  readonly file: string;
  readonly errors: readonly LoadError[];
  /** The run of the newest version ran into it: the drawing is of this file. Otherwise it is of the last good one. */
  readonly ofRun: boolean;
}

/** Something to say until the person moves on. */
export type Remark = 'ends' | 'ends before' | 'ends before day';

export class Playback<R extends Playable> {
  time = 0;
  speed = 60;
  playing = false;
  /** The clock is held, such as by a hand on the time bar. */
  held = false;
  shown: R | null = null;
  problem: Problem | null = null;
  remark: Remark | null = null;
  /** Where the person was when somebody pointed elsewhere, until they go back or stay. */
  left: { readonly time: number; readonly playing: boolean } | null = null;
  /** The person has moved the clock since somebody pointed. */
  movedOn = false;
  /** A new version whose moment has not arrived yet, and since when it is waited for. */
  #next: { recording: R; since: number } | null = null;
  /** The header of the newest run. */
  #header = '';
  /** The errors the newest run ended with, as text; none while it goes on. */
  #failed = '';

  /** The recording that blocks belong to. */
  get newest(): R | null {
    return this.#next?.recording ?? this.shown;
  }

  /** The drawing is of an older version than the file. */
  get stale(): boolean {
    return this.problem !== null && !this.problem.ofRun && this.shown !== null;
  }

  /**
   * A run comes from its start. After a lost connection, or when a hidden page is seen again, it is the one that the page
   * has: a run follows from what its header says. What has arrived then stays, and the page goes on where it was. So do
   * the errors of the last edit, until the server speaks of them: of an edit right after the header, and of why a run
   * failed only behind its last block.
   */
  begin(header: string, recording: () => R, now: number): void {
    if (header === this.#header && this.newest !== null) {
      this.newest.again();
      return;
    }
    this.#header = header;
    this.start(recording(), now);
  }

  start(recording: R, now: number): void {
    this.#next = { recording, since: now };
    this.#failed = '';
    this.problem = null;
  }

  /** The newest run has ended, with these errors if it failed. */
  finish(errors: readonly LoadError[]): void {
    if (this.newest !== null) this.newest.complete = true;
    this.#failed = errors.length === 0 ? '' : JSON.stringify(errors);
  }

  /** What the server says of the last edit; an empty list when all is well. The errors of a run are those it ended with. */
  report(file: string, errors: readonly LoadError[]): void {
    this.problem = errors.length === 0 ? null : { file, errors, ofRun: JSON.stringify(errors) === this.#failed };
  }

  /** The new version, once it is to be shown: when it holds the moment that is watched, so that nothing flickers. */
  change(now: number): R | null {
    if (this.#next === null) return null;
    const { recording, since } = this.#next;
    const wait = this.shown !== null && recording.end < this.time && !recording.complete;
    if (wait && now - since < PATIENCE) return null;
    this.#next = null;
    this.shown = recording;
    this.time = Math.max(this.time, recording.from ?? 0);
    this.remark = null;
    return recording;
  }

  /** Lets the clock run on by so many seconds of the person's time. */
  advance(seconds: number): void {
    const run = this.shown;
    if (run === null) return;
    // The clock stands where the day begins: no other day is shown in its place.
    if (isMissed(run)) {
      this.playing = false;
      this.remark = 'ends before day';
      return;
    }
    if (this.time > run.end) {
      // An edited run has not reached the moment that was watched. Once it is over, it never will.
      if (!run.complete) return;
      this.time = run.end;
      this.playing = false;
      this.remark = 'ends before';
      return;
    }
    if (!this.playing || this.held) return;
    // The run may still be computed: the clock waits at the end of what has arrived.
    this.time = Math.min(run.end, this.time + seconds * this.speed);
    if (this.time < run.end || !run.complete) return;
    this.playing = false;
    this.remark = 'ends';
  }

  play(yes: boolean): void {
    if (yes && this.shown?.complete === true && this.time >= this.shown.end) this.seek(0);
    this.playing = yes;
    this.movedOn = true;
  }

  /**
   * Somebody points to a moment of the run, which may not have arrived yet: the clock goes there and waits. Without a
   * time it stays. Where the person was is kept, also when the next one points before they have gone back.
   */
  point(time: number | null): void {
    this.left ??= { time: this.time, playing: this.playing };
    this.movedOn = false;
    if (time === null) return;
    this.playing = false;
    this.time = Math.max(this.shown?.from ?? 0, time);
    this.remark = null;
  }

  /** Back to where the person was before somebody pointed. An edited run may not have reached it: the clock waits there. */
  back(): void {
    if (this.left === null) return;
    const { time, playing } = this.left;
    this.left = null;
    this.time = time;
    this.remark = null;
    this.playing = playing;
  }

  seek(time: number): void {
    if (this.shown === null) return;
    this.time = Math.max(this.shown.from ?? 0, Math.min(this.shown.end, time));
    this.remark = null;
    this.movedOn = true;
  }
}
