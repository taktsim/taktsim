import assert from 'node:assert/strict';
import { test } from 'vitest';
import { makeBatches } from '../src/batch.ts';
import { project, toPixels, unproject, zoomAt } from '../src/camera.ts';
import { asArgument, clock, duration, marks, moment, parameter, parameters, percent, who } from '../src/format.ts';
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
  const weibull = { dist: 'weibull', scale: '6h', shape: 1.5 };
  assert.equal(parameter(weibull, english), 'Weibull, scale 6h, shape 1.5');
  assert.equal(parameter(weibull, german), 'Weibull, Skala 6h, Form 1.5');
  assert.equal(parameter({ per_variant: '30s' }, english), '30s');
  assert.equal(parameter({ per_variant: '30s', by: 'fitters' }, english), '30s, by fitters');
  assert.equal(who(['fitters', 'setters'], english), 'fitters or setters');
  assert.equal(who({ people: 2, of: 'fitters' }, english), '2 of fitters');
});

const HOUR = 3600;

test('at the start of each shift the clock shows its weekday, date and time, whatever the time zone of the browser', () => {
  const { local } = referenceModels.get('two_shifts_spring_change.yaml')!;
  // Seven days from Monday 06:00 on; the hour that Sunday loses brings Monday's shift an hour earlier.
  const shifts = [0, 1, 2, 3, 4].flatMap((day) => [day * 24 * HOUR, (day * 24 + 8) * HOUR]);
  const zone = process.env['TZ'];
  const seen = new Set<number>();
  try {
    for (const other of ['UTC', 'America/New_York', 'Pacific/Kiritimati']) {
      process.env['TZ'] = other;
      seen.add(new Date(0).getTimezoneOffset());
      assert.deepEqual(
        [...shifts, 167 * HOUR].map((time) => moment(time, local, english)),
        [
          ...['Mon 23', 'Tue 24', 'Wed 25', 'Thu 26', 'Fri 27'].flatMap((day) => [
            `${day} Mar 2026, 06:00:00`,
            `${day} Mar 2026, 14:00:00`,
          ]),
          'Mon 30 Mar 2026, 06:00:00',
        ],
      );
    }
  } finally {
    if (zone === undefined) delete process.env['TZ'];
    else process.env['TZ'] = zone;
  }
  assert.equal(seen.size, 3);
  const change = 140 * HOUR;
  assert.equal(moment(change - 1, local, german), 'So 29.03.2026, 01:59:59');
  // What a sum of fractions leaves does not show the hour that does not exist.
  assert.equal(moment(change - 1e-9, local, german, false), 'So 29.03., 03:00:00');
});

const starting = (experiment: string): ReturnType<typeof read>['local'] =>
  read(`model: {name: line}\nexperiment: {${experiment}}\n`).local;

test('a start is read as the model may write it', () => {
  const at = (start: string): string => moment(90000, starting(`start: "${start}"`), english);
  assert.equal(at('2026-12-31T06:00:00Z'), 'Fri 1 Jan 2027, 07:00:00');
  assert.equal(at('2026-12-31 06:00:00.75-09:30'), 'Fri 1 Jan 2027, 07:00:00');
  assert.equal(at('1899-12-31t06:00:00z'), 'Mon 1 Jan 1900, 07:00:00');
  assert.equal(moment(90000, starting('horizon: 1h'), english), '1d 01:00:00');
  // Newfoundland, half an hour beside the full ones and west of Greenwich, as summer time begins.
  const west = starting('start: "2026-03-08T01:00:00-03:30", offset_changes: ["2026-03-08T03:00:00-02:30"]');
  assert.deepEqual(
    [3599, 3600].map((time) => moment(time, west, english)),
    ['Sun 8 Mar 2026, 01:59:59', 'Sun 8 Mar 2026, 03:00:00'],
  );
});

test('the marks of the strip are round local times, with the date at midnight', () => {
  const told = (hours: number, least: number, experiment: string): string[] =>
    marks(hours * HOUR, least * HOUR, starting(experiment), english).map(
      ({ time, text }) => `${String(time / HOUR)} ${text}`,
    );
  assert.deepEqual(told(8, 2, 'horizon: 8h'), ['0 00:00', '2 02:00', '4 04:00', '6 06:00', '8 08:00']);
  assert.deepEqual(told(48, 20, 'horizon: 48h'), ['0 0d', '24 1d', '48 2d']);
  const spring = 'start: "2026-03-28T22:30:00+01:00", offset_changes: ["2026-03-29T03:00:00+02:00"]';
  // 02:00 does not exist.
  assert.deepEqual(told(5, 1, spring), ['0.5 23:00', '1.5 Sun 29 Mar', '2.5 01:00', '3.5 03:00', '4.5 04:00']);
  const autumn = 'start: "2026-10-25T00:00:00+02:00", offset_changes: ["2026-10-25T02:00:00+01:00"]';
  assert.deepEqual(told(4, 1, autumn), ['0 Sun 25 Oct', '1 01:00', '2 02:00', '3 02:00', '4 03:00']);
  // Of two marks an hour apart only one.
  assert.deepEqual(told(7, 2, autumn), ['0 Sun 25 Oct', '2 02:00', '5 04:00', '7 06:00']);
  assert.deepEqual(told(96, 30, 'start: "2026-03-26T06:00:00Z"'), ['18 Fri 27 Mar', '66 Sun 29 Mar']);
  // On a phone a week has no second Monday: days then, at least as far apart.
  const monday = 'start: "2026-03-23T06:00:00+01:00"';
  assert.deepEqual(told(168, 51, monday), ['18 Tue 24 Mar', '90 Fri 27 Mar', '162 Mon 30 Mar']);
  assert.deepEqual(told(336, 102, monday), ['18 Tue 24 Mar', '138 Sun 29 Mar', '258 Fri 3 Apr']);
  // Weeks begin on Monday.
  assert.deepEqual(told(400, 100, 'start: "2026-03-25T00:00:00Z"'), ['120 Mon 30 Mar', '288 Mon 6 Apr']);
});

test('a moment is written as --at takes it, and not before what begins there', () => {
  assert.deepEqual([0, 604800, 2281.4301, 0.1 + 0.2].map(asArgument), ['0s', '604800s', '2281.431s', '0.3s']);
});

test('who is missing by chance stands among the parameters of a group', () => {
  assert.deepEqual(parameters({ people: 4, missing: '6%' }, english), [
    ['People', '4'],
    ['Missing by chance', '6%'],
  ]);
  assert.deepEqual(parameters({ missing: { share: '6%', shifts: 3 } }, german), [
    ['Fehlen zufällig', '6%, im Mittel 3 Schichten am Stück'],
  ]);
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
      begins: 0,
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
      begins: 0,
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
