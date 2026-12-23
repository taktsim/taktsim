// How far out a motion is, and when what shines with it may flash.
import assert from 'node:assert/strict';
import { test } from 'vitest';
import { calmFrom, meanOut, outAt } from '../src/motion.ts';
import type { Course, Motion } from '../src/motion.ts';
import type { ComponentTrack, Tracks } from '../src/run.ts';
import { progressAtLast } from '../src/tracks.ts';

const course = (name: Course): Motion => ({ course: name, slide: [0, 0, 1] });
const steps = (...pairs: (readonly [number, number])[]): Motion => ({ steps: pairs.flat(), slide: [0, 0, 1] });
const near = (a: number, b: number): void => {
  assert.ok(Math.abs(a - b) < 1e-3, `${String(a)} is not ${String(b)}`);
};

test('a motion is as far out as the program works out to check it', () => {
  // The numbers of `a_motion_glides_from_step_to_step` in taktsim-run.
  const at = (motion: Motion): number[] =>
    [0, 0.1, 0.25, 0.5, 0.9, 1].map((share) => Math.round(outAt(motion, share) * 1e4) / 1e4);
  assert.deepEqual(at(course('swing')), [0, 0.0955, 0.5, 1, 0.0955, 0]);
  assert.deepEqual(at(course('hold')), [0, 0.5, 1, 1, 0.5, 0]);
  assert.deepEqual(at(course('round')), [0, 0.1, 0.25, 0.5, 0.9, 1]);
  assert.deepEqual(at(steps([0.2, 1], [0.3, 0], [0.8, 0.5])), [1, 1, 0.5, 0.176, 0.5, 0.5]);
});

test('over a whole cycle it is as far out as on average', () => {
  for (const motion of [
    course('swing'),
    course('hold'),
    course('round'),
    steps([0.2, 1], [0.3, 0], [0.8, 0.5]),
    steps([0, 0], [1, 1]),
  ]) {
    const all = Array.from({ length: 2000 }, (_, i) => outAt(motion, (i + 0.5) / 2000));
    near(meanOut(motion), all.reduce((sum, out) => sum + out, 0) / 2000);
  }
});

test('a light that follows it needs a cycle so long that it flashes three times a second at most', () => {
  for (const name of ['swing', 'hold', 'round'] as const) near(calmFrom(course(name)), 1 / 3);
  // One flash, with a pause in its rise; and one that begins before the cycle does.
  near(calmFrom(steps([0.5, 0], [0.55, 0.5], [0.6, 0.5], [0.65, 1], [0.9, 0])), 1 / 3);
  near(calmFrom(steps([0, 0.5], [0.1, 1], [0.5, 0], [1, 0.5])), 1 / 3);
  // Two flashes: from the first to the fourth is a cycle and a half.
  near(calmFrom(steps([0, 0], [0.1, 1], [0.4, 0], [0.5, 0], [0.6, 1], [0.9, 0])), 1 / 1.5);
  // Four in a row: they are over in the first third.
  const quick = [0, 0.1, 0.2, 0.3].flatMap((from) => [[from, 0] as const, [from + 0.05, 1] as const]);
  near(calmFrom(steps(...quick, [0.4, 0])), 1 / 0.3);
  // What never changes never flashes.
  assert.equal(calmFrom(steps([0, 1], [1, 1])), 0);
});

test('with several units in work, a part goes its whole way from one that is ready to the next', () => {
  // Each takes 20 s, and one begins every 10 s.
  const start = [0, 10, 20, 30];
  const cycles = {
    unit: start,
    start,
    end: start.map((from) => from + 20),
    work: start.map(() => 20),
    done: start.map(() => 0),
  };
  const station = { at: [0], state: ['busy'], working: [true] };
  const track = { cycles, station } as unknown as ComponentTrack;
  const tracks = { from: 0 } as Tracks;
  assert.equal(progressAtLast(tracks, track, 0, 15), 0);
  // The first is ready at 20 s, when the second is half done.
  near(progressAtLast(tracks, track, 1, 20), 0.5);
  near(progressAtLast(tracks, track, 1, 29.9), 0.5);
  near(progressAtLast(tracks, track, 2, 30), 0.5);
  // One that began after the last was ready goes its whole way.
  near(progressAtLast(tracks, { ...track, cycles: { ...cycles, end: [5, 30, 40, 50] } }, 1, 15), 0);
});
