// The lit parts of a shape over whole runs. People can be harmed by light that flashes more than three times in a second.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'vitest';
import { parse } from 'yaml';
import { Glow, GROWN, lightsAt, noLights, WORK } from '../src/glow.ts';
import type { Motion } from '../src/motion.ts';

import { Shapes } from '../src/shapes.ts';
import type { ShapesFile, StationShape } from '../src/shapes.ts';
import { box } from './models.ts';
import { played } from './played.ts';
import type { Played } from './played.ts';

const slide = [0, 0, 1] as const;
const shapeOf = (motions: readonly Motion[]): StationShape => {
  const moves = motions.map((_, i) => i).slice(0, 8);
  const parts = [{ solids: [box(1, 1, 1)], tone: 0, lit: true as const, moves }];
  const file: Omit<ShapesFile, 'file' | 'errors'> = {
    shapes: { it: { size: [2, 2, 2], work: [0, 0, 1], motions, parts } },
    stations: { it: 'it' },
    units: {},
  };
  return new Shapes(file).station({ id: 'it', type: 'Machine' })!;
};
const steps = (...pairs: (readonly number[])[]): Motion => ({ slide, steps: pairs.flat() });
const course = (name: 'swing' | 'hold' | 'round'): Motion => ({ slide, course: name });
/** So many flashes one after the other, in the first so much of the cycle. */
const flashes = (count: number, within: number): Motion =>
  steps(...Array.from({ length: 2 * count + 1 }, (_, i) => [(i / (2 * count)) * within, i % 2]));

const INVENTED: readonly Motion[] = [
  course('swing'),
  course('hold'),
  course('round'),
  steps([0, 0], [0.05, 1], [0.2, 0]),
  flashes(1, 0.1),
  flashes(2, 0.4),
  flashes(3, 0.3),
  flashes(7, 0.9),
];

interface File {
  shapes: Record<string, { motions?: Record<string, { course?: 'swing'; steps?: number[][] }> }>;
}
/** How the machines of the toaster line move: that is what people try. */
const toasters = parse(
  readFileSync(new URL('../../benchmarks/try-it/toasters/toaster-line.shapes.yaml', import.meta.url), 'utf8'),
) as File;
const TOASTERS = Object.values(toasters.shapes).flatMap(({ motions = {} }) =>
  Object.values(motions).map((motion) => (motion.steps ? steps(...motion.steps) : course(motion.course ?? 'swing'))),
);

/** Eight motions at a time, with which a lit part grows as well. */
const shapes = (motions: readonly Motion[]): StationShape[] =>
  Array.from({ length: Math.ceil(motions.length / 8) }, (_, i) =>
    shapeOf(
      motions.slice(i * 8, i * 8 + 8).map((motion) => {
        const { slide: _slide, ...way } = motion as Extract<Motion, { slide: unknown }>;
        return { grow: 0, around: [0, 0, 0], ...way };
      }),
    ),
  );

/** How often a light goes up by a tenth at least in any one second of watching, at so many pictures a second. */
function mostRises(light: readonly number[], pictures: number): number {
  const rises: number[] = [];
  let low = Infinity;
  let high = -Infinity;
  let up = false;
  light.forEach((now, i) => {
    if (up) {
      high = Math.max(high, now);
      if (now <= high - 0.1) [up, low] = [false, now];
    } else {
      low = Math.min(low, now);
      if (now >= low + 0.1) {
        rises.push(i);
        [up, high] = [true, now];
      }
    }
  });
  return Math.max(0, ...rises.map((first, i) => rises.slice(i).filter((at) => at < first + pictures).length));
}

test('the counting finds more than three in a second where a light just follows the work', () => {
  const [shape] = shapes(INVENTED) as [StationShape];
  const { track } = played({ capacity: 1, cycle: 'fixed', mean: 20, gap: 0, seed: 1 });
  const light = noLights();
  const seen = Array.from({ length: 600 }, (_, i) => {
    lightsAt(track, shape, i, false, light);
    return [...light];
  });
  const most = (m: number): number =>
    mostRises(
      seen.map((lights) => lights[m]!),
      60,
    );
  assert.deepEqual([most(0), most(WORK)], [3, 0]);
  assert.ok(most(7) > 3 && most(GROWN + 7) > 3);
});

const RUNS: readonly Omit<Played, 'seed'>[] = [
  { capacity: 1, cycle: 'fixed', mean: 20, gap: 0 },
  { capacity: 1, cycle: 'fixed', mean: 20, gap: 5 },
  { capacity: 1, cycle: 'in turn', mean: 20, gap: 0 },
  { capacity: 1, cycle: 'exponential', mean: 20, gap: 0 },
  { capacity: 1, cycle: 'exponential', mean: 20, gap: 20, fails: 200 },
  { capacity: 2, cycle: 'uniform', mean: 20, gap: 0 },
  { capacity: 4, cycle: 'exponential', mean: 20, gap: 0 },
  { capacity: 4, cycle: 'exponential', mean: 20, gap: 5, fails: 100 },
  { capacity: 1, cycle: 'uniform', mean: 2, gap: 1 },
  { capacity: 3, cycle: 'uniform', mean: 28_800, gap: 0 },
];

// The speeds of the page, and two between them.
for (const speed of [1, 5, 10, 25, 60, 600, 3600])
  test(`in whole runs at ${String(speed)} times the speed, no light goes up more than three times in a second`, () => {
    const pictures = 60;
    for (const [nth, run] of RUNS.entries())
      for (const shape of [...shapes(INVENTED), ...shapes(TOASTERS)]) {
        const { track, end } = played({ ...run, seed: nth + 1 });
        const glow = new Glow();
        const light = noLights();
        // At most three minutes of watching, begun somewhere between two values.
        const count = Math.min((end / speed) * pictures, 180 * pictures);
        const seen = Array.from(light, () => [] as number[]);
        for (let i = 0; i < count; i++) {
          glow.at(0, track, shape, { time: (i / pictures + 0.1) * speed, speed, calm: false }, 0, light);
          light.forEach((now, m) => seen[m]!.push(now));
        }
        for (const [m, lights] of seen.entries()) {
          assert.ok(lights.every((now) => now >= 0 && now <= 1));
          const most = mostRises(lights, pictures);
          assert.ok(most <= 3, `${String(most)} times: ${JSON.stringify([run, shape.motions[m % GROWN]?.motion])}`);
        }
      }
  });

test('a light that has the time follows its motion, and one that has not shines as it does on average', () => {
  const [shape] = shapes(INVENTED) as [StationShape];
  const { track } = played({ capacity: 1, cycle: 'fixed', mean: 20, gap: 0, seed: 1 });
  const [exact, shown] = [noLights(), noLights()];
  const glow = new Glow();
  for (let time = 20; time < 100; time += 1 / 60) {
    glow.at(0, track, shape, { time, speed: 1, calm: false }, 0, shown);
    lightsAt(track, shape, time, false, exact);
    for (const m of [0, WORK, GROWN]) assert.ok(Math.abs(shown[m]! - exact[m]!) < 0.05);
  }
  // Three cycles of 20 s in a second.
  for (let time = 300; time < 900; time += 1) {
    glow.at(0, track, shape, { time, speed: 60, calm: false }, 0, shown);
    shape.motions.forEach(({ mean }, m) => {
      assert.ok(Math.abs(shown[m]! - 0.95 * mean) < 1e-6 && Math.abs(shown[GROWN + m]! - mean) < 1e-6);
    });
  }
});

test('a station that begins anew several times a second does not flicker', () => {
  const [shape] = shapes(INVENTED) as [StationShape];
  const { track } = played({ capacity: 1, cycle: 'fixed', mean: 20, gap: 5, seed: 1 });
  const glow = new Glow();
  const light = noLights();
  const seen: number[] = [];
  for (let time = 120; time < 1800; time += 1) {
    glow.at(0, track, shape, { time, speed: 60, calm: false }, 0, light);
    seen.push(light[WORK]!);
  }
  assert.ok(Math.min(...seen) > 0.5);
});

test('a jump finds the light that playing shows', () => {
  const [shape] = shapes(INVENTED) as [StationShape];
  const { track, end } = played({ capacity: 4, cycle: 'exponential', mean: 20, gap: 5, fails: 100, seed: 3 });
  const [shown, found] = [noLights(), noLights()];
  for (const speed of [1, 10, 60]) {
    const glow = new Glow();
    for (let i = 0; i * speed < end * 60; i++) {
      const at = { time: (i * speed) / 60, speed, calm: false };
      glow.at(0, track, shape, at, 0, shown);
      if (i % 97 !== 0) continue;
      new Glow().at(0, track, shape, at, 0, found);
      assert.deepEqual(found, shown);
    }
  }
});
