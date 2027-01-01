import assert from 'node:assert/strict';
import { test } from 'vitest';
import { makeBatches } from '../src/batch.ts';
import { project, toPixels, unproject, zoomAt } from '../src/camera.ts';
import { clock, duration, parameter, parameters, percent, who } from '../src/format.ts';
import { layOut } from '../src/layout.ts';
import { SceneBuilder } from '../src/scene.ts';
import { THEMES } from '../src/theme.ts';
import type { Frame } from '../src/scene.ts';
import type { ComponentTrack, Tracks, Visits } from '../src/run.ts';
import { noTime } from '../src/tracks.ts';
import { german } from '../src/words.de.ts';
import { english } from '../src/words.ts';
import { read, referenceModels } from './models.ts';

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
    '45\u00a0s',
    '3\u00a0min 20\u00a0s',
    '30\u00a0min',
    '8\u00a0h',
    '2\u00a0h 5\u00a0min',
    '8\u00a0d 2\u00a0h',
  ]);
  assert.deepEqual([0, 0.001, 0.256].map(percent), ['0 %', '<1 %', '26 %']);
  assert.equal(parameter({ dist: 'exponential', mean: '5h' }, english), '5h on average');
  assert.equal(parameter({ per_variant: '30s' }, english), '30s');
  assert.equal(parameter({ per_variant: '30s', by: 'fitters' }, english), '30s, by fitters');
  assert.equal(who(['fitters', 'setters'], english), 'fitters or setters');
  assert.equal(who({ people: 2, of: 'fitters' }, english), '2 of fitters');
});

test('what people do in a cycle stands among the parameters, with who does it', () => {
  const machine = {
    cycle_time: '1min',
    cycle_by: ['hands', 'fitters'],
    load: { time: '30s', by: 'hands' },
    unload: { time: { dist: 'exponential', mean: '15s' }, by: { people: 2, of: 'hands' } },
    capacity: '1 part',
  };
  assert.deepEqual(parameters(machine, english, ['capacity']), [
    ['Cycle time', '1min'],
    ['Worked by', 'hands or fitters'],
    ['Loading', '30s, by hands'],
    ['Unloading', '15s on average, by 2 of hands'],
  ]);
  assert.deepEqual(parameters({ inspection_time: '1min', inspect_by: 'hands' }, german), [
    ['Prüfzeit', '1min'],
    ['Geprüft von', 'hands'],
  ]);
});

test('a parameter that the model states per variant has a row for each variant below it', () => {
  const rows = (name: string, id: string): unknown =>
    parameters(referenceModels.get(name)!.byId.get(id)!.document, english).filter(
      ([, , part], i, all) => part !== undefined || all[i + 1]?.[2] !== undefined,
    );
  assert.deepEqual(rows('order_week.yaml', 'fill'), [
    ['Cycle time', '24s ± 2s'],
    ['variant sparkling', '30s ± 3s', 'part'],
  ]);
  assert.deepEqual(rows('worked_by_hand.yaml', 'mill'), [
    ['Cycle time', '3min'],
    ['variant b', '4min', 'part'],
  ]);
  const inspection = {
    inspection_time: '40s',
    inspection_time_by_variant: { b: { dist: 'uniform', min: '30s', max: '60s' } },
    scrap_rate: '2%',
    scrap_rate_by_variant: { a: '1%', b: '3%' },
    rework_rate: '5%',
    rework_rate_by_variant: { b: '0%' },
  };
  assert.deepEqual(parameters(inspection, german), [
    ['Prüfzeit', '40s'],
    ['Variante b', '30s bis 60s', 'part'],
    ['Ausschuss', '2%'],
    ['Variante a', '1%', 'part'],
    ['Variante b', '3%', 'part'],
    ['Nacharbeit', '5%'],
    ['Variante b', '0%', 'part'],
  ]);
  const assembly = { type: 'Assembly', cycle_time: '45s', cycle_time_by_variant: { a: '50s' } };
  assert.deepEqual(parameters(assembly, english), [
    ['Cycle time', '45s'],
    ['variant a', '50s', 'part'],
  ]);
  // A Machine may state a time for every variant and none besides.
  assert.deepEqual(parameters({ cycle_time_by_variant: { a: '1min', b: '2min' } }, english), [
    ['Cycle time', 'per variant'],
    ['variant a', '1min', 'part'],
    ['variant b', '2min', 'part'],
  ]);
});

const FRAME: Omit<Frame, 'born'> = {
  time: 0,
  now: 1e6,
  speed: 60,
  paused: true,
  theme: THEMES.dark,
  calm: false,
  camera: { x: 0, z: 0, zoom: 1 },
  size: { width: 4000, height: 4000 },
};

for (const [name, model] of referenceModels)
  test(`${name}: the line stands before its run has arrived, and fits into its arrays`, () => {
    const batches = makeBatches(model.parts.length);
    new SceneBuilder(model, layOut(model), batches).build(null, {
      ...FRAME,
      born: model.parts.map(() => 0),
    });
    assert.ok(batches.boxes.count > model.parts.length);
    assert.ok(batches.boxes.count < batches.boxes.most);
  });

const component = (visits: Partial<Visits>): ComponentTrack => ({
  station: null,
  line: null,
  calendar: null,
  crew: null,
  gear: null,
  before: noTime(),
  waits: { at: [0], wait: [null] },
  visits: { arrived: [], left: [], leftMax: [], unit: [], from: [], end: [], ...visits },
  cycles: { start: [], work: [], done: [], end: [], unit: [] },
  beats: null,
  deliveredBefore: 0,
  scrappedBefore: 0,
  advances: [],
});

/** The boxes of a width, as [x, height above the floor]. */
const boxesOf = ({ boxes }: ReturnType<typeof makeBatches>, width: number): [number, number][] =>
  Array.from({ length: boxes.count }, (_, i) => i)
    .filter((i) => Math.abs(boxes.sizes![i * 3]! - width) < 1e-6 && boxes.origins[i * 4 + 1]! > 0.09)
    .map((i) => [boxes.origins[i * 4]!, boxes.origins[i * 4 + 1]!]);

test('of thousands that rush through at once some hundred are drawn, and what stays is not lost', () => {
  const model = read(`
materials: [{id: p, unit: parts}, {id: q, unit: parts}]
products: [{id: x, bom: [{material: p, qty: 9 parts}]}]
components:
  - {id: m, type: Machine, cycle_time: 1s, capacity: 2 parts}
  - {id: s, type: Sink}
flow: [[m, s]]
model: {name: x}
`);
  // One long unit, and beside it thousands of another size in the same instant.
  const build = (many: number): ReturnType<typeof makeBatches> => {
    const batches = makeBatches(model.parts.length);
    const rushed = Array.from({ length: many }, () => 10);
    const visits = {
      arrived: [1, ...rushed],
      left: [Infinity, ...rushed],
      leftMax: [Infinity, ...rushed.map(() => Infinity)],
      unit: [0, ...rushed.map(() => 1)],
      from: [-1, ...rushed.map(() => -1)],
      end: [null, ...rushed.map(() => 'moved' as const)],
    };
    const delivered = {
      arrived: rushed,
      left: rushed,
      leftMax: rushed,
      unit: rushed.map(() => 1),
      from: rushed.map(() => 0),
      end: rushed.map(() => 'delivered' as const),
    };
    const tracks: Tracks = {
      from: 0,
      till: 1000,
      components: [component(visits), component(delivered)],
      units: { material: [1, 2], variant: [0, 0], orders: [[], []] },
      passes: new Map(),
    };
    new SceneBuilder(model, layOut(model), batches).build(tracks, { ...FRAME, time: 10.5, born: [0, 0] });
    return batches;
  };
  const [none, some, thousands] = [0, 100, 5000].map(build);
  assert.deepEqual(boxesOf(thousands!, 0.2), boxesOf(none!, 0.2));
  assert.equal(boxesOf(none!, 0.2).length, 1);
  const more = (batches: ReturnType<typeof makeBatches>): number => batches.boxes.count - none!.boxes.count;
  assert.ok(more(some!) >= 100, String(more(some!)));
  assert.ok(more(thousands!) >= 400 && more(thousands!) < 500, String(more(thousands!)));
});

test('in a Buffer the unit that leaves next stands at the exit', () => {
  for (const [discipline, exit] of [
    ['fifo', 0],
    ['lifo', 1],
  ] as const) {
    const model = read(`
materials: [{id: p, unit: parts}, {id: q, unit: parts}]
products: [{id: x, bom: [{material: p, qty: 9 parts}]}]
components:
  - {id: b, type: Buffer, capacity: 3 parts, discipline: ${discipline}}
  - {id: s, type: Sink}
flow: [[b, s]]
model: {name: x}
`);
    // Two units, of materials drawn in different sizes; the second came later.
    const batches = makeBatches(model.parts.length);
    const far = [Infinity, Infinity];
    const inside = { arrived: [1, 2], left: far, leftMax: far, unit: [0, 1], from: [-1, -1], end: [null, null] };
    const tracks: Tracks = {
      from: 0,
      till: 1000,
      components: [component(inside), component({})],
      units: { material: [1, 2], variant: [0, 0], orders: [[], []] },
      passes: new Map(),
    };
    new SceneBuilder(model, layOut(model), batches).build(tracks, { ...FRAME, time: 900, born: [0, 0] });
    const small = [0.2, 0.78].map((width) => {
      const at = Array.from({ length: batches.boxes.count }, (_, i) => i).find(
        (i) => Math.abs(batches.boxes.sizes![i * 3]! - width) < 1e-6 && batches.boxes.origins[i * 4 + 1]! > 0.09,
      )!;
      return batches.boxes.origins[at * 4]!;
    });
    assert.equal(small[1]! > small[0]! ? 1 : 0, exit, discipline);
  }
});
