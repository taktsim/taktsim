import assert from 'node:assert/strict';
import { test } from 'vitest';
import { Measure, spread } from '../src/measure.ts';
import { Quality, steps } from '../src/quality.ts';
import type { Step } from '../src/quality.ts';

const ALL = steps(2, true);

/** A machine that draws for some seconds: how long it needs for a picture at a step, on a screen of so many hertz. */
function draw(quality: Quality, seconds: number, chip: (step: Step) => number, told = true, hertz = 60): string[] {
  const taken: string[] = [];
  const turn = 1000 / hertz;
  for (let time = 0; time < seconds * 1000;) {
    const needs = chip(quality.step);
    const passed = Math.ceil(needs / turn) * turn;
    time += passed;
    if (quality.drawn({ passed, chip: told ? needs : null })) taken.push(name(quality.step));
  }
  return taken;
}
const name = ({ ratio, halo }: Step): string => `${String(ratio)}${halo ? ' halo' : ''}`;
/** A chip whose time goes with the pixels. */
const pixels =
  (full: number) =>
  ({ ratio, halo }: Step): number =>
    full * (ratio / 2) ** 2 * (halo ? 1 : 0.6);

test('what a screen has to choose from', () => {
  assert.deepEqual(ALL.map(name), ['2 halo', '2', '1.5', '1.25', '1']);
  assert.deepEqual(steps(3, false).map(name), ['2', '1.5', '1.25', '1']);
  assert.deepEqual(steps(1, true).map(name), ['1 halo', '1']);
  assert.deepEqual(steps(1, false).map(name), ['1']);
  assert.deepEqual(steps(1.1, false).map(name), ['1.1', '1']);
});

test('a quick machine draws its best', () => {
  assert.deepEqual(draw(new Quality(ALL), 60, pixels(6)), []);
  assert.deepEqual(draw(new Quality(ALL), 60, pixels(6), false), []);
});

test('a chip that tells its time is relieved before a picture is late, and stays there', () => {
  const quality = new Quality(ALL);
  let late = 0;
  const chip = (step: Step): number => {
    const needs = pixels(14)(step);
    if (needs > 1000 / 60) late++;
    return needs;
  };
  assert.deepEqual(draw(quality, 120, chip), ['2']);
  assert.equal(late, 0);
});

test('a chip that does not tell is relieved after about a second of late pictures', () => {
  const quality = new Quality(ALL);
  assert.deepEqual(draw(quality, 3, pixels(20), false), ['2']);
});

test('pictures that are late for the script do not get worse', () => {
  const quality = new Quality(ALL);
  for (let i = 0; i < 600; i++)
    assert.equal(quality.drawn({ passed: i % 3 === 0 ? 16.7 : 33.3, chip: null, work: 20 }), false);
  // The same without so much work: it is the drawing.
  let pictures = 0;
  while (!quality.drawn({ passed: pictures % 3 === 0 ? 16.7 : 33.3, chip: null, work: 2 })) assert.ok(++pictures < 200);
});

test('a script that fits into a picture does not excuse a chip that does not', () => {
  // Both work at the same time: 9 or 14 ms of script and 20 of a chip that does not tell.
  for (const work of [9, 14]) {
    const quality = new Quality(ALL);
    // Learns what the screen can do, as at the start of a page.
    for (let i = 0; i < 60; i++) quality.drawn({ passed: 16.7, chip: null, work: 1 });
    let time = 0;
    while (!quality.drawn({ passed: 33.3, chip: null, work })) assert.ok((time += 33.3) < 3000);
    assert.equal(name(quality.step), '2');
  }
  // Nor does one that is late itself, if the drawing takes far longer still.
  const quality = new Quality(ALL);
  let time = 0;
  while (!quality.drawn({ passed: 66.7, chip: null, work: 18 })) assert.ok((time += 66.7) < 3000);
});

test('a very slow machine does not wait a minute for it', () => {
  assert.deepEqual(draw(new Quality(ALL), 9, pixels(200), false), ['2', '1.5', '1.25', '1']);
});

test('a better step is tried again when all is well, and less often each time it fails', () => {
  const quality = new Quality(ALL);
  let tries = 0;
  let step = quality.step;
  for (let minute = 0; minute < 10; minute++)
    for (const to of draw(quality, 60, pixels(20), false)) {
      if (to === '2 halo') tries++;
      step = quality.step;
    }
  assert.equal(name(step), '2');
  assert.ok(tries >= 3 && tries <= 5, `${String(tries)} tries`);
  // The load is gone: the best step is found again.
  draw(quality, 1500, pixels(6), false);
  assert.equal(name(quality.step), '2 halo');
});

test('when something else is slow, the picture gets worse only for a moment, and less often each time', () => {
  const quality = new Quality(ALL);
  let worst = 0;
  let time = 0;
  for (let i = 0; time < 600_000; i++) {
    const passed = [32, 64, 48, 32, 80, 48, 64][i % 7]!;
    time += passed;
    quality.drawn({ passed, chip: null });
    if (quality.step.ratio < 2) worst += passed;
  }
  assert.ok(worst < 45_000, `${String(worst)} ms`);
});

test('a slow spell of something else does not switch it off', () => {
  const quality = new Quality(ALL);
  for (let time = 0; time < 15_000; time += 170) quality.drawn({ passed: 160 + (time % 3) * 12, chip: null });
  assert.equal(draw(quality, 60, pixels(40), false).filter((to) => to === '1.5').length, 2);
});

test('a chip that says it has little to do is left alone, however late the pictures are', () => {
  const quality = new Quality(ALL);
  for (let i = 0; i < 2000; i++) assert.equal(quality.drawn({ passed: 30 + (i % 4) * 10, chip: 3 }), false);
});

test('a screen that shows fewer pictures than before is found out', () => {
  // From 120 a second to 60, as on battery, and to a steady 30.
  for (const told of [true, false])
    for (const hertz of [60, 30]) {
      const quality = new Quality(ALL);
      draw(quality, 5, () => 3, true, 120);
      draw(quality, 40, () => 3, told, hertz);
      assert.deepEqual([name(quality.step), draw(quality, 600, () => 3, told, hertz)], ['2 halo', []]);
    }
});

test('one long gap says nothing, but several in a row are a very slow machine', () => {
  const quality = new Quality(ALL);
  for (let i = 0; i < 300; i++) assert.equal(quality.drawn({ passed: i % 3 === 0 ? 17 : 700, chip: null }), false);
  let pictures = 0;
  while (!quality.drawn({ passed: 700, chip: null })) assert.ok(++pictures < 20);
  assert.equal(name(quality.step), '2');
});

test('single long gaps among slow pictures do not keep a slow machine from its relief', () => {
  for (const pattern of [
    [400, 700],
    [200, 200, 200, 600],
  ]) {
    const quality = new Quality(ALL);
    let time = 0;
    for (let i = 0; name(quality.step) === '2 halo'; i++) {
      time += pattern[i % pattern.length]!;
      quality.drawn({ passed: pattern[i % pattern.length]!, chip: null });
      assert.ok(time < 10_000);
    }
  }
});

test('one hiccup changes nothing, nor does what came before a rest', () => {
  const quality = new Quality(ALL);
  for (let i = 0; i < 200; i++) assert.equal(quality.drawn({ passed: i % 50 === 0 ? 90 : 16.7, chip: null }), false);
  quality.rest();
  for (let i = 0; i < 30; i++) assert.equal(quality.drawn({ passed: 40, chip: null }), false);
  quality.rest();
  assert.equal(quality.drawn({ passed: 40, chip: null }), false);
});

test('a screen that shows 120 pictures a second is kept at its rate', () => {
  const quality = new Quality(ALL);
  assert.deepEqual(
    draw(quality, 10, () => 3, true, 120),
    [],
  );
  assert.deepEqual(draw(quality, 5, pixels(9), true, 120), ['2']);
});

test('the numbers of a measurement', () => {
  assert.equal(spread(Array.from({ length: 100 }, (_, i) => i)), '50.0 / 95.0 / 99.0');
  assert.equal(spread([]), '0.0 / 0.0 / 0.0');
  const measure = new Measure();
  for (const [passed, script] of [
    [17, 1],
    [17, 420],
    [900, 2],
    [17, 1],
    [600, 1],
  ] as const)
    measure.add({ passed, script, chip: null });
  const work = { calls: 1, boxes: 1, bytes: 1, pixels: [1] };
  assert.deepEqual(measure.lines(work, ALL[0]!, { width: 1, height: 1 }).slice(0, 2), [
    '3 pictures, ms: p50 / p95 / p99',
    '2 gaps over 500 ms, longest 900, script 420.0',
  ]);
});
