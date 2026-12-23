// How far out a motion is, and how often what shines with it goes up.
import assert from 'node:assert/strict';
import { test } from 'vitest';
import { meanOut, outAt, risesOf } from '../src/motion.ts';
import type { Course, Motion } from '../src/motion.ts';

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

test('a light that follows it goes up as often as it turns outwards in a cycle', () => {
  for (const name of ['swing', 'hold', 'round'] as const) assert.equal(risesOf(course(name)), 1);
  // Once, with a pause in its rise; once from before the cycle began; twice; and never.
  assert.equal(risesOf(steps([0.5, 0], [0.55, 0.5], [0.6, 0.5], [0.65, 1], [0.9, 0])), 1);
  assert.equal(risesOf(steps([0, 0.5], [0.1, 1], [0.5, 0], [1, 0.5])), 1);
  assert.equal(risesOf(steps([0, 0], [0.1, 1], [0.4, 0], [0.5, 0], [0.6, 1], [0.9, 0])), 2);
  assert.equal(risesOf(steps([0, 1], [1, 1])), 0);
  // What ends elsewhere than it began is back at once.
  assert.equal(risesOf(steps([0, 0], [1, 1])), 1);
  assert.equal(risesOf(steps([0, 1], [1, 0])), 1);
});
