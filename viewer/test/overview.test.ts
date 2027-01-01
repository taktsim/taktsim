import assert from 'node:assert/strict';
import { test } from 'vitest';
import { canStop, findEvent, lastStops, stopBeside } from '../src/events.ts';
import { tick } from '../src/format.ts';
import { layOut } from '../src/layout.ts';
import { column, LOOKS, STRETCHES } from '../src/recording/overview.ts';
import type { Look, Overview } from '../src/recording/overview.ts';
import { moments, PERSON, STATE } from '../src/recording/blocks.ts';
import { BlockRecording } from '../src/recording/recording.ts';
import type { StateTrack, StationState } from '../src/run.ts';
import { chooseRows } from '../src/strip.ts';
import { block } from './block.ts';
import type { Change } from './block.ts';
import { document, read } from './models.ts';
import { run } from './run.ts';

const MACHINE = 1;

function surveyed(): ReturnType<typeof run> {
  const recording = run();
  while (recording.survey());
  return recording;
}

test('the strip shows each stretch of the run as it was', () => {
  const { overview } = surveyed();
  assert.ok(Math.abs(overview.till - 60) < 1e-6);
  const course = overview.courses[MACHINE]!;
  const at = (time: number): [Look, number] => {
    const stretch = Math.floor((time / 60) * STRETCHES);
    const { look, level } = column(course, stretch, stretch + 1);
    return [look, level];
  };
  // It waits until 2, works until 10, is down until 15, across the joint at 12, works until 27 and waits again.
  assert.deepEqual([1, 5, 11, 12, 14, 20, 26, 28, 59].map(at), [
    ['dark', 0],
    ['lit', 1],
    ['down', 0],
    ['down', 0],
    ['down', 0],
    ['lit', 1],
    ['lit', 1],
    ['dark', 0],
    ['dark', 0],
  ]);
  const share = column({ ...course, shares: course.shares.slice(0, 2) }, 0, STRETCHES).level;
  assert.ok(Math.abs(share - 20 / 60) < 0.001, String(share));
  assert.ok(Math.abs(overview.lost[MACHINE]! - 5) < 1e-6);
});

/** Eight hours of a machine whose states take turns: pairs of a state and its seconds. */
function turns(line: string, ...cycle: [state: number, seconds: number][]): Overview {
  const { parts } = read(line);
  const states = parts.map((part) =>
    part.type === 'Machine' ? ['idle', 'busy', 'blocked', 'starved', 'down', 'setup'] : [],
  );
  const recording = new BlockRecording({
    run: 1,
    file: null,
    seed: null,
    horizon: 28_800,
    doc: document(line),
    states,
    variants: [],
    materials: [],
    orders: [],
  });
  const changes: Change[] = [];
  const machine = parts.findIndex((part) => part.type === 'Machine');
  for (let time = 0, i = 0; time < 28_800; i++) {
    const [state, seconds] = cycle[i % cycle.length]!;
    changes.push([time, STATE, machine, state, state === 1 ? 1 : 0, 0]);
    time += seconds;
  }
  recording.add(
    block(
      0,
      0,
      28_800,
      parts.map(() => ({})),
      changes,
    ),
  );
  while (recording.survey());
  return recording.overview;
}

const LINE = `
components:
  - {id: a, type: Source}
  - {id: m, type: Machine, cycle_time: 45s}
  - {id: s, type: Sink}
flow: [[a, m, s]]
model: {name: x}
`;

/** The columns of a strip so many points wide, counted by look, and the mean level. */
function columns(overview: Overview, width: number): { looks: Partial<Record<Look, number>>; level: number } {
  const looks: Partial<Record<Look, number>> = {};
  let level = 0;
  for (let x = 0; x < width; x++) {
    const from = Math.floor((x / width) * STRETCHES);
    const one = column(overview.courses[MACHINE]!, from, Math.floor(((x + 1) / width) * STRETCHES));
    looks[one.look] = (looks[one.look] ?? 0) + 1;
    level += one.level / width;
  }
  return { looks, level };
}

test('a narrow strip shows as much work as a wide one', () => {
  // 45 s of work and 15 s stuck, 480 times: no wait of a quarter may take a column that is mostly work.
  const stuck = turns(LINE, [1, 45], [2, 15]);
  for (const width of [480, 300, 100]) {
    const { looks, level } = columns(stuck, width);
    assert.deepEqual(looks, { lit: width }, String(width));
    assert.ok(Math.abs(level - 0.75) < 0.01, String(level));
  }
  // Mostly stuck stays stuck; a breakdown shows however short it is.
  assert.deepEqual(columns(turns(LINE, [1, 15], [2, 45]), 300).looks, { blocked: 300 });
  const { looks } = columns(turns(LINE, [1, 14_400], [4, 0.001], [1, 14_399.999]), 300);
  assert.deepEqual(looks, { lit: 299, down: 1 });
});

test('a breakdown that ends where a stretch ends leaves nothing in the next', () => {
  const stretch = 28_800 / STRETCHES;
  const overview = turns(LINE, [1, 100 * stretch], [4, 7 * stretch], [1, 28_800 - 107 * stretch]);
  const red = overview.courses[MACHINE]!.shares[LOOKS.indexOf('down')]!;
  assert.deepEqual(
    [...red.keys()].filter((k) => red[k]! > 0),
    [100, 101, 102, 103, 104, 105, 106],
  );
});

/** Searches to the end, whatever it takes. */
function event(...to: Parameters<typeof findEvent>): number | null {
  const search = findEvent(...to);
  for (;;) {
    const { done, value } = search.next();
    if (done === true) return value;
  }
}

test('a repair and a changeover that people do are one stop each, and their wait is lost time', () => {
  const line = `
components:
  - {id: a, type: Source}
  - {id: m, type: Machine, cycle_time: 45s, mtbf: 1h, mttr: 5s, repair_by: fitters, setup: {by: fitters, per_variant: 10s}}
  - {id: s, type: Sink}
  - {id: fitters, type: Operator, people: 1}
flow: [[a, m, s]]
model: {name: x}
`;
  const MACHINES = ['idle', 'busy', 'blocked', 'starved', 'down', 'setup', 'unattended'];
  const [BUSY, DOWN, SETUP, UNATTENDED] = [1, 4, 5, 6];
  const recording = new BlockRecording({
    run: 1,
    file: null,
    seed: null,
    horizon: 100,
    doc: document(line),
    states: [['waiting', 'blocked'], MACHINES, [], ['busy', 'walking', 'free', 'missing', 'off']],
    variants: [],
    materials: [],
    orders: [],
  });
  // As the engine writes it: the state first, and as another change of the same instant the task, from 1.
  const waits = (time: number, task: number): Change[] => [
    [time, STATE, MACHINE, UNATTENDED, 0, 0],
    [time, STATE, MACHINE, UNATTENDED, 0, task],
  ];
  const starts = (time: number, state: number): Change[] => [
    [time, STATE, MACHINE, UNATTENDED, 0, 0],
    [time, STATE, MACHINE, state, 0, 0],
  ];
  recording.add(
    block(
      0,
      0,
      100,
      [{}, { state: BUSY }, {}, { people: [[3, 0, 0, 0]] }],
      [
        ...waits(10, 1),
        [10, PERSON, 3, 0, 2, 2, 1],
        ...starts(15, DOWN),
        [15, PERSON, 3, 0, 1, 2, 1],
        [25, STATE, MACHINE, BUSY, 0, 0],
        [25, PERSON, 3, 0, 3, 0, 0],
        ...waits(40, 2),
        ...starts(42, SETUP),
        [50, STATE, MACHINE, BUSY, 0, 0],
      ],
    ),
  );
  while (recording.survey());
  const { stops, lost } = recording.overview;
  assert.deepEqual(
    stops.map(({ time }) => time),
    [10, 40],
  );
  assert.ok(Math.abs(lost[MACHINE]! - 25) < 1e-6, String(lost[MACHINE]));
  assert.deepEqual(
    lastStops(recording.at(60)!.components[MACHINE]!, 60, 8).map(({ time, state }) => [time, state]),
    [
      [42, 'setup'],
      [40, 'unattended'],
      [15, 'down'],
      [10, 'unattended'],
    ],
  );
  // A step with the group selected goes to what its person does next.
  assert.deepEqual(
    [0, 10, 15, 25].map((from) => event(recording, from, 1, 3)),
    [10, 15, 25, null],
  );
});

test('a key finds the stop and the event before and after', () => {
  const recording = surveyed();
  const { stops } = recording.overview;
  assert.deepEqual(stops, [{ time: 10, component: MACHINE }]);
  assert.deepEqual(
    [0, 1, 2, -1].map((part) => canStop(recording.model.parts[part])),
    [false, true, false, false],
  );
  assert.equal(stopBeside(stops, 3, 1, -1), 10);
  assert.equal(stopBeside(stops, 10, 1, -1), null);
  assert.equal(stopBeside(stops, 30, -1, MACHINE), 10);
  assert.equal(stopBeside(stops, 30, -1, 0), null);

  // Forwards and backwards through the whole run, over the joint of the blocks, and only what is selected.
  const walk = (from: number, direction: 1 | -1, part: number): number[] => {
    const found: number[] = [];
    for (let at: number | null = from; (at = event(recording, at, direction, part)) !== null;)
      found.push(Math.round(at * 1e6) / 1e6);
    return found;
  };
  assert.deepEqual(walk(0, 1, -1), [1, 2, 10, 15, 16, 27]);
  assert.deepEqual(walk(60, -1, -1), [27, 16, 15, 10, 2, 1, 0]);
  assert.deepEqual(walk(0, 1, 2), [27]);
});

test('a step goes on over a long quiet time, a stretch at a time', () => {
  const recording = run();
  const quiet = [{ times: [0, 0] }, { state: 3, times: [0, 0, 0, 0, 0, 0] }, {}];
  for (let i = 0; i < 90; i++) recording.add(block(2 + i, 60 + 100 * i, 160 + 100 * i, quiet, []));
  recording.add(block(92, 9060, 9100, quiet, [[9070, STATE, MACHINE, 4, 0, 0]]));
  assert.equal(event(recording, 27, 1, -1), 9070);
  assert.equal(event(recording, 9070, -1, -1), 27);
  assert.equal(findEvent(recording, 27, 1, -1).next().done, false);
});

test('the last stops and waits of a station, without its work and what never held', () => {
  const recording = run();
  const last = (time: number): unknown =>
    lastStops(recording.at(time)!.components[MACHINE]!, time, 8).map(({ time, state }) => [time, state]);
  assert.deepEqual(last(5), [[0, 'starved']]);
  assert.deepEqual(last(40), [
    [27, 'starved'],
    [10, 'down'],
    [0, 'starved'],
  ]);
  const track = { at: [0, 0, 4], since: [0, 0, 4], state: ['idle', 'starved', 'busy'], working: [false, false, true] };
  const component = { ...recording.at(40)!.components[MACHINE]!, station: track as StateTrack<StationState> };
  assert.deepEqual(lastStops(component, 9, 8), [{ time: 0, state: 'starved' }]);
});

test('a jump to the start of a state lands in it, from whichever block it is read', () => {
  // The start of a state as told by a later block, against the change itself; also far beyond 2^53 nanoseconds.
  let seed = 7;
  const random = (below: number): number => (seed = (seed * 48271) % 2147483647) % below;
  for (const far of [0n, 40_000_000_000_000_000n])
    for (let i = 0; i < 2000; i++) {
      const start = far + BigInt(random(2 ** 31)) * 1000n;
      const change = random(2 ** 31) * 7;
      const later = random(2 ** 31) * 3;
      const told = moments(start + BigInt(change) + BigInt(later))(-later);
      assert.equal(told, moments(start)(change));
    }
});

test('of many stations the strip shows the first, and once the run is complete those that lost most', () => {
  const ids = Array.from({ length: 12 }, (_, i) => `m${String(i)}`);
  const model = read(`
components:
  - {id: a, type: Source}
${ids.map((id) => `  - {id: ${id}, type: Machine, cycle_time: 1s}`).join('\n')}
  - {id: b, type: Buffer, capacity: 3 parts}
  - {id: s, type: Sink}
flow: [[a, ${ids.join(', ')}, b, s]]
model: {name: x}
`);
  const lost = new Float64Array(model.parts.length);
  lost[12] = 9;
  const overview = { lost } as unknown as Overview;
  const rows = (complete: boolean, selected = -1): string[] =>
    chooseRows(model.parts, layOut(model), overview, complete, selected).map((part) => model.parts[part]!.id);
  assert.deepEqual(rows(false), ids.slice(0, 8));
  assert.deepEqual(rows(true), [...ids.slice(0, 7), 'm11']);
  assert.deepEqual(rows(true, 13), ['b']);
  assert.deepEqual(rows(true, 0), rows(true));
});

test('the marks of the clock are round times', () => {
  assert.deepEqual([0.5, 100, 2500, 90000, 700000].map(tick), [1, 300, 3600, 172800, 1209600]);
});
