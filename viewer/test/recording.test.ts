import assert from 'node:assert/strict';
import { test } from 'node:test';
import { parse } from 'yaml';
import { BlockRecording } from '../src/recording/recording.ts';
import type { Header } from '../src/recording/recording.ts';
import * as tables from '../src/recording/blocks.ts';
import { countInside, cycleProgress, delivered, openCycle, scrapped, sharesSoFar, stateIndex } from '../src/tracks.ts';
import { block } from './block.ts';

const MACHINE = ['idle', 'busy', 'blocked', 'starved', 'down', 'setup'];
const BUSY = 1;
const DOWN = 4;
const STARVED = 3;

/** One unit is made at 1 s, reaches the machine at 2 s, which works 20 s on it and is down from 10 s to 15 s. */
function run(): BlockRecording {
  const doc = parse(`
components:
  - {id: source, type: Source}
  - {id: cut, type: Machine, cycle_time: 20s}
  - {id: sink, type: Sink}
flow: [[source, cut, sink]]
model: {name: x}
`) as Header['doc'];
  const states = [['waiting', 'blocked'], MACHINE, []];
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
  recording.add(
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
  );
  recording.add(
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
  );
  recording.complete = true;
  return recording;
}

/** Everything the page reads about the machine and the sink at a moment. */
function look(recording: BlockRecording, time: number): unknown {
  const tracks = recording.at(time)!;
  const [, cut, sink] = tracks.components;
  const i = stateIndex(cut!.station!, time);
  const cycle = openCycle(cut!, time);
  const share = sharesSoFar(tracks, cut!, time);
  return {
    state: cut!.station!.state[i],
    since: cut!.station!.since[i],
    inside: countInside(cut!, time),
    progress: cycle < 0 ? null : cycleProgress(tracks, cut!, cycle, time).toFixed(6),
    busy: share.busy.toFixed(6),
    down: share.down.toFixed(6),
    delivered: delivered(sink!, time),
    scrapped: scrapped(cut!, time),
  };
}

test('a moment is read as computed by hand', () => {
  const recording = run();
  const at = (time: number): unknown => look(recording, time);
  const none = { inside: 0, progress: null, busy: '0.000000', down: '0.000000', delivered: 0, scrapped: 0 };
  assert.deepEqual(at(1), { ...none, state: 'starved', since: 0 });
  // 2 to 7 of 20 s are done; it worked 5 of 7 s.
  assert.deepEqual(at(7), {
    ...none,
    state: 'busy',
    since: 2,
    inside: 1,
    progress: '0.250000',
    busy: (5 / 7).toFixed(6),
  });
  // Down since 10: the cycle rests at 8 of 20 s, also across the joint of the blocks at 12.
  const down = { ...none, state: 'down', since: 10, inside: 1, progress: '0.400000' };
  assert.deepEqual(at(11), { ...down, busy: (8 / 11).toFixed(6), down: (1 / 11).toFixed(6) });
  assert.deepEqual(at(14), { ...down, busy: (8 / 14).toFixed(6), down: (4 / 14).toFixed(6) });
  // Working again since 15; a second note at 16 of the same state does not start it anew.
  const again = { ...none, state: 'busy', since: 15, inside: 1, progress: '0.650000' };
  assert.deepEqual(at(20), { ...again, busy: (13 / 20).toFixed(6), down: (5 / 20).toFixed(6) });
  assert.deepEqual(at(30), {
    ...none,
    state: 'starved',
    since: 27,
    busy: (20 / 30).toFixed(6),
    down: (5 / 30).toFixed(6),
    delivered: 1,
  });
});

test('a jump, forwards or back, reads what playing up to the moment reads', () => {
  const played = run();
  for (let time = 0; time <= 60; time += 0.5) {
    const jumped = run();
    jumped.at(60);
    assert.deepEqual(look(jumped, time), look(played, time), `at ${String(time)} s`);
  }
});

test('a moment that has not arrived is not guessed', () => {
  assert.equal(run().at(61), null);
});

test('a block out of order is refused', () => {
  const recording = run();
  assert.throws(() => {
    recording.add(block(5, 60, 61, [{}, {}, {}], []));
  }, /block 5/);
});
