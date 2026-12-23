import assert from 'node:assert/strict';
import { test } from 'node:test';
import type { BlockRecording } from '../src/recording/recording.ts';
import { countInside, cycleProgress, delivered, openCycle, scrapped, sharesSoFar, stateIndex } from '../src/tracks.ts';
import { block } from './block.ts';
import { BLOCKS, run } from './run.ts';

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

test('a run that comes once more goes on where it was', () => {
  const recording = run();
  const quiet = [{ times: [0, 0] }, { state: 3, times: [0, 0, 0, 0, 0, 0] }, {}];
  const [third, fourth] = [block(2, 60, 70, quiet, []), block(3, 70, 80, quiet, [])];
  recording.add(third);
  const before = look(recording, 14);
  recording.again();
  const other = run();
  for (const bytes of [...BLOCKS, third, fourth]) recording.add(bytes);
  assert.equal(recording.end, 80);
  assert.deepEqual(look(recording, 14), before);
  assert.deepEqual(look(recording, 14), look(other, 14));
  // What does not continue the same run is not taken for it.
  recording.again();
  assert.throws(() => {
    recording.add(third);
  }, /block 2 came as number 0/);
});

test('a run that does very much in one instant is read a little at a time', () => {
  // 200 blocks of the same moment, of which a jump there unpacks the last few only.
  const recording = run();
  const machine = { state: 3, times: [0, 0, 0, 0, 0, 0] };
  for (let i = 0; i < 200; i++) recording.add(block(2 + i, 60, 60, [{ times: [0, 0] }, machine, {}], []));
  const tracks = recording.at(recording.end)!;
  assert.equal(tracks.from, recording.end);
  assert.equal((tracks as unknown as { first: number }).first, 196);
});
