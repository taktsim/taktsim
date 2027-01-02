import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'vitest';
import { NO_KIND } from '../src/result.ts';
import type { Metric, Result, ShiftResult, Value } from '../src/result.ts';
import { aboutOf, averageOf, cellOf, dateOf, factorsOf, headsOf, notesOf, readResults, shown } from '../src/results.ts';
import type { Results } from '../src/results.ts';
import { german } from '../src/words.de.ts';
import { english } from '../src/words.ts';
import type { Words } from '../src/words.ts';
import { read, referenceModels } from './models.ts';

const model = read(readFileSync(new URL('results-by-hand.yaml', import.meta.url), 'utf8'));
const over = { from: '0s', to: '12h' };
/** When it ends, in seconds. */
const END = 43_200;
const exact = { kind: 'none', reason: 'no_random_draws' };
const row = (value: number, labels?: Record<string, string>, ...more: Value['accuracy'][number][]): Value => ({
  value,
  ...(labels === undefined ? {} : { labels }),
  accuracy: [exact, ...more],
});
const metric = (name: string, unit: string, values: readonly Value[], observables?: readonly string[]): Metric => ({
  name,
  unit,
  over,
  values,
  ...(observables === undefined ? {} : { observables }),
});
const inside = { kind: 'censored', units_inside: 1 };
const resource = 'press';
const times = metric(
  'lead_time(out)',
  's',
  [row(3450, { statistic: 'mean' }, inside), row(4800, { statistic: 'p90' }, inside)],
  ['lead_time(out)'],
);
const stops = (...[all, jam, tool]: [number, number, number]): Metric =>
  metric(
    'stops(press)',
    'stops',
    [row(all), row(jam, { resource, stop: 'jam' }), row(tool, { resource, stop: 'tool' })],
    ['stops(press)'],
  );
const shift = (calendar: string, name: string, whole: boolean, metrics: readonly Metric[]): ShiftResult => ({
  calendar,
  shift: name,
  date: '2026-03-02',
  whole,
  metrics,
  unreported: metrics.includes(times) ? [] : [{ observable: 'lead_time(out)', reason: 'undefined' }],
});

/** What `taktsim run` says of the model, computed by hand in its file. */
const BY_HAND: Result = {
  metrics: [
    times,
    metric('oee(press)', 'share', [
      row(0.875, { factor: 'availability', resource }),
      row(16 / 21, { factor: 'performance', resource }),
      row(1, { factor: 'quality', resource }),
      row(2 / 3, { factor: 'oee', resource }),
    ]),
    metric('stop_length(press)', 's', [
      row(1800, { resource, statistic: 'mean', stop: 'tool' }),
      row(1800, { resource, statistic: 'max', stop: 'tool' }),
    ]),
    metric('stop_share(press)', 'share', [
      row(0.125),
      row(0, { resource, stop: 'jam' }),
      row(0.125, { resource, stop: 'tool' }),
    ]),
    stops(2, 0, 2),
  ],
  shifts: [
    shift('press-time', 'day', true, [times, stops(2, 0, 2)]),
    shift('crew', 'early', true, [times, stops(2, 0, 2)]),
    shift('crew', 'late', false, [stops(0, 0, 0)]),
  ],
  unreported: [],
};

/** The texts of the results, with plain spaces. */
function told(words: Words, results: Results): string[] {
  const heads = headsOf(words, model, results.columns);
  return [
    ...[...results.leadTimes.values()].map(({ sink, average }) => `${sink}: ${shown(words, 's', average)}`),
    ...[...results.oee.values()].map(
      (oee) => `${oee.station}: ${shown(words, 'share', oee.oee)}; ${factorsOf(words, oee)}`,
    ),
    ...[...results.losses].flatMap(([id, losses]) =>
      losses.map((loss) =>
        [
          `${id}, ${loss.name ?? words.results.all}: ${shown(words, 'share', loss.share)}`,
          ...(loss.count === undefined ? [] : [shown(words, 'stops', loss.count)]),
          ...(loss.average === undefined ? [] : [averageOf(words, loss)]),
        ].join('; '),
      ),
    ),
    ...[...results.shifts].flatMap(([calendar, shifts]) =>
      shifts.map((one) =>
        [
          `${calendar}, ${one.shift}, ${dateOf(words, model, one)}`,
          ...one.cells.map((cell, i) => `${heads[i]!} ${cellOf(words, results.columns[i]!, cell)}`),
        ].join('; '),
      ),
    ),
  ].map((text) => text.replaceAll('\u00a0', ' '));
}

test('each value is the one of the run, and one that it does not have is missing, never 0', () => {
  const results = readResults(model, BY_HAND, END);
  const day =
    'out: time from start to finish 57 min 30 s; out: time from start to finish, 90 % of parts within 1 h 20 min; ' +
    'press: number of stops 2; press: number of stops, jam 0; press: number of stops, tool 2';
  assert.deepEqual(told(english, results), [
    'out: 57 min 30 s',
    'press: 67 %; availability 88 % · performance 76 % · quality 100 %',
    'press, all together: 12 %; 2',
    'press, tool: 12 %; 2; 30 min',
    'press, jam: 0 %; 0; no value: it never came',
    `press-time, day, Mon 2 Mar; ${day}`,
    `crew, early, Mon 2 Mar; ${day}`,
    'crew, late, Mon 2 Mar, in part; out: time from start to finish no value: nothing happened that it could measure; ' +
      'out: time from start to finish, 90 % of parts within no value: nothing happened that it could measure; ' +
      'press: number of stops 0; press: number of stops, jam 0; press: number of stops, tool 0',
  ]);
  assert.equal(told(german, results)[4], 'press, jam: 0 %; 0; kein Wert: kam nie vor');
  assert.equal(
    aboutOf(english, results),
    'Over the whole run, not up to the moment shown. The model draws no random numbers, so every run gives these numbers.',
  );
  assert.deepEqual(notesOf(english, results), [
    'Time from start to finish, on average: leaves out the 1 part still inside at the end.',
  ]);
  assert.deepEqual(notesOf(english, results, 'press'), []);
});

test('a run without any result has no number at all', () => {
  const nothing = told(english, readResults(model, { metrics: [] }, END));
  assert.deepEqual(nothing, [
    'out: no value',
    'press: no value; availability no value · performance no value · quality no value',
    'press, all together: no value; no value',
    'press, jam: no value; no value; no value',
    'press, tool: no value; no value; no value',
  ]);
});

test('a recorded stop without a reason has a row of its own, also beside kinds of the model', () => {
  const found = readResults(
    model,
    {
      metrics: [
        metric('stop_share(press)', 'share', [row(0.05, { stop: 'jam' }), row(0.1, { stop: NO_KIND })]),
        metric('stops(press)', 'stops', [row(1, { stop: 'jam' }), row(3, { stop: NO_KIND })]),
      ],
    },
    END,
  );
  const press = found.losses.get('press')!;
  assert.deepEqual(
    press.map(({ name, share, count }) => [name, share, count]),
    [
      [null, null, null],
      [NO_KIND, 0.1, 3],
      ['jam', 0.05, 1],
      ['tool', null, null],
    ],
  );
  const columns = [{ metric: 'stop_share(press)', unit: 'share', labels: { stop: NO_KIND } }];
  assert.match(headsOf(english, model, columns)[0]!, /, of no kind$/);
  assert.match(headsOf(german, model, columns)[0]!, /, ohne Art$/);
});

test('only a stop that the whole run does not have never came', () => {
  const lengths = (share: number | null, count: number, warm_up?: Result['warm_up']): string[] => {
    const losses = share === null ? [] : [metric('stop_share(press)', 'share', [row(share, { stop: 'jam' })])];
    const result = { metrics: [...losses, metric('stops(press)', 'stops', [row(count, { stop: 'jam' })])] };
    const all = readResults(model, warm_up === undefined ? result : { ...result, warm_up }, END).losses.get('press')!;
    const jam = all.find(({ name }) => name === 'jam')!;
    return [averageOf(english, jam), averageOf(german, jam)];
  };
  const never = ['no value: it never came', 'kein Wert: kam nie vor'];
  const noneEnded = ['no value: none ended in this time', 'kein Wert: in dieser Zeit ging keiner zu Ende'];
  assert.deepEqual(lengths(0, 0), never);
  assert.deepEqual(lengths(null, 0), never);
  assert.deepEqual(lengths(0, 0, { length: '0s' }), never);
  assert.deepEqual(lengths(0.1, 1), noneEnded);
  // It may have come in the warm-up, or have begun there and still go on.
  assert.deepEqual(lengths(0, 0, { length: '4h' }), noneEnded);
  assert.deepEqual(lengths(null, 0, { length: '4h' }), noneEnded);
  assert.deepEqual(lengths(1, 0, { length: '4h' }), noneEnded);
});

test('with a warm-up the results say which stretch of the run they are about', () => {
  // Whatever the document has: that of a saved page can have no metric but the number of stops.
  const about = (warm_up?: Result['warm_up']): string =>
    aboutOf(english, readResults(model, { metrics: [], ...(warm_up === undefined ? {} : { warm_up }) }, 28 * 3600))
      .replaceAll('\u00a0', ' ')
      .replace(english.noErrorBar, '…');
  assert.equal(
    about({ length: '4h' }),
    'From 4 h to 28 h of the run, not up to the moment shown. What came before is the warm-up, as the model says, and left out. …',
  );
  assert.match(about({ length: '14688s', mser5: { deleted_batches: 34 } }), /^From 4 h 5 min .*, found in this run, /);
  const whole = 'Over the whole run, not up to the moment shown. …';
  assert.equal(about({ length: '0s', mser5: { deleted_batches: 0 } }), whole);
  assert.equal(about(), whole);
  assert.equal(about({ length: '28h', mser5: {} }), `${english.results.tooShort} …`);
  const longer = { metrics: [], warm_up: { length: '4h', mser5: { deleted_batches: 9, at_search_limit: true } } };
  assert.deepEqual(notesOf(english, readResults(model, longer, END)), [english.results.mayBeLonger]);
});

test('what makes a value uncertain is said of all stations, and of each', () => {
  const line = referenceModels.get('line_20.yaml')!;
  const stations = line.parts.filter(({ type }) => type === 'Machine').map(({ id }) => id);
  const ideal = { kind: 'ideal_time_not_stated' };
  const results = readResults(
    line,
    {
      metrics: stations.map((id, i) =>
        metric(`oee(${id})`, 'share', [
          row(1, { factor: 'performance', resource: id }, ideal),
          row(1, { factor: 'quality', resource: id }, ...(i < 2 ? [{ kind: 'censored', units_inside: i + 1 }] : [])),
        ]),
      ),
      unreported: [{ observable: 'lead_time(sink)', reason: 'not_computed' }],
    },
    END,
  );
  const [unjudged, average, unreported] = notesOf(english, results);
  assert.equal(unjudged, 'Quality leaves out the parts not yet inspected at the end: machine-1 (1), machine-2 (2).');
  assert.match(average!, /^No ideal cycle time is stated for machine-1, .*, machine-5 and 4 others\. /);
  assert.equal(unreported, 'Not reported: lead_time(sink): not computed.');
  assert.deepEqual(notesOf(english, results, 'machine-7'), [english.results.ownAverage('machine-7')]);
});

test('without anything declared a shift shows what each Sink got an hour, and names that are alike are told apart', () => {
  const sink = (name: string, labels?: Record<string, string>): Metric =>
    metric(name, 'items/s', [{ value: 0.0152, accuracy: [], ...(labels === undefined ? {} : { labels }) }]);
  const columns = (...metrics: Metric[]): string[] =>
    headsOf(english, model, readResults(model, { metrics }, END).columns);
  assert.deepEqual(columns(sink('throughput(out)'), sink('wip()')), ['out: parts per hour']);
  assert.deepEqual(columns(sink('throughput(out)', { variant: 'red' })), ['out: parts per hour, red']);
  const ofOrder = { ...sink('order_on_time()'), observables: ['order_on_time()'] };
  assert.deepEqual(columns(ofOrder, sink('throughput(out)')), ['out: parts per hour']);
  const declared = (name: string, labels: Record<string, string>): Metric => ({
    ...sink(name, labels),
    observables: [name],
  });
  assert.deepEqual(
    columns(
      sink('throughput(out)'),
      declared('order_on_time()', { order: 'a' }),
      declared('state_shares(press)', { resource, state: 'down' }),
      declared('state_shares(crew)', { resource: 'crew', state: 'off' }),
      declared('oee(press)', { resource, factor: 'oee' }),
      declared('utilization(press)', {}),
      declared('wip(a)', {}),
      declared('wip(a)', {}),
    ),
    ['press: broken down', 'crew: planned time off', 'press: OEE', 'utilization(press)', 'wip(a)', 'wip(a)'],
  );
});

test('the lengths of stops are named as the run names them', () => {
  const lengths = metric(
    'stop_length(press)',
    's',
    ['mean', 'max'].map((statistic) => row(1800, { resource, stop: 'tool', statistic })),
    ['stop_length(press)'],
  );
  const { columns } = readResults(model, { metrics: [lengths] }, END);
  assert.deepEqual(headsOf(english, model, columns), [
    'press: average length of a stop, tool',
    'press: longest stop, tool',
  ]);
  assert.deepEqual(headsOf(german, model, columns), [
    'press: mittlere Dauer eines Stillstands, tool',
    'press: längster Stillstand, tool',
  ]);
});

test('the stations that stopped a Line are listed like its stops, without a number of them', () => {
  const line = referenceModels.get('paced_line.yaml')!;
  const share = (value: number, station?: string): Value => row(value, station === undefined ? undefined : { station });
  const results = readResults(
    line,
    {
      metrics: [metric('stop_share(final)', 'share', [share(0.07), share(0.01, 'glass'), share(0.05, 'marriage')])],
    },
    END,
  );
  assert.deepEqual(
    results.losses.get('final')!.map(({ name, share: of, count }) => [name, of, count]),
    [
      [null, 0.07, undefined],
      ['marriage', 0.05, undefined],
      ['glass', 0.01, undefined],
    ],
  );
});
