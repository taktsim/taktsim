// What moves in a shape of a person's own (ADR-0066): how far out each of its motions is in the course of a cycle, and
// whether what shines with it may flash. The program works out the same to check that nothing leaves its station
// (`taktsim-run/src/shapes/motion.rs`).

/** To the right, to the front and up: from the middle of the station on the floor, or of a unit's underside. */
export type Three = readonly [right: number, front: number, up: number];

/** Out and back; out, staying there, and back; or steadily to the end. */
export type Course = 'swing' | 'hold' | 'round';

/** When: a course, or steps, each a share of the cycle and how far out it is then, one after the other. */
export type Motion = ({ readonly course: Course } | { readonly steps: readonly number[] }) &
  (
    | { readonly slide: Three }
    | { readonly axis: 'right' | 'front' | 'up'; readonly around: Three; readonly degrees: number }
    /** From this share of its size to all of it. */
    | { readonly grow: number; readonly around: Three }
  );

/** Slowly off, and slowly to the end. */
export const ease = (x: number): number => (x <= 0 ? 0 : x >= 1 ? 1 : x * x * (3 - 2 * x));

/** How far out a motion is at a part of the cycle: from 0, where its parts are described, to 1. */
export function outAt(motion: Motion, progress: number): number {
  if ('course' in motion) {
    if (motion.course === 'swing') return (1 - Math.cos(progress * 2 * Math.PI)) / 2;
    return motion.course === 'hold' ? ease(Math.min(progress, 1 - progress) * 5) : progress;
  }
  const { steps } = motion;
  let next = 0;
  while (next < steps.length && steps[next]! <= progress) next += 2;
  if (next === 0) return steps[1]!;
  const [when, out] = [steps[next - 2]!, steps[next - 1]!];
  if (next === steps.length) return out;
  return out + (steps[next + 1]! - out) * ease((progress - when) / (steps[next]! - when));
}

/** How far out a motion is over a whole cycle, as in a long exposure. */
export function meanOut(motion: Motion): number {
  if ('course' in motion) return motion.course === 'hold' ? 0.8 : 0.5;
  const { steps } = motion;
  // Up to the first step it is where that is, and from the last one on where that is.
  let mean = steps[0]! * steps[1]! + (1 - steps.at(-2)!) * steps.at(-1)!;
  for (let i = 0; i + 2 < steps.length; i += 2)
    mean += ((steps[i + 2]! - steps[i]!) * (steps[i + 1]! + steps[i + 3]!)) / 2;
  return mean;
}

/** More flashes than so many in a second can harm people (WCAG 2.2, 2.3.1). */
const FLASHES = 3;

/**
 * How many seconds of watching a cycle has to last, so that a light which follows the motion does not flash more often
 * than people can bear.
 */
export function calmFrom(motion: Motion): number {
  const rises = 'course' in motion ? [0] : risesOf(motion.steps);
  if (rises.length === 0) return 0;
  // From each rise to the third one after it, across the end of the cycle.
  const spans = rises.map((from, i) => {
    const to = i + FLASHES;
    return rises[to % rises.length]! + Math.floor(to / rises.length) - from;
  });
  return 1 / Math.min(...spans);
}

/** The shares of the cycle at which the light begins to rise again after it fell. */
function risesOf(steps: readonly number[]): number[] {
  const changes: [when: number, by: number][] = [];
  for (let i = 0; i + 2 < steps.length; i += 2) changes.push([steps[i]!, steps[i + 3]! - steps[i + 1]!]);
  // At the end of the cycle it is at once where the next one begins.
  changes.push([1, steps[1]! - steps.at(-1)!]);
  const all = changes.filter(([, by]) => by !== 0);
  return all.flatMap(([when, by], i) => (by > 0 && all.at(i - 1)![1] < 0 ? [when] : []));
}
