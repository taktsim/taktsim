import assert from 'node:assert/strict';
import { test } from 'vitest';
import { lastStops } from '../src/events.ts';
import type { Part } from '../src/model.ts';
import { CHANGEOVER, CYCLE, LOAD, REPAIR, UNLOAD } from '../src/run.ts';
import type { ComponentTrack, LineState, PersonState, PieceState, StationState, Tracks, Wait } from '../src/run.ts';
import { doingAt, sentence, taskName, whoWants } from '../src/sentence.ts';
import { german } from '../src/words.de.ts';
import type { Words } from '../src/words.ts';
import { english } from '../src/words.ts';

interface Given {
  id: string;
  type?: string;
  station?: StationState;
  /** The stop of its own that holds it up. */
  stop?: { stop: string; planned?: boolean };
  line?: LineState;
  /** Of how many places are taken. */
  units?: number;
  capacity?: number;
  /** The Line it stands on. */
  on?: number;
  wait?: Wait;
  /** What each of its people does, and at which station. */
  people?: [state: PersonState, station?: number][];
  /** What each piece of equipment does, and at which component the unit is that has it. */
  pieces?: [state: PieceState, at?: number][];
}

/** The components and what they do: all have been as they are since 30 s. */
function all(given: readonly Given[]): { parts: Part[]; tracks: Tracks } {
  const states = <T>(state: T | undefined, stop = -1) =>
    state === undefined ? null : { at: [30], state: [state], since: [30], stop: [stop], working: [true] };
  const parts = given.map(
    ({ id, type, on = -1, capacity = 1, stop }, index) =>
      ({
        id,
        type,
        index,
        line: on,
        capacity,
        stops: stop === undefined ? [] : [stop],
        stations: given.flatMap((one, i) => (one.on === index ? [i] : [])),
      }) as unknown as Part,
  );
  const components = given.map(({ station, line, wait, stop, people, pieces, units = 0 }, index) => {
    const having = given.flatMap((one) => (one.pieces ?? []).flatMap(([, at], i) => (at === index ? [i + 1] : [])));
    const inside = [...having, ...Array.from({ length: units }, () => 0)];
    const left = inside.map(() => Infinity);
    const zeros = inside.map(() => 0);
    return {
      station: states(station, stop === undefined ? -1 : 0),
      line: states(line),
      calendar: null,
      crew:
        people === undefined
          ? null
          : { people: people.map(([state, at = -1]) => ({ at: [30], state: [state], station: [at], task: [0] })) },
      gear:
        pieces === undefined
          ? null
          : {
              pieces: pieces.map(([state, at], i) => ({
                at: [30],
                state: [state],
                unit: [at === undefined ? -1 : i + 1],
              })),
            },
      waits: wait === undefined ? { at: [], wait: [] } : { at: [30], wait: [wait] },
      visits: { arrived: zeros, left, leftMax: left, unit: inside, from: zeros, end: [] },
    } as unknown as ComponentTrack;
  });
  return { parts, tracks: { components, from: 0 } as unknown as Tracks };
}

/** What is said of the first component at 90 s. */
function say(words: Words, ...given: Given[]): string {
  const { parts, tracks } = all(given);
  return sentence(words, parts, parts[0]!, tracks, 90).replaceAll('\u00a0', ' ');
}

test('a station says what it waits for, and what those do that it waits on', () => {
  const starved: Given[] = [
    { id: 'pack', station: 'starved', wait: { reason: 'unit', on: [1, 2] } },
    { id: 'queue', capacity: 5 },
    { id: 'weld', station: 'down' },
  ];
  assert.equal(say(english, ...starved), 'Waiting for parts, for 1 min 0 s. queue is empty. weld is broken down.');
  assert.equal(say(german, ...starved), 'Wartet auf Teile, seit 1 min 0 s. queue ist leer. weld ist gestört.');
  const stuck = (units: number): string =>
    say(
      english,
      { id: 'cut', station: 'blocked', wait: { reason: 'room', on: [1] } },
      { id: 'queue', units, capacity: 3 },
    );
  assert.equal(stuck(3), 'Stuck: next station full, for 1 min 0 s. queue is full.');
  assert.equal(stuck(2), 'Stuck: next station full, for 1 min 0 s. queue holds 2 of 3.');
  assert.equal(say(english, { id: 'cut', station: 'down' }), 'Broken down, for 1 min 0 s.');
  assert.equal(say(english, { id: 'queue' }), '');
});

test('what a station waits for because of its Line is not called a full station or missing parts', () => {
  const first = (station: StationState, reason: Wait['reason'], ...on: number[]): string =>
    say(
      english,
      { id: 'body', station, on: 1, wait: { reason, on: [1, ...on] } },
      { id: 'final', line: 'running' },
      { id: 'glass', station: 'busy', on: 1 },
    );
  assert.equal(first('starved', 'advance'), 'Waiting for the line to move, for 1 min 0 s.');
  assert.match(first('blocked', 'lineEmpty', 2), /^Waiting for the line to run empty .* glass is still working\.$/);
  assert.match(first('blocked', 'lineChangeover'), /^Waiting for the line to change over, for 1 min 0 s\.$/);
  // One beside the Line names it.
  const beside: Given = { id: 'feed', station: 'blocked', wait: { reason: 'room', on: [1] } };
  assert.match(say(english, beside, { id: 'final', line: 'down' }), /final is broken down\.$/);
});

test('a station that waits for the line to move names what holds the Line up', () => {
  const held = (line: Omit<Given, 'id'>, glass: StationState): string =>
    say(
      english,
      { id: 'body', station: 'held', on: 1, wait: { reason: 'advance', on: [1] } },
      { id: 'final', ...line },
      { id: 'glass', station: glass, on: 1 },
      { id: 'yard', units: 2, capacity: 2 },
      { id: 'seats', station: 'held', on: 1 },
    ).replace('Waiting for the line to move, for 1 min 0 s.', '...');
  assert.equal(
    held({ line: 'overrun', wait: { reason: 'lateStation', on: [2] } }, 'busy'),
    '... glass is still working.',
  );
  assert.equal(held({ line: 'blocked', wait: { reason: 'room', on: [3] } }, 'held'), '... yard is full.');
  assert.equal(held({ line: 'down' }, 'down'), '... glass is broken down.');
  assert.equal(held({ line: 'off' }, 'off'), '... final is off, as planned.');
  assert.equal(held({ line: 'running' }, 'busy'), '...');
});

test('a station that waits for people to repair it holds its Line up', () => {
  const parts = [
    { index: 0, id: 'final', type: 'Line', line: -1, stations: [1], stops: [] },
    { index: 1, id: 'glass', type: 'Machine', line: 0, stations: [], stops: [] },
  ] as unknown as Part[];
  const line = (task: number): string => {
    const track = (state: string, stop: number) => ({ at: [30], state: [state], since: [30], stop: [stop] });
    const none = { line: null, station: null, calendar: null, crew: null, gear: null, waits: { at: [], wait: [] } };
    const components = [
      { ...none, line: track('down', -1) },
      { ...none, station: track('unattended', task) },
    ];
    return sentence(english, parts, parts[0]!, { components, from: 0 } as unknown as Tracks, 90);
  };
  assert.match(line(REPAIR), /glass is waiting for people\.$/);
  // A changeover is one of the Line, not of a station.
  assert.doesNotMatch(line(CHANGEOVER), /glass/);
});

test('an empty Line whose first station waits for the advance waits only for its takt', () => {
  const FOR_A_PART: Wait = { reason: 'unit', on: [1] };
  const empty = (words: Words, feed: Given, wait: Wait): string =>
    say(words, { id: 'final', line: 'empty', wait: FOR_A_PART }, feed, { id: 'body', station: 'starved', on: 0, wait });
  const next: Wait = { reason: 'advance', on: [0] };
  const stuck: Given = { id: 'panels', station: 'blocked', wait: { reason: 'room', on: [2] } };
  assert.equal(empty(english, stuck, next), 'Empty, for 1 min 0 s. The next part enters with the next takt.');
  assert.equal(empty(german, stuck, next), 'Leer, seit 1 min 0 s. Das nächste Teil kommt mit dem nächsten Takt.');
  const buffer = { id: 'rack', units: 1, capacity: 3 };
  assert.match(empty(english, buffer, next), /The next part enters with the next takt\.$/);
  // What lies in the Buffer goes another way, by a condition, or is too little for an Assembly.
  assert.equal(empty(english, buffer, FOR_A_PART), 'Empty, for 1 min 0 s. rack holds 1 of 3.');
  assert.equal(empty(german, buffer, FOR_A_PART), 'Leer, seit 1 min 0 s. rack hat 1 von 3.');
  assert.match(empty(english, { ...buffer, units: 0 }, FOR_A_PART), /rack is empty\.$/);
  assert.match(empty(english, { id: 'panels', station: 'busy' }, FOR_A_PART), /panels is still working\.$/);
});

test('a Line that is down names the station that stops it', () => {
  const said = say(
    english,
    { id: 'final', line: 'down' },
    { id: 'body', station: 'held', on: 0 },
    { id: 'glass', station: 'down', on: 0 },
  );
  assert.match(said, /^Broken down, for 1 min 0 s\. glass is broken down\.$/);
});

test('a stop of its own has its name, and a planned one other words than a breakdown', () => {
  const jam: Given = { id: 'weld', station: 'down', stop: { stop: 'jam' } };
  const tool: Given = { id: 'weld', station: 'stopped', stop: { stop: 'tool-change', planned: true } };
  assert.equal(say(english, jam), 'Broken down: jam, for 1 min 0 s.');
  assert.equal(say(english, tool), 'In a planned stop: tool-change, for 1 min 0 s.');
  assert.equal(say(german, jam), 'Gestört: jam, seit 1 min 0 s.');
  assert.equal(say(german, tool), 'In einem geplanten Halt: tool-change, seit 1 min 0 s.');
  const pack: Given = { id: 'pack', station: 'starved', wait: { reason: 'unit', on: [1] } };
  assert.match(say(english, pack, jam), /weld is broken down: jam\.$/);
  assert.match(say(german, pack, tool), /weld ist in einem geplanten Halt: tool-change\.$/);
});

test('a Line that stands for a planned stop of one station names the station, and otherwise nobody', () => {
  const body: Given = { id: 'body', station: 'held', on: 1, wait: { reason: 'advance', on: [1] } };
  const line: Given = { id: 'final', line: 'stopped' };
  const glass: Given = { id: 'glass', station: 'stopped', on: 1, stop: { stop: 'refill', planned: true } };
  assert.match(say(english, body, line, glass), /glass is in a planned stop: refill\.$/);
  assert.match(say(english, line, { ...glass, on: 0 }), /glass is in a planned stop: refill\.$/);
  // One of the calendar holds all of it.
  assert.match(say(english, body, line, { id: 'glass', station: 'stopped', on: 1 }), /final is in a planned stop\.$/);
});

test('nobody holds the Line up who waits for it in turn', () => {
  const said = say(
    english,
    { id: 'a', station: 'starved', on: 1, wait: { reason: 'advance', on: [1] } },
    { id: 'line', line: 'empty', wait: { reason: 'unit', on: [2] } },
    { id: 'panels', station: 'waiting', wait: { reason: 'room', on: [0] } },
  );
  assert.equal(said, 'Waiting for the line to move, for 1 min 0 s.');
});

/** A station of a Line that has been without work since 30 s, for the reasons given, at 90 s; and its stops and waits. */
function onLine(from: number, waits: ComponentTrack['waits']): { said: string; since: number[] } {
  const parts = [
    { id: 'fluids', index: 0, line: 1, stations: [], stops: [] },
    { id: 'final', index: 1, line: -1, stations: [0], stops: [] },
  ] as unknown as Part[];
  const none = { at: [], wait: [] };
  const state = (name: string) => ({ at: [30], state: [name], since: [30], stop: [-1], working: [true] });
  const components = [
    { station: state('starved'), line: null, calendar: null, crew: null, gear: null, waits },
    { station: null, line: state('running'), calendar: null, crew: null, gear: null, waits: none },
  ] as unknown as ComponentTrack[];
  const said = sentence(english, parts, parts[0]!, { components, from } as unknown as Tracks, 90);
  return {
    said: said.replaceAll('\u00a0', ' '),
    since: lastStops(components[0]!, 90, 8).map(({ time }) => time),
  };
}
const FOR_PARTS: Wait = { reason: 'unit', on: [] };
const FOR_THE_LINE: Wait = { reason: 'advance', on: [1] };

test('the time counts from when the reason began, not the state, and so does the list of stops and waits', () => {
  // The others it waits on may change; the reason stays.
  const wait = [FOR_PARTS, FOR_THE_LINE, { ...FOR_THE_LINE }];
  assert.deepEqual(onLine(0, { at: [30, 80, 85], wait }), {
    said: 'Waiting for the line to move, for 10 s.',
    since: [80, 30],
  });
  assert.deepEqual(onLine(0, { at: [30, 80], wait: [FOR_THE_LINE, FOR_PARTS] }), {
    said: 'Waiting for parts, for 10 s.',
    since: [80, 30],
  });
});

test('a reason that is older than what was read of the recording has lasted longer', () => {
  assert.equal(onLine(50, { at: [50], wait: [FOR_THE_LINE] }).said, 'Waiting for the line to move, for over 40 s.');
  assert.equal(onLine(20, { at: [20], wait: [FOR_PARTS] }).said, 'Waiting for parts, for 1 min 0 s.');
});

test('an empty Line whose first station is down names it, and calls nothing late', () => {
  const line: Given = { id: 'final', line: 'empty', wait: { reason: 'lateStation', on: [1] } };
  assert.equal(
    say(english, line, { id: 'body', station: 'down', on: 0 }),
    'Empty, for 1 min 0 s. body is broken down.',
  );
});

test('of many others the nearest are named', () => {
  const others = ['a', 'b', 'c', 'd', 'e'].map((id): Given => ({ id, station: 'busy' }));
  const text = say(english, { id: 'x', station: 'starved', wait: { reason: 'unit', on: [1, 2, 3, 4, 5] } }, ...others);
  assert.match(text, /a is still .* d is still working\. And 1 more\.$/);
});

test('of the others, too, the reason is said, not only the state', () => {
  // The joint changeover: the printer has not begun its unit, though its state is `blocked`.
  const said = (words: Words): string =>
    say(
      words,
      { id: 'placer', station: 'starved', on: 3, wait: { reason: 'unit', on: [1, 2] } },
      { id: 'gap', capacity: 1 },
      { id: 'printer', station: 'blocked', on: 3, wait: { reason: 'lineEmpty', on: [3, 0] } },
      { id: 'smt', line: 'running' },
    );
  assert.match(said(english), /gap is empty\. printer is waiting for the line to run empty before the changeover\.$/);
  assert.match(said(german), /gap ist leer\. printer wartet, bis die Linie vor dem Umrüsten leer ist\.$/);
  const paced = say(
    english,
    { id: 'cockpit', station: 'starved', on: 2, wait: { reason: 'unit', on: [1] } },
    { id: 'wiring', station: 'starved', on: 2, wait: { reason: 'advance', on: [2] } },
    { id: 'final', line: 'running' },
  );
  assert.match(paced, /wiring is waiting for the line to move\.$/);
});

test('only the last station of a stopped Line says what is full behind it by itself', () => {
  const yard = { id: 'yard', units: 2, capacity: 2 } as const;
  const line = { id: 'line', line: 'blocked', wait: { reason: 'room', on: [1] } } as const;
  const last = say(english, { id: 'final', station: 'held', on: 2, wait: { reason: 'room', on: [1] } }, yard, line);
  assert.equal(last, 'Stuck: next station full, for 1 min 0 s. yard is full.');
  const before = say(english, { id: 'trim', station: 'held', on: 2, wait: { reason: 'advance', on: [2] } }, yard, line);
  assert.equal(before, 'Waiting for the line to move, for 1 min 0 s. yard is full.');
});

test('a station that waits for people names their group, and what they do meanwhile', () => {
  const waits = (words: Words, ...people: NonNullable<Given['people']>): string =>
    say(
      words,
      { id: 'weld', station: 'unattended', stop: { stop: 'jam' }, wait: { reason: 'people', on: [1] } },
      { id: 'fitters', people },
      { id: 'cut', station: 'down' },
    ).replace(/^(Waiting for people|Wartet auf Personal): jam, (for|seit) 1 min 0 s\. /, '');
  assert.equal(waits(english, ['walking', 0], ['free']), 'fitters: 1 on the way or there.');
  assert.equal(waits(english, ['busy', 2]), 'fitters: the only one at work is busy at another station.');
  assert.equal(
    waits(english, ['busy', 2], ['walking', 2], ['off']),
    'fitters: all 2 at work are busy at another station.',
  );
  assert.equal(
    waits(english, ['busy', 2], ['free']),
    'fitters: 1 of 2 free, but more are needed or another task comes first.',
  );
  assert.equal(
    waits(german, ['busy', 2], ['free']),
    'fitters: 1 von 2 frei, aber es braucht mehr, oder eine andere Aufgabe ist vorher dran.',
  );
  assert.equal(waits(english, ['off'], ['off']), 'fitters: nobody is at work.');
  assert.equal(
    waits(english, ['busy', 2], ['missing']),
    'fitters: the only one at work is busy at another station. 1 missing.',
  );
  assert.equal(waits(english, ['missing'], ['missing']), 'fitters: nobody is at work. 2 missing.');
  assert.equal(waits(german, ['missing'], ['missing']), 'fitters: niemand ist da. 2 fehlen.');
  assert.equal(waits(german, ['walking', 0]), 'fitters: 1 unterwegs oder schon da.');
  assert.equal(waits(german, ['off']), 'fitters: niemand ist da.');
  // Of several groups those that come are named, and before that all.
  const either = (...second: NonNullable<Given['people']>): string =>
    say(
      english,
      { id: 'weld', station: 'unattended', wait: { reason: 'people', on: [1, 2] } },
      { id: 'fitters', people: [['off']] },
      { id: 'setters', people: second },
    ).replace(/^Waiting for people, for 1 min 0 s\. /, '');
  assert.equal(either(['walking', 0], ['free']), 'setters: 1 on the way or there.');
  assert.equal(
    either(['busy', 3]),
    'fitters: nobody is at work. setters: the only one at work is busy at another station.',
  );
  // Another that waits on the station says that it waits, not that it is broken down.
  const behind = say(
    english,
    { id: 'pack', station: 'starved', wait: { reason: 'unit', on: [1] } },
    { id: 'weld', station: 'unattended', stop: { stop: 'jam' } },
  );
  assert.match(behind, /weld is waiting for people\.$/);
  assert.equal(say(english, { id: 'fitters', people: [['busy', 0], ['free'], ['free']] }), '1 at a station, 2 free.');
  // Who is missing is said beside who is there.
  const short: Given = { id: 'fitters', people: [['busy', 0], ['free'], ['missing']] };
  assert.equal(say(english, short), '1 at a station, 1 free, 1 missing.');
  assert.equal(say(german, short), '1 an einer Station, 1 frei, 1 fehlt.');
  const sign = (words: Words, ...people: NonNullable<Given['people']>): string | undefined => {
    const { parts, tracks } = all([{ id: 'fitters', people }]);
    return doingAt(words, parts[0]!, tracks, 90)?.brief;
  };
  assert.equal(sign(english, ['busy', 0], ['free'], ['missing']), '1 of 2 free, 1 missing');
  assert.equal(sign(german, ['missing'], ['missing']), '2 fehlen');
  assert.equal(sign(english, ['off'], ['off']), '2 off');
});

test('each task of people has its own name', () => {
  const part = { stops: [{ stop: 'jam' }, { stop: 'dust' }] } as unknown as Part;
  const names = (words: Words): unknown =>
    [REPAIR, CHANGEOVER, LOAD, CYCLE, UNLOAD, 1, -1].map((task) => taskName(words, part, task));
  assert.deepEqual(names(english), ['repair', 'changeover', 'loading', 'work by hand', 'unloading', 'dust', null]);
  assert.deepEqual(names(german), ['Reparatur', 'Umrüsten', 'Beladen', 'Arbeit von Hand', 'Entladen', 'dust', null]);
});

test('a station that waits for equipment names it, and where the units are that have it', () => {
  const waits = (words: Words, ...pieces: NonNullable<Given['pieces']>): string =>
    say(
      words,
      { id: 'load', station: 'unequipped', wait: { reason: 'equipment', on: [1] } },
      { id: 'pallets', pieces },
      { id: 'press', station: 'busy' },
      { id: 'wash', station: 'busy' },
    );
  assert.equal(
    waits(english, ['held', 3], ['held', 2], ['held', 2], ['returning']),
    'Waiting for equipment, for 1 min 0 s. pallets: 3 in use (2 at press, 1 at wash), 1 on the way back.',
  );
  assert.equal(
    waits(german, ['held', 2], ['returning']),
    'Wartet auf Betriebsmittel, seit 1 min 0 s. pallets: 1 in Benutzung (1 an press), 1 auf dem Rückweg.',
  );
  const pallets = (...pieces: NonNullable<Given['pieces']>): string => say(english, { id: 'pallets', pieces });
  assert.equal(pallets(['held', 0], ['returning'], ['free'], ['free']), '1 in use, 1 on the way back, 2 free.');
});

test('equipment names the stations that wait for a piece of it, and no other', () => {
  const { parts, tracks } = all([
    { id: 'pallets', pieces: [['held', 2]] },
    { id: 'load', station: 'unequipped', wait: { reason: 'equipment', on: [0, 4] } },
    { id: 'press', station: 'busy' },
    { id: 'drill', station: 'unequipped', wait: { reason: 'equipment', on: [4] } },
    { id: 'gripper', pieces: [['held', 2]] },
    { id: 'pack', station: 'starved', wait: { reason: 'unit', on: [0] } },
  ]);
  const waits = (gear: number): string[] =>
    whoWants(english, parts, parts[gear]!, tracks, 90).map((row) => row.join(' ').replaceAll('\u00a0', ' '));
  assert.deepEqual(waits(0), ['load 1 min 0 s']);
  assert.deepEqual(waits(4), ['load 1 min 0 s', 'drill 1 min 0 s']);
  // `load` has waited for the pallet all the time, and for the gripper only from 70 s, when that went to another.
  const load = tracks.components[1]!;
  const both: Wait = { reason: 'equipment', on: [0, 4] };
  const pallet: Wait = { reason: 'equipment', on: [0] };
  const then = (at: number[], wait: Wait[]): void => {
    Object.assign(load.waits, { at, wait });
  };
  then([30, 50, 70], [both, pallet, both]);
  assert.deepEqual(waits(0), ['load 1 min 0 s']);
  assert.deepEqual(waits(4), ['load 20 s', 'drill 1 min 0 s']);
  // Read from 40 s on, nobody knows since when it has been so.
  then([40], [both]);
  Object.assign(tracks, { from: 40 });
  assert.match(waits(4)[0]!, /^load over 50/);
});
