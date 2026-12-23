import assert from 'node:assert/strict';
import { test } from 'node:test';
import { makeBatches } from '../src/batch.ts';
import { project, toPixels, unproject, zoomAt } from '../src/camera.ts';
import { clock, duration, parameter, percent } from '../src/format.ts';
import { layOut } from '../src/layout.ts';
import { SceneBuilder } from '../src/scene.ts';
import { THEMES } from '../src/theme.ts';
import { referenceModels } from './models.ts';

const near = (a: number, b: number): void => {
  assert.ok(Math.abs(a - b) < 1e-6, `${String(a)} is not ${String(b)}`);
};

test('a point of the floor is found again from the picture', () => {
  const [x, z] = unproject(...project(3, -7));
  near(x, 3);
  near(z, -7);
});

test('zooming keeps the point under the pointer', () => {
  const size = { width: 800, height: 500 };
  const camera = { x: 4, z: 2, zoom: 20 };
  const before = toPixels(camera, size, 9, 1);
  zoomAt(camera, size, before[0], before[1], 1.7);
  near(camera.zoom, 34);
  const after = toPixels(camera, size, 9, 1);
  near(after[0], before[0]);
  near(after[1], before[1]);
});

test('times and parameters are written for people', () => {
  assert.deepEqual([0, 3725, 90000].map(clock), ['00:00:00', '01:02:05', '1d 01:00:00']);
  assert.deepEqual([45, 200, 1800, 28800, 7500, 700000].map(duration), [
    '45 s',
    '3 min 20 s',
    '30 min',
    '8 h',
    '2 h 5 min',
    '8 d 2 h',
  ]);
  assert.deepEqual([0, 0.001, 0.256].map(percent), ['0 %', '<1 %', '26 %']);
  assert.equal(parameter({ dist: 'exponential', mean: '5h' }), '5h on average');
  assert.equal(parameter({ per_variant: '30s' }), '30s');
});

for (const [name, model] of referenceModels)
  test(`${name}: the line stands before its run has arrived, and fits into its arrays`, () => {
    const batches = makeBatches(model.parts.length);
    new SceneBuilder(model, layOut(model), batches).build(null, {
      time: 0,
      now: 1e6,
      speed: 60,
      paused: true,
      theme: THEMES.dark,
      calm: false,
      camera: { x: 0, z: 0, zoom: 1 },
      size: { width: 4000, height: 4000 },
      born: model.parts.map(() => 0),
    });
    assert.ok(batches.boxes.count > model.parts.length);
    assert.ok(batches.boxes.count < batches.boxes.most);
  });
