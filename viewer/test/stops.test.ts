import assert from 'node:assert/strict';
import { afterEach, test, vi } from 'vitest';
import { lastStops } from '../src/events.ts';
import {
  aboutStop,
  allTogether,
  answerOfDay,
  costOf,
  dayNotes,
  hasCosts,
  ifWaiting,
  madeOn,
  marksOfDay,
  momentOfStop,
  stopsOf,
  strike,
  titleOfDay,
  withoutStruck,
} from '../src/stops.ts';
import type { Day, DayStop, StopCosts } from '../src/stops.ts';
import { delivered, sharesSoFar } from '../src/tracks.ts';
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
    ordinary_days: { days: [] },
    stops: STOPS,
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
  assert.equal(titleOfDay(german, day()), 'Was jeder Halt gekostet hat, 17.03.2026');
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
  assert.match(answerOfDay(english, day()), /^These stops explain the day/);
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
  for (const reason of ['too_few_days', 'differs', 'not_shown_within', 'no_count', 'max_seconds'])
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
});

afterEach(() => vi.unstubAllGlobals());

test('the page asks for changes, not for all that is struck out', async () => {
  const asked: unknown[] = [];
  vi.stubGlobal('fetch', (path: string, { method, body }: RequestInit) => {
    asked.push([path, method, body]);
    return Promise.resolve();
  });
  await strike({ out: [3], back: [] });
  assert.deepEqual(asked, [['without', 'PUT', '{"out":[3],"back":[]}']]);
  // The program is gone: the line above the drawing says so.
  const warn = vi.spyOn(console, 'warn').mockReturnValue();
  vi.stubGlobal('fetch', () => Promise.reject(new Error('gone')));
  await strike({ out: [], back: [3] });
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
