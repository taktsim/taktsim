import assert from 'node:assert/strict';
import { test } from 'node:test';
import { eventBeside, lastStates, stopBeside } from '../src/events.ts';
import { tick } from '../src/format.ts';
import { layOut } from '../src/layout.ts';
import { LOOKS, STRETCHES } from '../src/recording/overview.ts';
import type { Look, Overview } from '../src/recording/overview.ts';
import { chooseRows } from '../src/strip.ts';
import { read } from './models.ts';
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
    return [LOOKS[course.look[stretch]!]!, course.level[stretch]!];
  };
  // It waits until 2, works until 10, is down until 15, across the joint at 12, works until 27 and waits again.
  assert.deepEqual([1, 5, 11, 12, 14, 20, 26, 28, 59].map(at), [
    ['dark', 0],
    ['lit', 255],
    ['down', 0],
    ['down', 0],
    ['down', 0],
    ['lit', 255],
    ['lit', 255],
    ['dark', 0],
    ['dark', 0],
  ]);
  const share = course.level.reduce((sum, level) => sum + level / 255, 0) / STRETCHES;
  assert.ok(Math.abs(share - 20 / 60) < 0.001, String(share));
  assert.ok(Math.abs(overview.lost[MACHINE]! - 5) < 1e-6);
});

test('a key finds the stop and the event before and after', () => {
  const recording = surveyed();
  const { stops } = recording.overview;
  assert.deepEqual(stops, [{ time: 10, component: MACHINE }]);
  assert.equal(stopBeside(stops, 3, 1, -1), 10);
  assert.equal(stopBeside(stops, 10, 1, -1), null);
  assert.equal(stopBeside(stops, 30, -1, MACHINE), 10);
  assert.equal(stopBeside(stops, 30, -1, 0), null);

  // Forwards and backwards through the whole run, over the joint of the blocks, and only what is selected.
  const walk = (from: number, direction: 1 | -1, part: number): number[] => {
    const found: number[] = [];
    for (let at: number | null = from; (at = eventBeside(recording, at, direction, part)) !== null;)
      found.push(Math.round(at * 1e6) / 1e6);
    return found;
  };
  assert.deepEqual(walk(0, 1, -1), [1, 2, 10, 15, 16, 27]);
  assert.deepEqual(walk(60, -1, -1), [27, 16, 15, 10, 2, 1, 0]);
  assert.deepEqual(walk(0, 1, 2), [27]);
});

test('what a station did last leaves out work that only follows a wait', () => {
  const recording = run();
  const last = (time: number): unknown =>
    lastStates(recording.at(time)!.components[MACHINE]!, time, 8).map(({ time, state }) => [Math.round(time), state]);
  assert.deepEqual(last(5), [
    [2, 'busy'],
    [0, 'starved'],
  ]);
  assert.deepEqual(last(40), [
    [27, 'starved'],
    [15, 'busy'],
    [10, 'down'],
    [0, 'starved'],
  ]);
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
