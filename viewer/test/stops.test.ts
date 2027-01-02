import assert from 'node:assert/strict';
import { afterEach, test, vi } from 'vitest';
import { lastStops } from '../src/events.ts';
import {
  aboutStop,
  allTogether,
  answerOfDay,
  costOf,
  dayNotes,
  fromBefore,
  hasCosts,
  ifWaiting,
  madeOn,
  marksOfDay,
  momentOfStop,
  stopsOf,
  strike,
  tick,
  titleOfDay,
  tooHigh,
  withoutStruck,
} from '../src/stops.ts';
import type { Day, DayStop, StopCosts } from '../src/stops.ts';
import { delivered, scrapped, sharesSoFar } from '../src/tracks.ts';
import { hourly, momentAt, placeOf } from '../src/run.ts';
import { BlockRecording } from '../src/recording/recording.ts';
import type { Header } from '../src/recording/recording.ts';
import { block } from './block.ts';
import { parse } from 'yaml';
import { german } from '../src/words.de.ts';
import { english } from '../src/words.ts';
import { run } from './run.ts';

const stop = (number: number, station: string, more: Partial<DayStop> = {}): DayStop => ({
  number,
  station,
  reason: 'jam',
  from: `2026-03-17T1${String(number)}:15:00+01:00`,
  lasts: 540,
  cost: { value: 0 },
  ...more,
});

const STOPS = [
  stop(3, 'weld', { cost: { value: 23.9, lower: 22.5, upper: 25.3 } }),
  stop(2, 'saw', { if_waiting: { parts: { value: 14.9, lower: 13.5, upper: 16.3 }, waited: [3, 4] } }),
  stop(4, 'weld', { cost: { value: 8 } }),
  stop(1, 'pack'),
];

const day = (document: Partial<StopCosts> = {}, more: Partial<Day> = {}): Day => ({
  document: {
    day: '2026-03-17',
    from: '2026-03-17T06:00:00+01:00',
    answer: 'explained',
    counted: { parts: 373 },
    replayed: { seeds: [1, 2], parts: 377 },
    missing: { value: 4, lower: 1, upper: 7 },
    usual_gap: { parts: 2.8 },
    ordinary_days: { days: [] },
    stops: STOPS,
    from_before: [],
    not_tried: [],
    still_drawn: [],
    unused_names: [],
    warnings: [],
    ...document,
  },
  begins: 1_296_000,
  struck: [],
  waits: false,
  ...more,
});

test('a stop says what it was and what it cost, and the click on it goes to when it began', () => {
  const [weld, saw, cheap, free] = STOPS as [DayStop, DayStop, DayStop, DayStop];
  assert.equal(titleOfDay(english, day()), 'What each stop cost on 17 Mar 2026');
  assert.equal(titleOfDay(german, day()), 'Was jeder Stillstand gekostet hat, 17.03.2026');
  const about = (one: DayStop): string => aboutStop(english, day(), one).replaceAll('\u00a0', ' ');
  assert.equal(about(weld), 'jam, 13:15, 9 min');
  // A night shift goes on into the next day.
  const late = { ...weld, from: '2026-03-18T02:05:00+01:00' };
  assert.equal(about(late), 'jam, 2026-03-18 02:05, 9 min');
  assert.equal(momentOfStop(day(), weld), 1_296_000 + 7.25 * 3600);
  assert.deepEqual(
    [weld, cheap, free].map((one) => costOf(english, one)),
    ['23.9 ± 1.4', '8', '0'],
  );
  const { cost: _, ...bare } = free;
  assert.deepEqual(
    [english, german].map((words) => costOf(words, bare)),
    ['not tried', 'nicht geprüft'],
  );
  assert.equal(ifWaiting(english, weld), null);
  assert.equal(ifWaiting(english, saw), 'or 14.9 ± 1.4 if stops 3 and 4 waited for its people');
  assert.deepEqual(stopsOf(day(), 'weld'), [weld, cheap]);
});

test('each station has the number of its dearest stop that is not struck out; the dearest of all is lit', () => {
  assert.deepEqual([...marksOfDay(null)], []);
  assert.deepEqual(Object.fromEntries(marksOfDay(day())), {
    weld: { place: 3, leads: true },
    saw: { place: 2, leads: false },
  });
  assert.deepEqual(Object.fromEntries(marksOfDay(day({}, { struck: [2, 3] }))), { weld: { place: 4, leads: false } });
});

test('the answer is the one of the document, also where nothing can be said', () => {
  assert.equal(madeOn(english, day()), 'The line made 373 parts. With the same stops the model makes 377.');
  assert.equal(
    madeOn(english, day({ counted: {}, replayed: { seeds: [] } })),
    'The data do not count what the line made.',
  );
  // The same numbers as in the text of the command.
  assert.equal(
    answerOfDay(english, day()),
    'These stops explain the day. Beside them the line made 4 ± 3 parts less than usual, which may be chance. Usually it makes 2.8 less than the model.',
  );
  assert.match(
    answerOfDay(english, day({ missing: { value: -4, lower: -7, upper: 1 }, usual_gap: { parts: -2 } })),
    /4 ± 5 parts more than usual, .* Usually it makes 2 more than the model\.$/,
  );
  const missing = { value: 31, lower: 24, upper: 38 };
  assert.match(answerOfDay(english, day({ answer: 'missing', missing })), /^31 ± 7 parts are missing/);
  const more = { value: -31, lower: -38, upper: -24 };
  assert.match(
    answerOfDay(german, day({ answer: 'more_than_explained', missing: more })),
    /^Die Linie hat 31 ± 7 Teile/,
  );

  const { missing: _, ...without } = day().document;
  const unsure = (reason: string): Day => ({
    ...day(),
    document: { ...without, answer: 'cannot_tell_yet', reason, ordinary_days: { days: [1, 2] } },
  });
  for (const reason of ['no_orders', 'too_few_days', 'differs', 'not_shown_within', 'no_count', 'max_seconds'])
    for (const words of [english, german]) assert.notEqual(answerOfDay(words, unsure(reason)), words.stops.noAnswer);
  assert.match(answerOfDay(english, unsure('too_few_days')), /the data have 2\.$/);
  assert.equal(answerOfDay(english, unsure('a later reason')), english.stops.noAnswer);
  assert.deepEqual([hasCosts(day()), hasCosts(unsure('differs'))], [true, false]);
});

test('what is struck out says at once that it is being tried, and then what the day makes more', () => {
  assert.equal(withoutStruck(english, day()), null);
  const says = (more: Partial<Day>): string | null => withoutStruck(english, day({}, { struck: [3, 4], ...more }));
  assert.match(says({ waits: true })!, /^The day is shown without stops 3 and 4\. .* being worked out…$/);
  assert.match(says({})!, /could not be worked out\.$/);
  const together = { stops: [3, 4], parts: { value: 40, lower: 38, upper: 42 }, one_by_one: 31.9 };
  const first = 'Without stops 3 and 4 the day makes 40 ± 2 parts more.';
  assert.equal(says({ together }), `${first} One by one they add up to 31.9: one stop hid behind another.`);
  assert.match(says({ together: { ...together, one_by_one: 50 } })!, /wins the same parts\.$/);
  assert.equal(says({ together: { ...together, one_by_one: 40 } }), first);

  assert.equal(allTogether(english, day()), null);
  const all = { stops: [1, 2, 3, 4], parts: { value: 40 } };
  assert.equal(allTogether(english, day({ all_together: all })), 'All stops together cost 40 parts.');
});

test('the notes say what one has to know of the costs', () => {
  const told = dayNotes(
    english,
    day({
      still_drawn: [
        { station: 'saw', stops: ['jam'] },
        { station: 'saw', stops: ['blade'] },
      ],
      unused_names: [{ entity: 'Weld 1', signal: 'no wire' }],
      warnings: [{ message: 'two stops overlap' }],
    }),
  );
  assert.equal(told.length, 4);
  assert.match(told[0]!, /Weld 1: no wire/);
  assert.match(told[1]!, /over 2 runs/);
  assert.match(told[2]!, /some at saw are drawn/);
  assert.equal(told[3], 'two stops overlap');
  assert.deepEqual(dayNotes(english, day({ stops: [] })), []);

  // Why some have no cost: where nothing can be said at all the answer says it.
  const not_tried = [
    { reason: 'max_stops', stops: [1] },
    { reason: 'max_seconds', stops: [2, 4] },
  ];
  assert.deepEqual(dayNotes(english, day({ stops: [], not_tried })), [
    '1 stop was not tried, as the shortest. --max-stops tries more.',
    '2 stops were not tried before the time ran out. --max-seconds gives more.',
  ]);
  assert.deepEqual(dayNotes(english, day({ stops: [], not_tried, answer: 'cannot_tell_yet' })), []);
  // At a station: only where one of its stops has a cost.
  const { cost: _, ...bare } = STOPS[3]!;
  assert.deepEqual([tooHigh(english, day(), [STOPS[0]!]).length, tooHigh(english, day(), [bare]).length], [1, 0]);
  assert.deepEqual(
    [english.stops.list(7, true), english.stops.list(7, false)],
    ['7 stops, and the parts each cost', '7 stops'],
  );
});

test('a stop from before the day is named, as it is played and has no cost', () => {
  const late = { station: 'weld', reason: 'jam', from: '2026-03-16T21:50:00+01:00', lasts: 2400 };
  const told = day({ from_before: [late] });
  assert.deepEqual(fromBefore(english, told), [
    'At weld, jam began before this day, at 2026-03-16 21:50, and went on into it. It is played, and is in neither the costs nor their sum.',
  ]);
  assert.match(fromBefore(german, told, 'weld')[0]!, /^An weld begann jam vor diesem Tag, 2026-03-16 21:50 Uhr/);
  assert.deepEqual(fromBefore(english, told, 'saw'), []);
});

afterEach(() => vi.unstubAllGlobals());

test('the page asks for changes, not for all that is struck out', async () => {
  const asked: unknown[] = [];
  vi.stubGlobal('fetch', (path: string, { method, body }: RequestInit) => {
    asked.push([path, method, body]);
    return Promise.resolve({ ok: asked.length === 1 });
  });
  // Without the tick the day is played without the stop, with it again.
  const [weld] = STOPS as [DayStop];
  assert.equal(await strike(tick(weld, false)), true);
  assert.equal(await strike(tick(weld, true)), false, 'refused');
  assert.deepEqual(asked, [
    ['without', 'PUT', '{"out":[3],"back":[]}'],
    ['without', 'PUT', '{"out":[],"back":[3]}'],
  ]);
  // The program is gone: the line above the drawing says so.
  const warn = vi.spyOn(console, 'warn').mockReturnValue();
  vi.stubGlobal('fetch', () => Promise.reject(new Error('gone')));
  assert.equal(await strike({ out: [], back: [3] }), false);
  assert.equal(warn.mock.calls.length, 1);
});

test('shown from a later moment on, counts, shares, stops and the strip begin there', () => {
  const [whole, late] = [run(), run()];
  late.showFrom(14);
  for (const recording of [whole, late]) while (recording.survey());
  // Of the breakdown from 10 to 15 one second is left, and it did not begin in what is shown.
  assert.ok(Math.abs(late.overview.lost[1]! - 1) < 1e-6);
  assert.deepEqual([whole.overview.stops.length, late.overview.stops.length], [1, 0]);

  const share = (recording: typeof late, time: number): number[] => {
    const tracks = recording.at(time)!;
    const { busy, down, starved } = sharesSoFar(tracks, tracks.components[1]!, time);
    return [busy, down, starved].map((x) => Math.round(x * 1000) / 1000);
  };
  assert.deepEqual(share(late, 14), [0, 0, 0]);
  assert.deepEqual(share(late, 34), [0.6, 0.05, 0.35]);
  const tracks = late.at(34)!;
  assert.equal(delivered(tracks.components[2]!, 34), 1);
  assert.deepEqual(
    lastStops(tracks.components[1]!, 34, 8, late.from).map(({ time }) => time),
    [27],
  );

  // What was delivered before does not count.
  const later = run();
  later.showFrom(40);
  assert.equal(delivered(later.at(50)!.components[2]!, 50), 0);
  assert.equal(delivered(whole.at(50)!.components[2]!, 50), 1);
});

test('what was scrapped before the day does not count', () => {
  const doc = parse(`
components:
  - {id: source, type: Source}
  - {id: check, type: Inspection, cycle_time: 1s, scrap_rate: 50%}
  - {id: sink, type: Sink}
flow: [[source, check, sink]]
model: {name: x}
`) as Header['doc'];
  const recording = (): BlockRecording => {
    const made = new BlockRecording({
      run: 1,
      file: 'x.yaml',
      seed: 1,
      horizon: 600,
      doc,
      states: [[], [], []],
      variants: [],
      materials: [],
      orders: [],
    });
    made.add(block(0, 0, 200, [{}, {}, {}], []));
    made.add(block(1, 200, 400, [{}, { scrapped: 3 }, {}], []));
    made.add(block(2, 400, 600, [{}, { scrapped: 5 }, {}], []));
    return made;
  };
  const scrap = (of: BlockRecording): number => scrapped(of.at(500)!.components[1]!, 500);
  const late = recording();
  late.showFrom(300);
  assert.deepEqual([scrap(recording()), scrap(late)], [5, 2]);
});

test('a recording that ended before the day shows none of the days before', () => {
  const cut = run();
  cut.showFrom(70);
  assert.deepEqual([cut.at(60), cut.at(70), cut.peek(30)], [null, null, null]);
  const justNot = run();
  justNot.showFrom(60);
  assert.equal(justNot.at(60), null);
  justNot.complete = false;
  assert.notEqual(justNot.at(60), null);
  const whole = run();
  assert.notEqual(whole.at(60), null);
});

test('the bar of time and the strip go from the start of the day to its end, and the rate counts from there', () => {
  const shown = { from: 1000, horizon: 3000 };
  assert.deepEqual(
    [1000, 1500, 3000].map((time) => placeOf(shown, time)),
    [0, 0.25, 1],
  );
  assert.deepEqual(
    [-1, 0, 0.25, 2].map((place) => momentAt(shown, place)),
    [1000, 1000, 1500, 3000],
  );
  assert.equal(placeOf({ horizon: 0 }, 0), 0);
  assert.deepEqual([hourly(3, shown, 1600), hourly(3, shown, 1900), hourly(3, {}, 1800)], [null, 12, 6]);
});
