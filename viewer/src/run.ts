// What the drawing knows about a run: the contract between the reader of the recording (src/recording) and everything
// that draws. Times are seconds since the start of the run. Components are numbered as in the model file.
import type { Model } from './model.ts';

/**
 * What a station can do. The names are those of the trace, except `held`: `blocked` at a station of a Line with a takt.
 * It has finished and waits for its Line to move or, as the first of a Line that changes over as one, has a unit that
 * waits for the Line to run empty or to change over. Only the last station can be stuck, when what comes after it is
 * full. The reason it waits says which (`waitAt`). `unattended`: a stop, a repair or a changeover needs people who are not
 * there yet. `unequipped`: its unit needs equipment that others have (ADR-0069).
 */
export const STATION_STATES = [
  'idle',
  'busy',
  'blocked',
  'starved',
  'unattended',
  'unequipped',
  'down',
  'setup',
  'stopped',
  'off',
  'waiting',
  'held',
] as const;
export type StationState = (typeof STATION_STATES)[number];

export type LineState = 'empty' | 'running' | 'overrun' | 'blocked' | 'down' | 'setup' | 'stopped' | 'off';
/** What one person of a group does. */
export const PERSON_STATES = ['busy', 'walking', 'free', 'missing', 'off'] as const;
export type PersonState = (typeof PERSON_STATES)[number];
/** What one piece of equipment does: a unit has it, it is on its way back, or it can be had. */
export const PIECE_STATES = ['held', 'returning', 'free'] as const;
export type PieceState = (typeof PIECE_STATES)[number];
export type CalendarState = 'working' | 'break' | 'off' | 'planned_stop';

/** The states of one component, oldest first. The first entry may begin before the window. */
export interface StateTrack<S extends string> {
  at: number[];
  state: S[];
  /** When the component came into this state, or into this stop: earlier than `at` where only the work in it changed. */
  since: number[];
  /**
   * Which of the station's own kinds of stop holds it up (`Part.stops`); -1 for none of them. One that waits for people
   * can also wait for them for a `REPAIR`, a `CHANGEOVER` or a step of its cycle.
   */
  stop: number[];
  /** Whether work goes on: false while a breakdown or a break interrupts a cycle. */
  working: boolean[];
}

/** In place of a stop: what people do at a station beside clearing one. */
export const REPAIR = -2;
export const CHANGEOVER = -3;
export const LOAD = -4;
export const CYCLE = -5;
export const UNLOAD = -6;

/** What one person of a group did, oldest first. */
export interface PersonTrack {
  at: number[];
  state: PersonState[];
  /** The station they are at or walk to, or -1. */
  station: number[];
  /** What they do there, as in `StateTrack.stop`. */
  task: number[];
}

/** The people of a group. */
export interface Crew {
  readonly people: PersonTrack[];
  /** Seconds in each state from the start of the run to the start of the window, of all of them together. */
  before: Record<PersonState, number>;
}

/** What one piece of equipment did, oldest first. */
export interface PieceTrack {
  at: number[];
  state: PieceState[];
  /** The unit that has it, as an index into `Units`, or -1. It is where that unit is. */
  unit: number[];
}

/** The pieces of equipment of one kind. */
export interface Gear {
  readonly pieces: PieceTrack[];
  /** Seconds in each state from the start of the run to the start of the window, of all of them together. */
  before: Record<PieceState, number>;
}

/** How a visit ended: `null` while the unit is there. */
export type VisitEnd = 'moved' | 'delivered' | 'scrapped' | 'consumed' | null;

/** The units that were at one component, in the order they came. */
export interface Visits {
  arrived: number[];
  /** `Infinity` while the unit is there. */
  left: number[];
  /** The largest `left` up to here, so that a search finds the first unit that may still be there. */
  leftMax: number[];
  /** Index into `Units`. */
  unit: number[];
  /** The component the unit came from; -1 if it was made here. */
  from: number[];
  end: VisitEnd[];
}

/** The cycles of one station, oldest first. */
export interface Cycles {
  start: number[];
  /** The planned working time. */
  work: number[];
  /** How much of it was done when the window began. */
  done: number[];
  /** `Infinity` while it goes on. */
  end: number[];
  unit: number[];
}

/**
 * How far a station is on its way from one unit that is ready to the next, oldest first: with one unit at a time, how far
 * its cycle is. When a unit begins that is ready sooner than those before it, the rest of the way goes faster, but none of
 * it is gone back. Between two entries all goes on evenly.
 */
export interface Beats {
  at: number[];
  /** From 0 to 1; -1 with nothing in work. */
  far: number[];
  /** How much of the way is gone in a second: 0 while a breakdown or a break interrupts it. */
  rate: number[];
  /** Seconds of work that all of it was to take when it began. */
  lasts: number[];
}

/**
 * What a component waits for: a unit or a part, room behind it, the next advance of its Line, a station of the Line (a
 * Line only: one that is late, or the first, if it does not work and the Line is empty), its Line to run empty, the
 * changeover of its Line, people, or equipment. In the order of their numbers in the recording, from 1.
 */
export const WAIT_REASONS = [
  'unit',
  'room',
  'advance',
  'lateStation',
  'lineEmpty',
  'lineChangeover',
  'people',
  'equipment',
] as const;
export type WaitReason = (typeof WAIT_REASONS)[number];

/**
 * Why a component waits, and the components it waits on, the nearest first; for its own Line, the Line first. For
 * `advance` it is the Line alone: what holds that up is in the Line's own state and wait.
 */
export interface Wait {
  readonly reason: WaitReason;
  readonly on: readonly number[];
}

/** Why one component waits, oldest first; `null` while it does not. `waitAt` finds the one at a moment. */
export interface WaitTrack {
  at: number[];
  wait: (Wait | null)[];
}

export interface ComponentTrack {
  /** `null` for a Buffer and a Sink, which have no state, and for a Line, a ShiftCalendar, a group of people and equipment. */
  station: StateTrack<StationState> | null;
  line: StateTrack<LineState> | null;
  calendar: StateTrack<CalendarState> | null;
  /** The people of a group of them. */
  crew: Crew | null;
  /** The pieces of equipment. */
  gear: Gear | null;
  /** Seconds in each state from the start of the run to the start of the window. */
  before: Record<StationState, number>;
  waits: WaitTrack;
  visits: Visits;
  cycles: Cycles;
  /** `null` where there is no `station`. */
  beats: Beats | null;
  /** Units that ended here before the window. */
  deliveredBefore: number;
  scrappedBefore: number;
  /** When a Line moved its units on. */
  advances: number[];
}

/** One entry per unit in the window. Numbers count from 1 in the recording's lists of names; 0 is none. */
export interface Units {
  material: number[];
  variant: number[];
  /** All orders of the unit: one made of parts of several orders is of each of them. Empty for none. */
  orders: number[][];
}

/** A stretch of the run, as the drawing reads it. It grows at its end while the run plays. */
export interface Tracks {
  from: number;
  till: number;
  /** The first moment that is shown, as in `Recording.from`: counts and shares so far begin there. */
  begins: number;
  components: ComponentTrack[];
  units: Units;
  /** When units arrived over a path, by `pathKey`. */
  passes: Map<number, number[]>;
}

export const pathKey = (from: number, to: number): number => from * 2 ** 21 + to;

/** What of a run is shown: from `from` to `horizon`, as far as it has arrived. */
export interface Extent {
  /** The first moment that is shown; without it the start. */
  readonly from?: number;
  /** Seconds the run is to last. */
  readonly horizon: number;
}

/** Nothing of what is to be shown will come: the recording has ended before it begins, such as at its limit. */
export const isMissed = ({ from = 0, end, complete }: { from?: number; end: number; complete: boolean }): boolean =>
  from > 0 && complete && end <= from;

/** Where a moment stands in what is shown, from 0 to 1, and back. */
export const placeOf = ({ from = 0, horizon }: Extent, time: number): number => (time - from) / (horizon - from || 1);
export const momentAt = ({ from = 0, horizon }: Extent, place: number): number =>
  from + Math.max(0, Math.min(1, place)) * (horizon - from);

/** So many since `from`, in an hour; null while that says little. */
export const hourly = (count: number, { from = 0 }: { from?: number }, time: number): number | null =>
  time - from > 600 ? (count / (time - from)) * 3600 : null;

/** One run that arrives in blocks. */
export interface Recording {
  readonly run: number;
  /** `null` for a model that draws nothing by chance. */
  readonly seed: number | null;
  /** The name of the model file, if there is one. */
  readonly file: string | null;
  /** Seconds the run is to last. */
  readonly horizon: number;
  /** The first moment that is shown: 0, or the start of the last day where the page is about that alone. */
  readonly from: number;
  readonly model: Model;
  /** The names behind the numbers of `Units`: number n is entry n - 1. */
  readonly names: {
    readonly material: readonly string[];
    readonly variant: readonly string[];
    readonly order: readonly string[];
  };
  /** Seconds that have arrived so far. */
  readonly end: number;
  readonly complete: boolean;
  /** The tracks that hold the moment and the short time before it that a gliding unit needs; `null` until it has arrived. */
  at(time: number): Tracks | null;
  /** The same for a search, which must not change what is drawn meanwhile. */
  peek(time: number): Tracks | null;
}
