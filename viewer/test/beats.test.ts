// How far a station with several units in work is from one that is ready to the next.
import assert from 'node:assert/strict';
import { test } from 'vitest';
import type { Beats } from '../src/run.ts';
import * as tables from '../src/recording/blocks.ts';
import type { BlockRecording } from '../src/recording/recording.ts';
import { lastAt } from '../src/tracks.ts';
import { block } from './block.ts';
import { played } from './played.ts';
import { run } from './run.ts';

const farAt = (beats: Beats, time: number): number => {
  const i = lastAt(beats.at, time);
  return beats.far[i]! + beats.rate[i]! * (time - beats.at[i]!);
};

/** One unit from 200 s on for 2000 s, another from 1000 s on for 400 s: that is ready at 1400 s, and the first at 2200 s. */
const TWO = [
  block(
    0,
    0,
    1200,
    [{ times: [0, 0] }, { state: 3, times: [0, 0, 0, 0, 0, 0] }, {}],
    [
      [200, tables.MOVE, 7, 1],
      [200, tables.CYCLE_START, 7, 2000e9],
      [200, tables.STATE, 1, 1, 1, 0],
      [1000, tables.MOVE, 8, 1],
      [1000, tables.CYCLE_START, 8, 400e9],
    ],
  ),
  block(
    1,
    1200,
    4000,
    [
      { times: [1200, 0] },
      {
        state: 1,
        since: 200,
        working: true,
        times: [0, 1000, 0, 200, 0, 0],
        units: [
          { id: 7, arrived: 200, from: 0, cycle: [200, 2000, 1000] },
          { id: 8, arrived: 1000, from: 0, cycle: [1000, 400, 200] },
        ],
        way: [0.7, 2000],
      },
      {},
    ],
    [
      [1400, tables.CYCLE_END, 8],
      [1400, tables.MOVE, 8, 2],
      [2200, tables.CYCLE_END, 7],
      [2200, tables.MOVE, 7, 2],
      [2200, tables.STATE, 1, 3, 0, 0],
    ],
  ),
];

test('a unit that will be ready sooner makes the rest of the way go faster, and nothing goes back', () => {
  const look = (recording: BlockRecording, time: number): unknown[] => {
    const { from, components } = recording.at(time)!;
    const beats = components[1]!.beats!;
    return [from, farAt(beats, time).toFixed(6), Math.round(beats.lasts[lastAt(beats.at, time)]!)];
  };
  const recording = run(TWO);
  assert.deepEqual(look(recording, 600), [0, '0.200000', 2000]);
  // 800 of 2000 s are done when the second begins, which has 400 s for the rest.
  assert.deepEqual(look(recording, 1000), [0, '0.400000', 2000]);
  assert.deepEqual(look(recording, 1300), [0, '0.850000', 2000]);
  // From there on the first has 800 s to go.
  assert.deepEqual(look(recording, 1400), [0, '0.000000', 800]);
  assert.deepEqual(look(recording, 2000), [0, '0.750000', 800]);
  assert.equal(look(recording, 3000)[1], '-1.000000');
  // A jump into the second block begins on the way.
  const jumped = [1300, 1399, 1400, 2000, 3000].map((time) => look(run(TWO), time));
  assert.deepEqual(
    jumped,
    [1300, 1399, 1400, 2000, 3000].map((time) => [1200, ...look(recording, time).slice(1)]),
  );
});

test('only the beats that somebody shows are kept', () => {
  const recording = run(TWO);
  const kept = (): number[] => {
    const { components } = recording.at(1300)!;
    return components.flatMap(({ beats }, i) => (beats === null ? [] : [i]));
  };
  // The Source and the Machine; a Sink has no states.
  assert.deepEqual(kept(), [0, 1]);
  recording.beatsOf(new Set([0]));
  recording.beatsOf(new Set([1]));
  assert.deepEqual(kept(), [1]);
});

test('a part turns back only when a unit is ready, however many are in work and however long each takes', () => {
  for (const capacity of [1, 2, 4])
    for (const cycle of ['fixed', 'uniform', 'exponential'] as const) {
      const { track, ready, end } = played({ capacity, cycle, mean: 20, gap: 0, seed: 7 });
      const beats = track.beats!;
      let last = 0;
      let k = 0;
      for (let time = 0; time < end; time += 0.05) {
        const far = farAt(beats, time);
        while (k < ready.length && ready[k]! <= time) {
          // Here it was all the way out.
          assert.ok(Math.abs(farAt(beats, ready[k]! - 1e-9) - 1) < 1e-6);
          last = 0;
          k++;
        }
        assert.ok(far >= last - 1e-9 && far <= 1 + 1e-9, `${String(far)} after ${String(last)} at ${String(time)} s`);
        last = far;
      }
    }
});
