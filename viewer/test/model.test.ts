import assert from 'node:assert/strict';
import { test } from 'vitest';
import { movesWithLine, seconds } from '../src/model.ts';
import type { ComponentType } from '../src/model.ts';
import { read, referenceModels } from './models.ts';

test('durations are read in every unit of the format', () => {
  assert.deepEqual(['500ms', '42s', '1.5min', '8h', '2d'].map(seconds), [0.5, 42, 90, 28800, 172800]);
  assert.ok(Number.isNaN(seconds('fast')));
});

test('a flow is read as a chain, from lists, and as a split; rework goes back', () => {
  const model = read(`
components:
  - {id: a, type: Source}
  - {id: b, type: Machine, cycle_time: 1s}
  - {id: c, type: Machine, cycle_time: 1s}
  - {id: q, type: Inspection, inspection_time: 1s, rework_rate: 5%, rework_to: b}
  - {id: s, type: Sink}
flow:
  - {from: a, split: {b: 50%, c: 50%}}
  - {from: [b, c], to: q}
  - [q, s]
model: {name: x}
`);
  assert.deepEqual(
    model.flows.map((flow) => [model.parts[flow.from]!.id, model.parts[flow.to]!.id, flow.rework]),
    [
      ['a', 'b', false],
      ['a', 'c', false],
      ['b', 'q', false],
      ['c', 'q', false],
      ['q', 's', false],
      ['q', 'b', true],
    ],
  );
});

test('a Line knows its stations and its takt, and they know it', () => {
  const model = read(`
components:
  - {id: a, type: Machine, cycle_time: 1s}
  - {id: b, type: Machine, cycle_time: 1s}
  - {id: l, type: Line, stations: [a, b], takt: 2min}
flow: [[a, b]]
model: {name: x}
`);
  assert.deepEqual(model.parts[2]!.stations, [0, 1]);
  assert.equal(model.parts[2]!.takt, 120);
  assert.deepEqual([model.parts[0]!.line, model.parts[1]!.line, model.parts[2]!.line], [2, 2, -1]);
});

test('which unit of a Buffer leaves next is known only where nothing else decides', () => {
  const leaves = (buffer: string, flow = '[a, b, m, s]', rest = ''): string | null =>
    read(`
components:
  - {id: a, type: Source}
  - {id: b, type: Buffer, capacity: 5 parts${buffer}}
  - {id: m, type: Machine, cycle_time: 1s}
  - {id: n, type: Machine, cycle_time: 1s}
  - {id: s, type: Sink}
flow: [${flow}]
model: {name: x}
${rest}`).byId.get('b')!.leaves;
  assert.equal(leaves(''), 'first');
  assert.equal(leaves(', discipline: lifo'), 'last');
  assert.equal(leaves(', discipline: priority'), null);
  assert.equal(leaves('', '[a, b], {from: b, to: [m, n]}'), 'first');
  assert.equal(leaves('', '[a, b], {from: b, split: {m: 50%, n: 50%}}'), null);
  assert.equal(leaves('', '[a, b, m], [b, n]'), null);
  assert.equal(leaves('', '[a, b, m, s]', 'control: {dispatch: {m: priority_class}}'), null);
});

test('a finished station waits for its Line to move only where the Line has a takt', () => {
  const waits = (line: string): boolean[] => {
    const model = read(`
components:
  - {id: a, type: Source}
  - {id: b, type: Machine, cycle_time: 1s}
  - {id: c, type: Machine, cycle_time: 1s}
  - {id: l, type: Line, stations: [b], ${line}}
  - {id: s, type: Sink}
flow: [[a, b, c, s]]
model: {name: x}
`);
    return model.parts.map((part) => movesWithLine(model, part));
  };
  assert.deepEqual(waits('takt: 60s'), [false, true, false, false, false]);
  assert.deepEqual(waits('setup: 5min'), [false, false, false, false, false]);
});

/** All of them: one more in the schema does not compile here. */
const TYPES: Readonly<Record<ComponentType, true>> = {
  Assembly: true,
  Buffer: true,
  Equipment: true,
  Inspection: true,
  Line: true,
  Machine: true,
  Operator: true,
  ShiftCalendar: true,
  Sink: true,
  Source: true,
  Split: true,
};

test('the reference models have every type of component, so that the pictures of the page show each', () => {
  const seen = new Set([...referenceModels.values()].flatMap((model) => model.parts.map((part) => part.type)));
  assert.deepEqual([...seen].sort(), Object.keys(TYPES).sort());
});
