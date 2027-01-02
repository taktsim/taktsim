// Finding the moments worth a jump: the event before or after, the stop before or after, and what a station did last.
import type { Part } from './model.ts';
import type { Stop } from './recording/overview.ts';
import type { ComponentTrack, Recording, StateTrack, Tracks } from './run.ts';
import { lastAt } from './tracks.ts';

/** Two moments closer than this are one: what a sum of fractions of a second leaves. */
const SAME = 1e-7;

const stateTrack = (component: ComponentTrack): StateTrack<string> | null =>
  component.station ?? component.line ?? component.calendar;

/** Of a sorted list the entry next to `time` in a direction. */
function beside(sorted: readonly number[], time: number, direction: 1 | -1): number {
  const i = direction > 0 ? lastAt(sorted, time + SAME) + 1 : lastAt(sorted, time - SAME);
  return sorted[i] ?? direction * Infinity;
}

function nearest(tracks: Tracks, time: number, direction: 1 | -1, part: number): number {
  let best = direction * Infinity;
  const take = (found: number): void => {
    if (Number.isFinite(found)) best = direction > 0 ? Math.min(best, found) : Math.max(best, found);
  };
  const one = (component: ComponentTrack): void => {
    const states = stateTrack(component);
    if (states !== null) take(beside(states.at, time, direction));
    take(beside(component.visits.arrived, time, direction));
    take(beside(component.advances, time, direction));
    for (const { at } of component.crew?.people ?? []) take(beside(at, time, direction));
    for (const { at } of component.gear?.pieces ?? []) take(beside(at, time, direction));
    for (const left of component.visits.left) if (direction > 0 ? left > time + SAME : left < time - SAME) take(left);
  };
  const chosen = tracks.components[part];
  if (chosen !== undefined) one(chosen);
  else tracks.components.forEach(one);
  return best;
}

/**
 * Looks for the next moment, or with -1 the one before, at which something changes: at `part`, or with -1 anywhere.
 * It pauses after each stretch of the recording without one, so that a long quiet time does not hold up the page.
 */
export function* findEvent(
  recording: Recording,
  time: number,
  direction: 1 | -1,
  part: number,
): Generator<undefined, number | null> {
  let at = time;
  for (;;) {
    const tracks = recording.peek(at);
    if (tracks === null) return null;
    const found = nearest(tracks, time, direction, part);
    // What lies before the window is known only in part.
    if (direction > 0 ? Number.isFinite(found) : found >= tracks.from) return found;
    if (direction > 0 ? tracks.till >= recording.end : tracks.from <= 0) return null;
    at = direction > 0 ? Math.min(recording.end, tracks.till + SAME) : tracks.from - SAME;
    yield;
  }
}

/** Whether breakdowns, changeovers or planned stops can befall it. */
export const canStop = (part: Part | undefined): boolean =>
  part !== undefined && !['Source', 'Sink', 'Buffer', 'Operator', 'Equipment'].includes(part.type);

/** The start of the breakdown, changeover or planned stop after `time`, or with -1 before it. */
export function stopBeside(stops: readonly Stop[], time: number, direction: 1 | -1, part: number): number | null {
  const step = direction > 0 ? 1 : -1;
  for (let i = direction > 0 ? 0 : stops.length - 1; i >= 0 && i < stops.length; i += step) {
    const stop = stops[i]!;
    if ((direction > 0 ? stop.time > time + SAME : stop.time < time - SAME) && (part < 0 || stop.component === part))
      return stop.time;
  }
  return null;
}

export interface Happening {
  readonly time: number;
  readonly state: string;
}

const RUNS: readonly string[] = ['busy', 'running', 'working'];

/** Where a station of a Line went on waiting from one moment to before another, but for something else; latest first. */
function changes(
  { station, waits }: ComponentTrack,
  from: number,
  till: number,
  time: number,
  state: string,
): Happening[] {
  if (station === null) return [];
  const found: Happening[] = [];
  let i = lastAt(waits.at, from);
  let reason = waits.wait[i]?.reason;
  for (i++; i < waits.at.length && waits.at[i]! < till && waits.at[i]! <= time; i++) {
    const next = waits.wait[i]?.reason;
    if (next === undefined || next === reason) continue;
    if (reason !== undefined && waits.at[i]! < (waits.at[i + 1] ?? Infinity))
      found.unshift({ time: waits.at[i]!, state });
    reason = next;
  }
  return found;
}

/** The last stops and waits of a component that began no earlier than `from`, latest first. */
export function lastStops(component: ComponentTrack, time: number, most: number, from = 0): Happening[] {
  const found: Happening[] = [];
  const track = stateTrack(component);
  if (track === null) return found;
  for (let i = lastAt(track.at, time); i >= 0 && found.length < most; i--) {
    const state = track.state[i]!;
    // An entry can repeat its state, when only the work in it changed. One that another follows at once never held.
    const same = state === track.state[i - 1] && track.stop[i] === track.stop[i - 1];
    if (RUNS.includes(state) || same || track.at[i + 1] === track.at[i]) continue;
    found.push(...changes(component, track.at[i]!, track.at[i + 1] ?? Infinity, time, state));
    found.push({ time: track.since[i]!, state });
  }
  return found.filter((one) => one.time >= from).slice(0, most);
}
