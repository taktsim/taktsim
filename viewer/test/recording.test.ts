import assert from 'node:assert/strict';
import { test, vi } from 'vitest';
import { parse } from 'yaml';
import { lastStops } from '../src/events.ts';
import { BlockRecording } from '../src/recording/recording.ts';
import type { Header } from '../src/recording/recording.ts';
import { CHANGEOVER, CYCLE, LOAD, REPAIR, UNLOAD } from '../src/run.ts';
import {
  countInside,
  cycleProgress,
  delivered,
  openCycle,
  heldAt,
  peopleAt,
  peopleSoFar,
  pieceCount,
  piecesAt,
  piecesSoFar,
  scrapped,
  sharesSoFar,
  stateIndex,
  stopAt,
} from '../src/tracks.ts';
import { waitAt } from '../src/waits.ts';
import { block } from './block.ts';
import { FURTHER_ORDER, WAIT, ATTRIBUTES, MOVE, PERSON, STATE, taskOf, UNIT_END } from '../src/recording/blocks.ts';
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

test('reading a little at a time shows only moments that are ready, and gets to the one asked for', () => {
  const [whole, sliced] = [run(), run()];
  const clock = vi.spyOn(performance, 'now');
  let now = 0;
  let late = 0;
  try {
    // Each look at the clock costs more than there is time for: one piece of work a turn.
    clock.mockImplementation(() => (now += 1000));
    sliced.at(0);
    for (const time of [58, 5, 40, 41, 12, 60, 0]) {
      let turns = 0;
      for (let shown = NaN; shown !== time; turns++) {
        assert.ok(turns < 100, `${String(time)} is never ready`);
        shown = sliced.moment(time);
        if (shown !== time) late++;
        assert.deepEqual(look(sliced, shown), look(whole, shown), `asked for ${String(time)}, shown ${String(shown)}`);
      }
    }
  } finally {
    clock.mockRestore();
  }
  assert.ok(late > 0);
});

test('a search far away does not change the moment that is shown', () => {
  const recording = run();
  const before = JSON.stringify(look(recording, 5));
  const clock = vi.spyOn(performance, 'now');
  let now = 0;
  try {
    clock.mockImplementation(() => (now += 1000));
    for (const far of [58, 20, 60]) {
      assert.ok(recording.peek(far)!.till >= far);
      assert.equal(recording.moment(5), 5);
      assert.equal(JSON.stringify(look(recording, 5)), before);
    }
    // Where the clock then goes has been read already.
    recording.peek(58);
    assert.equal(recording.moment(58), 58);
  } finally {
    clock.mockRestore();
  }
});

test('playing on never steps back, however little time there is to read', () => {
  const recording = run();
  const clock = vi.spyOn(performance, 'now');
  let now = 0;
  try {
    clock.mockImplementation(() => (now += 1000));
    recording.at(0);
    let last = 0;
    for (let time = 0; time <= 60; time += 0.25) {
      const shown = recording.moment(time);
      assert.ok(shown >= last && shown <= time, `${String(shown)} after ${String(last)}, asked for ${String(time)}`);
      last = shown;
    }
  } finally {
    clock.mockRestore();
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

test('a unit has every order it is of, and a component the reason it waits', () => {
  const quiet = { times: [0, 0] };
  // Unit 9 is of orders 3, 1 and 2 at 60 s; unit 11, made at 65 s, of 2 and 3. `cut` waits for `source`, from 65 s on for
  // room at `sink`, and from 66 s on not at all; `source` waits for room there with a list of two from 65 s on.
  const machine = {
    state: 3,
    times: [0, 0, 0, 0, 0, 0],
    units: [
      { id: 9, arrived: 50, from: 0, orders: [3, 1, 2] },
      { id: 4, arrived: 50, from: 0 },
    ],
    wait: [1, 0] as [number, number],
  };
  const recording = run([
    block(
      0,
      60,
      70,
      [quiet, machine, {}],
      [
        [65, MOVE, 11, 1],
        [65, ATTRIBUTES, 11, 0, 0, 2],
        [65, FURTHER_ORDER, 11, 3],
        [65, WAIT, 0, 2, 2, 1, 2],
        [65, WAIT, 1, 2, 1, 2],
        [66, WAIT, 1, 0, 0],
      ],
    ),
  ]);
  const tracks = recording.at(70)!;
  const [source, cut, sink] = tracks.components;
  assert.deepEqual(
    cut!.visits.unit.map((unit) => tracks.units.orders[unit]),
    [[3, 1, 2], [], [2, 3]],
  );
  assert.deepEqual(waitAt(cut!, 64), { reason: 'unit', on: [0] });
  assert.deepEqual(waitAt(cut!, 65), { reason: 'room', on: [2] });
  assert.equal(waitAt(cut!, 66), null);
  assert.deepEqual([waitAt(source!, 64), waitAt(source!, 66)], [null, { reason: 'room', on: [1, 2] }]);
  assert.equal(waitAt(sink!, 66), null);
});

test('a stop of its own is told from the next, from a stop of the calendar and from a changeover', () => {
  const [DOWN, SETUP, STOPPED] = [4, 5, 6];
  const stops =
    ', stops: [{stop: jam, every: {running_time: 9s}, duration: 5s}, {stop: power, every: {calendar_time: 9s}, duration: 5s}]';
  const machine = (state: number, since: number, about: number) => ({
    state,
    since,
    about,
    times: [0, 0, 0, 0, 0, 0, 0],
  });
  const recording = run(
    [
      block(
        0,
        0,
        20,
        [{ times: [0, 0] }, machine(DOWN, 0, 1), {}],
        [
          // The power fails as the jam is cleared. A stop's end has a row of its own, before
          // the state's: the station is still down, by no stop.
          [5, STATE, 1, DOWN, 0, 0],
          [5, STATE, 1, DOWN, 0, 2],
          [10, STATE, 1, DOWN, 0, 0],
          [10, STATE, 1, SETUP, 0, 1],
          [15, STATE, 1, STOPPED, 0, 0],
          [18, STATE, 1, DOWN, 0, 2],
        ],
      ),
      block(1, 20, 60, [{ times: [20, 0] }, machine(DOWN, 18, 2), {}], []),
    ],
    stops,
  );
  const at = (time: number): unknown => {
    const track = recording.at(time)!.components[1]!;
    const { station } = track;
    return [stopAt(track, time), station!.since[stateIndex(station!, time)]];
  };
  assert.deepEqual([1, 6, 11, 16, 19, 30].map(at), [
    [0, 0],
    [1, 5],
    [-1, 10],
    [-1, 15],
    [1, 18],
    [1, 18],
  ]);
  while (recording.survey());
  assert.deepEqual(
    recording.overview.stops.map(({ time }) => time),
    [0, 5, 10, 15, 18],
  );
  const last = lastStops(recording.at(19)!.components[1]!, 19, 8);
  assert.deepEqual(
    last.map(({ time }) => time),
    [18, 15, 10, 5, 0],
  );
});

/** `cut` jams at 5 s, and the fitter, who has 10 s to walk, clears it from 15 s to 25 s; at 30 s it breaks down. */
test('the people of a group are where the blocks say, and a stop that waits for them is one stop', () => {
  const doc = parse(`
components:
  - {id: source, type: Source}
  - {id: cut, type: Machine, cycle_time: 20s, mtbf: 1h, mttr: 5s, repair_by: fitters, stops: [{stop: jam, every: {cycles: 1}, duration: 10s, by: fitters}]}
  - {id: sink, type: Sink}
  - {id: fitters, type: Operator, people: 2, walking_time: 10s}
flow: [[source, cut, sink]]
model: {name: x}
`) as Header['doc'];
  const MACHINE = ['idle', 'busy', 'blocked', 'starved', 'down', 'setup', 'unattended'];
  const [BUSY, DOWN, UNATTENDED] = [1, 4, 6];
  const PEOPLE = ['busy', 'walking', 'free', 'missing', 'off'];
  const [AT_WORK, WALKING, FREE] = [1, 2, 3];
  const [REPAIR_NUMBER, JAM] = [1, 6];
  const recording = new BlockRecording({
    run: 1,
    file: 'x.yaml',
    seed: 1,
    horizon: 40,
    doc,
    states: [['waiting', 'blocked'], MACHINE, [], PEOPLE],
    variants: [],
    materials: [],
    orders: [],
  });
  recording.add(
    block(
      0,
      0,
      20,
      [
        { times: [0, 0] },
        { state: BUSY, times: MACHINE.map(() => 0) },
        {},
        {
          times: [0, 0, 0, 0, 0],
          people: [
            [FREE, 0, 0, 0],
            [FREE, 0, 0, 0],
          ],
        },
      ],
      [
        [5, STATE, 1, UNATTENDED, 0, JAM],
        [5, PERSON, 3, 0, WALKING, 2, JAM],
        [5, WAIT, 1, 7, 1, 3],
        [15, STATE, 1, DOWN, 0, 1],
        [15, PERSON, 3, 0, AT_WORK, 2, JAM],
        [15, WAIT, 1, 0, 0],
      ],
    ),
  );
  recording.add(
    block(
      1,
      20,
      40,
      [
        { times: [20, 0] },
        { state: DOWN, since: 15, about: 1, times: [0, 5, 0, 0, 5, 0, 10] },
        {},
        {
          times: [5, 10, 25, 0, 0],
          people: [
            [AT_WORK, 15, 2, JAM],
            [FREE, 0, 0, 0],
          ],
        },
      ],
      [
        [25, STATE, 1, BUSY, 0, 0],
        [25, PERSON, 3, 0, FREE, 0, 0],
        [30, STATE, 1, UNATTENDED, 0, REPAIR_NUMBER],
        [30, PERSON, 3, 0, WALKING, 2, REPAIR_NUMBER],
      ],
    ),
  );
  const crew = (time: number) => recording.at(time)!.components[3]!.crew!;
  const says = (time: number): unknown[] =>
    peopleAt(crew(time), time).map(({ state, station, task, since }) => [state, station, task, since]);
  assert.deepEqual(says(3), [
    ['free', -1, -1, 0],
    ['free', -1, -1, 0],
  ]);
  assert.deepEqual(says(10)[0], ['walking', 1, 0, 5]);
  assert.deepEqual(says(22), [
    ['busy', 1, 0, 15],
    ['free', -1, -1, 0],
  ]);
  assert.deepEqual(says(35)[0], ['walking', 1, REPAIR, 30]);
  assert.deepEqual(waitAt(recording.at(10)!.components[1]!, 10), { reason: 'people', on: [3] });
  // Of 80 s of two people at the end: at work 10 s, on the way 10 s and 10 s.
  const share = peopleSoFar(recording.at(40)!, crew(40), 40);
  assert.deepEqual(share, { busy: 10 / 80, walking: 20 / 80, free: 50 / 80, missing: 0, off: 0 });
  while (recording.survey());
  assert.deepEqual(recording.overview.stops, [
    { time: 5, component: 1 },
    { time: 30, component: 1 },
  ]);
  // From 20 s on, of 40 s of both: what each of them did before is left out.
  recording.showFrom(20);
  assert.deepEqual(peopleSoFar(recording.at(40)!, crew(40), 40), {
    busy: 5 / 40,
    walking: 10 / 40,
    free: 25 / 40,
    missing: 0,
    off: 0,
  });
});

/** `cut` waits 5 s for a loader, is loaded for 5 s, runs alone, and jams at 15 s while nobody is there. */
test('a wait for the people of a cycle is lost time, but no stop to jump to', () => {
  const doc = parse(`
components:
  - {id: source, type: Source}
  - {id: cut, type: Machine, cycle_time: 1min, load: {time: 5s, by: hands}, stops: [{stop: jam, every: {cycles: 1}, duration: 10s}]}
  - {id: sink, type: Sink}
  - {id: hands, type: Operator, people: 1, walking_time: 5s}
flow: [[source, cut, sink]]
model: {name: x}
`) as Header['doc'];
  const MACHINE = ['idle', 'busy', 'blocked', 'starved', 'down', 'setup', 'unattended'];
  const [BUSY, DOWN, UNATTENDED, LOADING] = [1, 4, 6, 3];
  const PEOPLE = ['busy', 'walking', 'free', 'missing', 'off'];
  const recording = new BlockRecording({
    run: 1,
    file: 'x.yaml',
    seed: 1,
    horizon: 20,
    doc,
    states: [['waiting', 'blocked'], MACHINE, [], PEOPLE],
    variants: [],
    materials: [],
    orders: [],
  });
  recording.add(
    block(
      0,
      0,
      20,
      [
        { times: [0, 0] },
        { state: UNATTENDED, about: LOADING, times: MACHINE.map(() => 0) },
        {},
        { times: [0, 0, 0, 0, 0], people: [[2, 0, 2, LOADING]] },
      ],
      [
        [5, STATE, 1, BUSY, 0, 0],
        [5, PERSON, 3, 0, 1, 2, LOADING],
        [10, PERSON, 3, 0, 3, 0, 0],
        [15, STATE, 1, DOWN, 0, 1],
      ],
    ),
  );
  assert.equal(recording.at(7)!.components[3]!.crew!.people[0]!.task[1], LOAD);
  while (recording.survey());
  assert.deepEqual(recording.overview.stops, [{ time: 15, component: 1 }]);
  assert.deepEqual([...recording.overview.lost], [0, 10, 0, 0]);
});

test('nor is a wait for whoever works by hand or unloads', () => {
  const line = `
components:
  - {id: a, type: Source}
  - {id: m, type: Machine, cycle_time: 45s, cycle_by: hands, unload: {time: 5s, by: hands}}
  - {id: s, type: Sink}
  - {id: hands, type: Operator, people: 1}
flow: [[a, m, s]]
model: {name: x}
`;
  const recording = new BlockRecording({
    run: 1,
    file: null,
    seed: null,
    horizon: 40,
    doc: parse(line) as Header['doc'],
    states: [['waiting', 'blocked'], ['idle', 'busy', 'unattended'], [], ['busy', 'free']],
    variants: [],
    materials: [],
    orders: [],
  });
  const [BUSY, UNATTENDED, BY_HAND, UNLOADING] = [1, 2, 4, 5];
  recording.add(
    block(
      0,
      0,
      40,
      [{}, { state: BUSY }, {}, { people: [[2, 0, 0, 0]] }],
      [
        [10, STATE, 1, UNATTENDED, 0, BY_HAND],
        [15, STATE, 1, BUSY, 1, 0],
        [20, STATE, 1, UNATTENDED, 0, UNLOADING],
        [30, STATE, 1, BUSY, 1, 0],
      ],
    ),
  );
  while (recording.survey());
  assert.deepEqual(recording.overview.stops, []);
});

/** As the engine writes it: the jam ends, and before the station waits for its loading, it waits for the jam once more. */
test('the end of a stop at a station that people also load is no stop to jump to', () => {
  const doc = parse(`
components:
  - {id: source, type: Source}
  - {id: cut, type: Machine, cycle_time: 1min, load: {time: 30s, by: hands}, stops: [{stop: jam, every: {cycles: 1}, duration: 20s, by: hands}]}
  - {id: sink, type: Sink}
  - {id: hands, type: Operator, people: 1}
flow: [[source, cut, sink]]
model: {name: x}
`) as Header['doc'];
  const MACHINE = ['idle', 'busy', 'blocked', 'starved', 'down', 'setup', 'unattended'];
  const [BUSY, DOWN, UNATTENDED, LOADING, JAM] = [1, 4, 6, 3, 6];
  const recording = new BlockRecording({
    run: 1,
    file: 'x.yaml',
    seed: 1,
    horizon: 40,
    doc,
    states: [['waiting', 'blocked'], MACHINE, [], ['busy', 'walking', 'free', 'missing', 'off']],
    variants: [],
    materials: [],
    orders: [],
  });
  recording.add(
    block(
      0,
      0,
      40,
      [{ times: [0, 0] }, { state: BUSY }, {}, { people: [[3, 0, 0, 0]] }],
      [
        // Nobody has to walk, so that the wait takes no time: the stop has its start all the same.
        [10, STATE, 1, UNATTENDED, 0, 0],
        [10, STATE, 1, UNATTENDED, 0, LOADING],
        [10, STATE, 1, UNATTENDED, 0, 0],
        [10, STATE, 1, UNATTENDED, 0, JAM],
        [10, STATE, 1, DOWN, 0, 1],
        [30, STATE, 1, DOWN, 0, 0],
        [30, STATE, 1, UNATTENDED, 0, JAM],
        [30, STATE, 1, UNATTENDED, 0, 0],
        [30, STATE, 1, UNATTENDED, 0, LOADING],
        [30, STATE, 1, BUSY, 1, 0],
      ],
    ),
  );
  while (recording.survey());
  assert.deepEqual(recording.overview.stops, [{ time: 10, component: 1 }]);
});

test('the number of a task in a recording is its own', () => {
  assert.deepEqual([0, 1, 2, 3, 4, 5, 6, 8].map(taskOf), [-1, REPAIR, CHANGEOVER, LOAD, CYCLE, UNLOAD, 0, 2]);
});

test('a piece of equipment goes with the unit that has it, also from a jump on', () => {
  // The equipment stands before the stations in the model: its unit is read after it.
  const doc = parse(`
components:
  - {id: pallets, type: Equipment, count: 2, return_time: 5s}
  - {id: source, type: Source}
  - {id: load, type: Machine, cycle_time: 10s, attaches: pallets}
  - {id: press, type: Machine, cycle_time: 10s, releases: pallets}
  - {id: sink, type: Sink}
flow: [[source, load, press, sink]]
model: {name: x}
`) as Header['doc'];
  const MACHINE = ['idle', 'busy', 'blocked', 'starved', 'down', 'setup', 'unattended', 'unequipped'];
  const [BUSY, UNEQUIPPED] = [1, 7];
  const [HELD, RETURNING, FREE] = [1, 2, 3];
  const recording = new BlockRecording({
    run: 1,
    file: 'x.yaml',
    seed: 1,
    horizon: 40,
    doc,
    states: [['held', 'returning', 'free'], ['waiting', 'blocked'], MACHINE, MACHINE, []],
    variants: [],
    materials: [],
    orders: [],
  });
  const zeros = MACHINE.map(() => 0);
  recording.add(
    block(
      0,
      0,
      20,
      [
        {
          times: [0, 0, 0],
          people: [
            [FREE, 0, 0, 0],
            [FREE, 0, 0, 0],
          ],
        },
        { times: [0, 0] },
        { state: 3, times: zeros },
        { state: 3, times: zeros },
        {},
      ],
      [
        [2, MOVE, 7, 2],
        [2, STATE, 2, BUSY, 0, 0],
        [2, PERSON, 0, 0, HELD, 8, 0],
        [12, MOVE, 7, 3],
        [12, STATE, 2, UNEQUIPPED, 0, 0],
        [12, WAIT, 2, 8, 1, 0],
      ],
    ),
  );
  recording.add(
    block(
      1,
      20,
      40,
      [
        {
          times: [18, 0, 22],
          people: [
            [HELD, 2, 8, 0],
            [FREE, 0, 0, 0],
          ],
        },
        { times: [20, 0] },
        { state: UNEQUIPPED, since: 12, times: [0, 10, 0, 2, 0, 0, 0, 8], wait: [8, 0] },
        { state: BUSY, since: 12, times: [0, 8, 0, 12, 0, 0, 0, 0], units: [{ id: 7, arrived: 12, from: 2 }] },
        {},
      ],
      [
        [22, PERSON, 0, 0, RETURNING, 0, 0],
        [22, MOVE, 7, 4],
        [22, UNIT_END, 7, 1],
        [27, PERSON, 0, 0, FREE, 0, 0],
      ],
    ),
  );
  const gear = (time: number) => recording.at(time)!.components[0]!.gear!;
  const places = (time: number): unknown => [...heldAt(recording.at(time)!, gear(time), time)];
  assert.deepEqual(pieceCount(gear(1), 1), { held: 0, returning: 0, free: 2 });
  assert.deepEqual(places(5), [[2, 1]]);
  assert.deepEqual(places(15), [[3, 1]]);
  assert.deepEqual(waitAt(recording.at(15)!.components[2]!, 15), { reason: 'equipment', on: [0] });
  assert.deepEqual(places(21), [[3, 1]]);
  assert.equal(piecesAt(gear(21), 21)[0]!.since, 2);
  assert.deepEqual(pieceCount(gear(24), 24), { held: 0, returning: 1, free: 1 });
  assert.deepEqual(pieceCount(gear(30), 30), { held: 0, returning: 0, free: 2 });
  // Of 80 s of two pieces: 20 s with the unit, 5 s on the way back.
  assert.deepEqual(piecesSoFar(recording.at(40)!, gear(40), 40), { held: 20 / 80, returning: 5 / 80, free: 55 / 80 });
  while (recording.survey());
  // Time without equipment is lost, but no stop to jump to.
  assert.deepEqual(recording.overview.stops, []);
  assert.ok(Math.abs(recording.overview.lost[2]! - 28) < 0.1);
});
