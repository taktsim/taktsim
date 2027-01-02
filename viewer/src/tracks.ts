// Reading a moment from the tracks (run.ts). Everything is found by search, so time can go both ways.
import { PERSON_STATES, PIECE_STATES, STATION_STATES } from './run.ts';
import type { ComponentTrack, Crew, Gear, PersonState, PieceState, StateTrack, StationState, Tracks } from './run.ts';

/** The index of the last entry of a sorted list that is at or before `time`, or -1. */
export function lastAt(sorted: readonly number[], time: number): number {
  let low = 0;
  let high = sorted.length;
  while (low < high) {
    const middle = (low + high) >> 1;
    if (sorted[middle]! <= time) low = middle + 1;
    else high = middle;
  }
  return low - 1;
}

/** The index of the state that holds at `time`. */
export const stateIndex = (track: StateTrack<string>, time: number): number => Math.max(0, lastAt(track.at, time));

/** The kind of its own stops that holds a station up at `time`: its place in `Part.stops`, or -1. */
export const stopAt = ({ station }: ComponentTrack, time: number): number =>
  station === null ? -1 : station.stop[stateIndex(station, time)]!;

export const noTime = (): Record<StationState, number> => ({
  idle: 0,
  busy: 0,
  blocked: 0,
  starved: 0,
  unattended: 0,
  unequipped: 0,
  down: 0,
  setup: 0,
  stopped: 0,
  off: 0,
  waiting: 0,
  held: 0,
});

export const noPeople = (): Record<PersonState, number> => ({ busy: 0, walking: 0, free: 0, missing: 0, off: 0 });

export const noPieces = (): Record<PieceState, number> => ({ held: 0, returning: 0, free: 0 });

/** Fills `into` with the share of each state between two moments of the window. */
export function shares(
  track: StateTrack<StationState>,
  from: number,
  to: number,
  into: Record<StationState, number>,
): Record<StationState, number> {
  for (const state of STATION_STATES) into[state] = 0;
  const span = to - from;
  if (span <= 0) {
    into[track.state[stateIndex(track, to)]!] = 1;
    return into;
  }
  let end = to;
  for (let i = stateIndex(track, to); i >= 0 && end > from; i--) {
    const start = i === 0 ? from : Math.max(from, track.at[i]!);
    into[track.state[i]!] += (end - start) / span;
    end = start;
  }
  return into;
}

/** The share of each state from the first moment shown to `time`. */
export function sharesSoFar(tracks: Tracks, component: ComponentTrack, time: number): Record<StationState, number> {
  const total = noTime();
  const track = component.station;
  const length = time - tracks.begins;
  if (track === null || length <= 0) return total;
  const inWindow = shares(track, tracks.from, time, noTime());
  for (const state of STATION_STATES)
    total[state] = (component.before[state] + inWindow[state] * Math.max(0, time - tracks.from)) / length;
  return total;
}

/** How far a cycle is at `time`, from 0 to 1; breakdowns and breaks do not count. */
export function cycleProgress(tracks: Tracks, component: ComponentTrack, cycle: number, time: number): number {
  const { start, work, done } = component.cycles;
  const track = component.station;
  if (track === null) return 0;
  const from = Math.max(start[cycle]!, tracks.from);
  let worked = done[cycle]!;
  let end = time;
  for (let i = stateIndex(track, time); i >= 0 && end > from; i--) {
    const begin = i === 0 ? from : Math.max(from, track.at[i]!);
    if (track.working[i]!) worked += end - begin;
    end = begin;
  }
  return work[cycle]! > 0 ? Math.min(1, worked / work[cycle]!) : 1;
}

/** The oldest cycle that goes on at `time`, or -1. */
export function openCycle(component: ComponentTrack, time: number): number {
  const { start, end } = component.cycles;
  let found = -1;
  for (let i = lastAt(start, time), looked = 0; i >= 0 && looked < 64; i--, looked++) if (end[i]! > time) found = i;
  return found;
}

/** Calls `visit` for every unit that is at the component at `time`, in the order they came. */
export function eachInside(component: ComponentTrack, time: number, visit: (index: number) => void): void {
  const { arrived, left, leftMax } = component.visits;
  const last = lastAt(arrived, time);
  for (let i = lastAt(leftMax, time) + 1; i <= last; i++) if (left[i]! > time) visit(i);
}

export function countInside(component: ComponentTrack, time: number): number {
  let count = 0;
  eachInside(component, time, () => count++);
  return count;
}

/** Units delivered at a Sink up to `time`. */
export const delivered = (component: ComponentTrack, time: number): number =>
  component.deliveredBefore + lastAt(component.visits.arrived, time) + 1;

/** Units that ended at this component up to `time` in the way given. */
export function scrapped(component: ComponentTrack, time: number): number {
  const { arrived, left, end } = component.visits;
  let count = component.scrappedBefore;
  for (let i = lastAt(arrived, time); i >= 0; i--) if (end[i] === 'scrapped' && left[i]! <= time) count++;
  return count;
}

/** What one person does at a moment. */
export interface PersonNow {
  readonly state: PersonState;
  /** The station they are at or walk to, or -1, and what they do there (`StateTrack.stop`). */
  readonly station: number;
  readonly task: number;
  readonly since: number;
}

/** What each person of a group does, in their order; none for whom the run has not said it yet. */
export const peopleAt = (crew: Crew, time: number): PersonNow[] =>
  crew.people.flatMap(({ at, state, station, task }) => {
    const i = lastAt(at, time);
    return i < 0 ? [] : [{ state: state[i]!, station: station[i]!, task: task[i]!, since: at[i]! }];
  });

/** How many people of a group are in each state. */
export function headcount(crew: Crew, time: number): Record<PersonState, number> {
  const count = noPeople();
  for (const { state } of peopleAt(crew, time)) count[state]++;
  return count;
}

/** The share of each state from the start of the run to `time`, of the time of all people of a group. */
export const peopleSoFar = (tracks: Tracks, { people, before }: Crew, time: number): Record<PersonState, number> =>
  allSoFar(tracks, people, before, PERSON_STATES, time);

/** The same for the pieces of equipment. */
export const piecesSoFar = (tracks: Tracks, { pieces, before }: Gear, time: number): Record<PieceState, number> =>
  allSoFar(tracks, pieces, before, PIECE_STATES, time);

function allSoFar<S extends string>(
  tracks: Tracks,
  all: readonly { at: number[]; state: S[] }[],
  before: Readonly<Record<S, number>>,
  states: readonly S[],
  time: number,
): Record<S, number> {
  const total = Object.fromEntries(states.map((state) => [state, 0])) as Record<S, number>;
  const length = time - tracks.begins;
  if (length <= 0 || all.length === 0) return total;
  for (const { at, state } of all)
    for (let i = lastAt(at, time), end = time; i >= 0 && end > tracks.from; i--) {
      const start = Math.max(tracks.from, at[i]!);
      total[state[i]!] += end - start;
      end = start;
    }
  for (const state of states) total[state] = (total[state] + before[state]) / (length * all.length);
  return total;
}

/** What one piece of equipment does at a moment, and the unit that has it, or -1. */
export interface PieceNow {
  readonly state: PieceState;
  readonly unit: number;
  readonly since: number;
}

/** What each piece does, in their order; none for which the run has not said it yet. */
export const piecesAt = (gear: Gear, time: number): PieceNow[] =>
  gear.pieces.flatMap(({ at, state, unit }) => {
    const i = lastAt(at, time);
    return i < 0 ? [] : [{ state: state[i]!, unit: unit[i]!, since: at[i]! }];
  });

/** How many pieces are in each state. */
export function pieceCount(gear: Gear, time: number): Record<PieceState, number> {
  const count = noPieces();
  for (const { state } of piecesAt(gear, time)) count[state]++;
  return count;
}

/** The component at which each of these units is, as far as it is at one. */
export function whereAre(tracks: Tracks, units: ReadonlySet<number>, time: number): Map<number, number> {
  const found = new Map<number, number>();
  if (units.size === 0) return found;
  for (const [i, component] of tracks.components.entries()) {
    eachInside(component, time, (visit) => {
      const unit = component.visits.unit[visit]!;
      if (units.has(unit)) found.set(unit, i);
    });
    if (found.size === units.size) break;
  }
  return found;
}

/** How many pieces of the equipment are at each component, with the units that have them. */
export function heldAt(tracks: Tracks, gear: Gear, time: number): Map<number, number> {
  const units = piecesAt(gear, time).flatMap(({ unit }) => (unit < 0 ? [] : [unit]));
  const where = whereAre(tracks, new Set(units), time);
  const count = new Map<number, number>();
  for (const unit of units) {
    const component = where.get(unit);
    if (component !== undefined) count.set(component, (count.get(component) ?? 0) + 1);
  }
  return count;
}
