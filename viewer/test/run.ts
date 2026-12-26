// A run small enough to compute by hand, in two blocks with a breakdown across their joint.
import { parse } from 'yaml';
import * as tables from '../src/recording/blocks.ts';
import { BlockRecording } from '../src/recording/recording.ts';
import type { Header } from '../src/recording/recording.ts';
import { block } from './block.ts';

const MACHINE = ['idle', 'busy', 'blocked', 'starved', 'down', 'setup'];
const BUSY = 1;
const DOWN = 4;
const STARVED = 3;

/** The run below. */
export const BLOCKS: readonly Uint8Array[] = [
  block(
    0,
    0,
    12,
    [{ times: [0, 0] }, { state: STARVED, times: [0, 0, 0, 0, 0, 0] }, {}],
    [
      [1, tables.MOVE, 7, 0],
      [1, tables.ATTRIBUTES, 7, 1, 0, 0],
      [2, tables.MOVE, 7, 1],
      [2, tables.CYCLE_START, 7, 20e9],
      [2, tables.STATE, 1, BUSY, 1, 0],
      [10, tables.STATE, 1, DOWN, 0, 0],
    ],
  ),
  block(
    1,
    12,
    60,
    [
      { times: [12, 0] },
      {
        state: DOWN,
        since: 10,
        times: [0, 8, 0, 2, 2, 0],
        units: [{ id: 7, arrived: 2, from: 0, variant: 1, cycle: [2, 20, 8] }],
        way: [0.4, 20],
      },
      {},
    ],
    [
      [15, tables.STATE, 1, BUSY, 1, 0],
      [16, tables.STATE, 1, BUSY, 1, 0],
      [27, tables.CYCLE_END, 7],
      [27, tables.MOVE, 7, 2],
      [27, tables.STATE, 1, STARVED, 0, 0],
      [27, tables.UNIT_END, 7, 1],
    ],
  ),
];

/** With `stops` the machine has these keys as well. One unit is made at 1 s, reaches the machine at 2 s, which works 20 s on it and is down from 10 s to 15 s. */
export function run(given: readonly Uint8Array[] = BLOCKS, stops = ''): BlockRecording {
  const doc = parse(`
components:
  - {id: source, type: Source}
  - {id: cut, type: Machine, cycle_time: 20s${stops}}
  - {id: sink, type: Sink}
flow: [[source, cut, sink]]
model: {name: x}
`) as Header['doc'];
  const states = [['waiting', 'blocked'], stops === '' ? MACHINE : [...MACHINE, 'stopped'], []];
  const recording = new BlockRecording({
    run: 1,
    file: 'x.yaml',
    seed: 1,
    horizon: 60,
    doc,
    states,
    variants: ['red'],
    materials: [],
    orders: [],
  });
  for (const bytes of given) recording.add(bytes);
  recording.complete = true;
  return recording;
}
