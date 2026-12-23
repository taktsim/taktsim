// How strongly the lit parts of a shape shine, and how large those are that grow (ADR-0066 §4). While a run plays, a light
// may not flash more often than people can bear: at most three times in any second, the limit of WCAG 2.2 (2.3.1).
// Whatever a file and a run ask for, that holds by how the light is made. It has a value every quarter of a second of
// watching, and between two it goes evenly from one to the other. In no second does it so turn up more than three times,
// whatever the values are.
import { outAt } from './motion.ts';
import type { ComponentTrack } from './run.ts';
import { MOTIONS } from './shapes.ts';
import type { StationShape } from './shapes.ts';
import { lastAt, stateIndex } from './tracks.ts';

/** Seconds of watching between two values. */
const STEP = 0.25;
/** So many seconds of watching a value looks back, for how much and how steadily the station works. */
const BACK = 1;
/** A light follows its motion or its station where it flashes once in so many seconds, and shines evenly from the second. */
const FOLLOWS = 1;
const EVEN = 0.5;
/** How often what a light will be until the next value is looked at. */
const LOOKS = 4;
/** What works is not quite as bright as it could be, like a plate. */
const BRIGHT = 0.95;

/** The light that lit parts have which follow no motion: it stands behind those of the motions. */
export const WORK = MOTIONS;
/** From here on it is how far out each motion is that lets lit parts grow. */
export const GROWN = MOTIONS + 1;

export type Lights = Float64Array;
export const noLights = (): Lights => new Float64Array(GROWN + MOTIONS);

/** Nothing shines, and what grows is as large as where a cycle begins. */
export function dark({ motions }: StationShape, into: Lights): void {
  into.fill(0);
  motions.forEach(({ motion }, m) => {
    into[GROWN + m] = outAt(motion, 0);
  });
}

interface Kept {
  speed: number;
  step: number;
  /** The values at the step that is over and at the next one. */
  over: Lights;
  next: Lights;
}

/** The light of each motion of a shape, of parts without one, and what grows, as the station is at `time`; `calm` as below. */
export function lightsAt(track: ComponentTrack, shape: StationShape, time: number, calm: boolean, into: Lights): void {
  dark(shape, into);
  const { beats, station } = track;
  if (beats === null || station === null) return;
  const i = Math.max(0, lastAt(beats.at, time));
  const light = station.state[stateIndex(station, time)] === 'busy' ? BRIGHT : 0;
  into[WORK] = light;
  const far = Math.max(0, Math.min(1, beats.far[i]! + beats.rate[i]! * (time - beats.at[i]!)));
  shape.motions.forEach(({ motion, mean }, m) => {
    into[m] = light * (calm ? mean : outAt(motion, far));
    into[GROWN + m] = outAt(motion, calm ? 0 : far);
  });
}

/** The light of a picture's stations while a run plays. */
export class Glow {
  /** By component. A value stays what it was, even if other tracks have taken the place of those it came from. */
  readonly #kept = new Map<number, Kept>();

  /** Fills `into` with the light at `time`. `calm`: nothing moves, so that nothing shines with a motion either. */
  at(
    index: number,
    track: ComponentTrack,
    shape: StationShape,
    { time, speed, calm }: { time: number; speed: number; calm: boolean },
    from: number,
    into: Lights,
  ): void {
    const place = time / (speed * STEP);
    const step = Math.floor(place);
    let kept = this.#kept.get(index);
    if (kept === undefined) {
      kept = { speed: 0, step: 0, over: noLights(), next: noLights() };
      this.#kept.set(index, kept);
    }
    const value = (at: number, light: Lights): void => {
      choose(track, shape, at * speed * STEP, speed, calm, from, light);
    };
    if (kept.speed !== speed || (kept.step !== step && kept.step !== step - 1)) {
      value(step - 1, kept.over);
      value(step, kept.next);
    } else if (kept.step === step - 1) {
      [kept.over, kept.next] = [kept.next, kept.over];
      value(step, kept.next);
    }
    kept.speed = speed;
    kept.step = step;
    for (let i = 0; i < into.length; i++) into[i] = kept.over[i]! + (kept.next[i]! - kept.over[i]!) * (place - step);
  }
}

/**
 * The value that is chosen at `time` for the next step, from what is known then: how far the station will be if it goes
 * on as it does, or how much it worked if that goes too fast to follow.
 */
function choose(
  track: ComponentTrack,
  shape: StationShape,
  time: number,
  speed: number,
  calm: boolean,
  from: number,
  into: Lights,
): void {
  dark(shape, into);
  const { beats, station, before } = track;
  if (beats === null || station === null || time < 0) return;
  const now = Math.max(time, from);
  const start = Math.max(from, now - BACK * speed);
  let works = 0;
  let begun = 0;
  for (let k = stateIndex(station, now), end = now; k >= 0 && end > start; k--) {
    const at = k === 0 ? start : Math.max(start, station.at[k]!);
    if (station.state[k] === 'busy') {
      works += end - at;
      if (station.at[k]! > start && station.since[k] === station.at[k]) begun++;
    }
    end = at;
  }
  // What lies before the tracks counts as so far on average; before the run nothing was. That is all a jump knows of it
  // at 600 times the speed or more, so that its light can differ from that in play for a second and a half.
  const seen = now - start;
  const unseen = Math.min(start, BACK * speed - seen);
  if (unseen > 0) works += (unseen * before.busy) / start;
  const often = begun > 0 ? (BACK * seen) / (begun * (seen + unseen)) : Infinity;
  const follows = (every: number): number => Math.max(0, Math.min(1, (every - EVEN) / (FOLLOWS - EVEN)));
  const busy = station.state[stateIndex(station, now)] === 'busy';
  const even = BRIGHT * Math.min(1, works / (BACK * speed));
  into[WORK] = even + follows(often) * ((busy ? BRIGHT : 0) - even);
  const i = Math.max(0, lastAt(beats.at, now));
  const [far, rate] = [Math.max(0, beats.far[i]! + beats.rate[i]! * (now - beats.at[i]!)), beats.rate[i]!];
  const lasts = beats.far[i]! < 0 ? Infinity : beats.lasts[i]! / speed;
  shape.motions.forEach(({ motion, mean, rises, shines }, m) => {
    const by = calm ? 0 : follows(Math.min(often, rate > 0 ? lasts / Math.max(1, rises) : Infinity));
    let will = 0;
    if (by > 0 && (busy || shines))
      for (let look = 0; look < LOOKS; look++) {
        // Around the next step; what comes after the end is taken to be the same once more.
        const there = far + rate * speed * STEP * (0.5 + (look + 0.5) / LOOKS);
        will += outAt(motion, there > 1 ? there % 1 : there) / LOOKS;
      }
    into[m] = even * mean + by * ((busy ? BRIGHT * will : 0) - even * mean);
    if (shines) into[GROWN + m] = calm ? outAt(motion, 0) : mean + by * (will - mean);
  });
}
