// The light of a state: on the symbol of a station or on its plate, on its outline, on the floor, and on the steps of its
// cycle. A paused view shows the exact state. While a run plays, states can change many times in a second of watching, and
// light that goes along could harm people. So a look is chosen every quarter of a second of watching (`Steps`). Up to the
// next one it either goes evenly there, or, where the pattern or the colour is another, changes at once and then stays.
// Whatever a run does, no light so goes up more than three times in a second.
import { BACK, BRIGHT, follows, STEP, Steps, worksAt } from './glow.ts';
import type { Works } from './glow.ts';
import type { Part } from './model.ts';
import type { ComponentTrack, StateTrack, StationState, Tracks } from './run.ts';
import { TOP } from './shaders.ts';
import { cycleProgress, lastAt, openCycle, stateIndex } from './tracks.ts';

/** From this speed on, a breakdown shows for half a second of watching, and below it for a quarter, however short it was. */
const FAST = 600;
/** With so many changes in the last second of watching, a state is seen as it is. With more, the one that took most is. */
const FEW = 2;
/** The steps of the cycle on the front of a station. */
export const LIT_STEPS = 8;
/** A broken station takes so long for a beat, in seconds of watching. */
const BEAT = 1.07;
/** The ring of a new breakdown grows for so long, and there is none so soon after another breakdown. */
const RING = 1.7;

export type Tone = 'ink' | 'muted' | 'signal';

export interface Look {
  kind: number;
  tone: Tone;
  strength: number;
  /** How much the edges take the colour on. */
  edge: number;
  /** How much it works, from 0 to 1: the light of its tool, and on the floor. */
  work: number;
  /** How bright each step of the cycle is. */
  readonly steps: Float64Array;
  /** When it was first seen broken down, in seconds of the run; `null` if it is not. */
  down: number | null;
  /** When it was last seen so. */
  lastDown: number;
  /** Whether the breakdown sends a ring over the floor. */
  rings: boolean;
}

export const noLook = (): Look => ({
  kind: TOP.plain,
  tone: 'ink',
  strength: 0,
  edge: 0,
  work: 0,
  steps: new Float64Array(LIT_STEPS),
  down: null,
  lastDown: -Infinity,
  rings: false,
});

/** The pattern, the colour and the light of a state. */
function setLight(state: StationState, isSource: boolean, look: Look): void {
  const set = (kind: number, tone: Tone, strength: number, edge: number): void => {
    [look.kind, look.tone, look.strength, look.edge] = [kind, tone, strength, edge];
  };
  switch (state) {
    case 'busy':
    case 'idle':
    case 'starved':
      set(TOP.plain, 'ink', look.work * BRIGHT, look.work * BRIGHT);
      break;
    case 'waiting':
      set(TOP.plain, 'ink', isSource ? 0.35 : 0, isSource ? 0.35 : 0);
      break;
    case 'down':
      set(TOP.crossed, 'signal', 1, 1);
      break;
    case 'blocked':
      if (isSource) set(TOP.plain, 'ink', 0, 0);
      else set(TOP.hatched, 'muted', 0.55, 1);
      break;
    case 'held':
      set(TOP.plain, 'muted', 0.55, 1);
      break;
    case 'unattended':
      set(TOP.framed, 'ink', 0.7, 1);
      break;
    case 'unequipped':
      set(TOP.slatted, 'ink', 0.7, 1);
      break;
    case 'setup':
      set(TOP.dotted, 'muted', 0.55, 1);
      break;
    case 'stopped':
      set(TOP.dotted, 'muted', 0.22, 0);
      break;
    case 'off':
      set(TOP.plain, 'ink', 0, 0);
      break;
  }
}

/** The state that is seen at a moment of a run that plays: the one it is in, unless they change too fast to follow. */
export function seenState<S extends string>(track: StateTrack<S>, now: number, speed: number, from: number): S {
  const start = Math.max(from, now - BACK * speed);
  const shows = now - (speed >= FAST ? 2 * STEP : STEP) * speed;
  const last = stateIndex(track, now);
  const spent = new Map<S, number>();
  let changes = 0;
  for (let k = last, end = now; k >= 0 && end > start; k--) {
    const state = track.state[k]!;
    if (state === 'down' && end > shows) return state;
    const at = k === 0 ? start : Math.max(start, track.at[k]!);
    spent.set(state, (spent.get(state) ?? 0) + end - at);
    if (k > 0 && track.at[k]! > start && track.state[k - 1] !== state) changes++;
    end = at;
  }
  let seen = track.state[last]!;
  if (changes > FEW) for (const [state, time] of spent) if (time > spent.get(seen)!) seen = state;
  return seen;
}

/** How many units are in work, as a number of lit steps. */
function inWork({ capacity }: Part, { cycles: { start, end } }: ComponentTrack, time: number): number {
  let count = 0;
  for (let i = lastAt(start, time), looked = 0; i >= 0 && looked < capacity * 2; i--, looked++)
    if (end[i]! > time) count++;
  return (count / capacity) * stepsOf(capacity);
}

/** With room for one unit the steps show how far its cycle is, otherwise how many units are in work. */
export const stepsOf = (capacity: number): number => (capacity > 1 ? Math.min(LIT_STEPS, capacity) : LIT_STEPS);

/** How bright each step will be on average around the next choice, from what is known now. */
function setSteps(
  part: Part,
  tracks: Tracks,
  track: ComponentTrack,
  now: number,
  speed: number,
  works: Works,
  into: Look,
) {
  const { steps } = into;
  if (part.capacity > 1) {
    const lit = inWork(part, track, now);
    for (let i = 0; i < LIT_STEPS; i++) steps[i] = i < lit ? 1 : 0;
    return;
  }
  const cycle = openCycle(track, now);
  const far = cycle < 0 ? 0 : cycleProgress(tracks, track, cycle, now);
  const goes = cycle >= 0 && track.station!.working[stateIndex(track.station!, now)]!;
  const lasts = goes ? track.cycles.work[cycle]! / speed : Infinity;
  const by = follows(Math.min(works.often, lasts));
  for (let i = 0; i < LIT_STEPS; i++) {
    const begins = i / LIT_STEPS;
    const even = (works.even / BRIGHT) * (1 - begins);
    let will = far > begins ? 1 : 0;
    if (by > 0 && lasts < Infinity) {
      // What comes after the end is taken to be the same once more.
      const lit = (at: number): number => Math.floor(at) * (1 - begins) + Math.max(0, (at % 1) - begins);
      const [a, b] = [far + (0.5 * STEP) / lasts, far + (1.5 * STEP) / lasts];
      will = (lit(b) - lit(a)) / (b - a);
    }
    steps[i] = even + by * (will - even);
  }
}

/** The look at exactly this moment, for a paused view. */
export function exactLook(part: Part, tracks: Tracks, track: ComponentTrack, time: number, into: Look): void {
  const station = track.station;
  const state = station?.state[stateIndex(station, time)] ?? 'off';
  into.work = state === 'busy' ? 1 : 0;
  into.down = null;
  into.rings = false;
  setLight(state, part.type === 'Source', into);
  if (state === 'down') into.down = time;
  const cycle = part.capacity > 1 || station === null ? -1 : openCycle(track, time);
  const lit =
    part.capacity > 1
      ? inWork(part, track, time)
      : cycle < 0
        ? 0
        : cycleProgress(tracks, track, cycle, time) * LIT_STEPS;
  for (let i = 0; i < LIT_STEPS; i++) into.steps[i] = i < lit ? 1 : 0;
}

/** The looks of a picture's stations while a run plays. */
export class Looks {
  readonly #steps = new Steps(noLook);

  /** Fills `into` with the look at `time`, the steps of the cycle only if they are `near`. `calm`: nothing beats. */
  at(
    part: Part,
    tracks: Tracks,
    track: ComponentTrack,
    { time, speed, calm }: { time: number; speed: number; calm: boolean },
    into: Look,
    near = true,
  ): void {
    const { kept, way } = this.#steps.at(part.index, time, speed, shiftOf(part.index), (at, look, before) => {
      choose(part, tracks, track, Math.max(at, tracks.from), speed, look, before);
    });
    const { over, next } = kept;
    const goes = over.kind === next.kind && over.tone === next.tone;
    const from = goes ? over : next;
    into.kind = next.kind;
    into.tone = next.tone;
    into.strength = from.strength + (next.strength - from.strength) * way;
    into.edge = from.edge + (next.edge - from.edge) * way;
    const works = (over.down === null) === (next.down === null) ? over.work : next.work;
    into.work = works + (next.work - works) * way;
    for (let i = 0; near && i < LIT_STEPS; i++) {
      const a = over.steps[i]!;
      into.steps[i] = a + (next.steps[i]! - a) * way;
    }
    into.down = next.down;
    into.rings = next.rings && (time - next.down!) / speed < RING;
    if (next.down === null || calm) return;
    // It begins at its brightest, so that it does not go up twice at the start.
    const beat = beatAt((time - next.down) / speed);
    into.strength *= beat;
    into.edge *= 0.55 + 0.45 * beat;
  }
}

/** How bright what is broken down is, so many seconds of watching after it was first seen so. */
export const beatAt = (since: number): number => 0.72 + 0.28 * Math.cos((since / BEAT) * 2 * Math.PI);

/** Not all components choose in the same picture. */
export const shiftOf = (index: number): number => (index * 0.618) % 1;

function choose(
  part: Part,
  tracks: Tracks,
  track: ComponentTrack,
  now: number,
  speed: number,
  into: Look,
  before: Look | null,
): void {
  const { station } = track;
  if (station === null) return;
  const works = worksAt(track, station, now, speed, tracks.from);
  into.work = (works.even + follows(works.often) * ((works.busy ? BRIGHT : 0) - works.even)) / BRIGHT;
  const state = seenState(station, now, speed, tracks.from);
  setLight(state, part.type === 'Source', into);
  const lastDown = before?.lastDown ?? -Infinity;
  if (state === 'down') {
    // What has long been broken when a person comes there, by a jump, does not begin to be so.
    const began = station.since[stateIndex(station, now)]!;
    const isNew = now - began < 2 * STEP * speed;
    into.down = before?.down ?? (isNew ? now : began);
    into.rings = before?.down == null ? isNew && now - lastDown > RING * speed : before.rings;
    into.lastDown = now;
  } else [into.down, into.rings, into.lastDown] = [null, false, lastDown];
  setSteps(part, tracks, track, now, speed, works, into);
}
