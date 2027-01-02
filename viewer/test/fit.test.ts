import assert from 'node:assert/strict';
import { test } from 'vitest';
import {
  allowedOf,
  answerOf,
  checksOf,
  fitNotes,
  gapOf,
  measuredOf,
  missesOf,
  saidOf,
  signOf,
  simulatedOf,
  titleOf,
  verdictOf,
  whatOf,
} from '../src/fit.ts';
import type { Check, Fit, FitPart } from '../src/fit.ts';
import { german } from '../src/words.de.ts';
import { english } from '../src/words.ts';
import { read } from './models.ts';

const model = read(`
format: "1.0"
model: {name: m}
experiment: {type: terminating, horizon: 8h}
components:
  - {id: in, type: Source}
  - {id: cut, type: Machine, cycle_time: 50s}
  - {id: weld, type: Machine, cycle_time: 50s}
  - {id: out, type: Sink}
flow: [[in, cut, weld, out]]
`);

const side = (value?: number, half?: number, kind = 'interval'): Check['simulated'] => ({
  ...(value === undefined ? {} : { value }),
  accuracy: [{ kind, ...(half === undefined ? {} : { interval: { half_width: half } }) }],
});

const check = (metric: string, verdict: string, more: Partial<Check> = {}): Check => ({
  metric,
  row: {},
  unit: 'items/s',
  data: { entity: 'Line', signal: 'good' },
  simulated: side(0.02, 0.0005),
  measured: side(0.015, 0.0004),
  threshold: { relative: 0.05, value: 0.00075 },
  verdict,
  ...more,
});

const part = (checks: readonly Check[], more: Partial<FitPart> = {}): FitPart => ({
  which: 'compared',
  periods: 3,
  shifts: false,
  runs: 20,
  checks,
  notes: [],
  ...more,
});

const plain = (text: string): string => text.replaceAll('\u00a0', ' ');

test('the values come in the order of what needs work, and those of a component alone', () => {
  const some = part([
    check('throughput(out)', 'agrees'),
    check('state_shares(weld)', 'cannot_tell_yet'),
    check('oee(weld)', 'not_judged'),
    check('lead_time(out)', 'differs'),
  ]);
  const metrics = (checks: readonly Check[]): string[] => checks.map(({ metric }) => metric);
  assert.deepEqual(metrics(checksOf(some)), ['lead_time(out)', 'oee(weld)', 'state_shares(weld)', 'throughput(out)']);
  assert.deepEqual(metrics(checksOf(some, 'out')), ['lead_time(out)', 'throughput(out)']);
  assert.deepEqual(checksOf(some, 'cut'), []);
  // One of a later version is never lost.
  assert.equal(verdictOf(check('oee(weld)', 'new')), 'not_judged');
});

test('each verdict has its own sign, and a component is marked only where a value does not match', () => {
  const signs = ['differs', 'not_judged', 'cannot_tell_yet', 'agrees'].map((verdict) => signOf(check('x(a)', verdict)));
  assert.deepEqual(
    signs.map(({ place }) => place),
    ['≠', '–', '?', '='],
  );
  assert.deepEqual(
    signs.map(({ leads }) => leads),
    [true, false, false, false],
  );
  const parts = [
    part([check('throughput(out)', 'agrees'), check('oee(cut)', 'cannot_tell_yet')]),
    part([check('throughput(out)', 'differs'), check('oee(weld)', 'differs')]),
  ];
  assert.deepEqual([...missesOf({ parts }).keys()], ['out', 'weld']);
  assert.equal(missesOf(null).size, 0);
  assert.equal(missesOf({ other_line: true }).size, 0);
});

test('a value has the name that the results have', () => {
  const name = (metric: string, row: Check['row'] = {}, words = english): string => {
    const one = check(metric, 'agrees', { row });
    return whatOf(words, model, part([one]), one);
  };
  assert.equal(name('throughput(out)'), 'parts per hour');
  assert.equal(name('state_shares(weld)', { states: ['busy', 'blocked'] }), 'working or stuck: next station full');
  assert.equal(name('state_shares(weld)', { states: ['down', 'idle'] }, german), 'gestört oder frei');
  assert.equal(name('oee(weld)', { factor: 'oee' }), 'OEE');
  assert.equal(name('oee(weld)', { factor: 'availability' }, german), 'Verfügbarkeit');
  assert.equal(
    name('stop_length(weld)', { statistic: 'max', label: 'stop=jam' }),
    `${english.results.longestStop}, jam`,
  );
  assert.equal(name('order_completion()', { label: 'order=W10-1' }), 'order W10-1 finished after');
  assert.equal(name('a_new_one(weld)'), 'a_new_one(weld)');
});

test('the same value against two columns of data says which', () => {
  const [one, other] = [
    check('throughput(out)', 'agrees'),
    check('throughput(out)', 'differs', { data: { entity: 'PLC', signal: 'count' } }),
  ];
  const both = part([one, other, check('throughput(out)', 'agrees', { row: { label: 'type=A' } })]);
  assert.equal(whatOf(english, model, both, one), 'parts per hour, data: Line good');
  assert.equal(whatOf(english, model, both, other), 'parts per hour, data: PLC count');
  assert.equal(whatOf(english, model, both, both.checks[2]!), 'parts per hour, A');
});

test('a value that is not told yet, or could not be checked, says why', () => {
  const said = (verdict: string, more: Partial<Check>, words = english): string =>
    saidOf(words, check('throughput(out)', verdict, more));
  assert.equal(said('agrees', {}), 'matches');
  assert.equal(said('differs', { gap_beyond_threshold: true }), 'doesn’t match');
  assert.equal(said('cannot_tell_yet', { reason: 'not_shown_within' }), 'can’t tell yet');
  assert.equal(
    said('cannot_tell_yet', { reason: 'not_shown_within', gap_beyond_threshold: true }, german),
    'noch nicht zu sagen: Abweichung größer als erlaubt',
  );
  assert.equal(
    said('not_judged', { reason: 'no_measured_value', next_step: { needs: ['matching_entity'] } }),
    'couldn’t check: the data have no row of its entity and signal',
  );
  // What a program of a later version needs is not known here, but why is.
  assert.equal(
    said('not_judged', { reason: 'too_few_readings', next_step: { needs: ['more_periods'] } }),
    'couldn’t check: too few readings',
  );
  assert.equal(said('not_judged', { reason: 'some_new_reason' }), 'couldn’t check: some new reason');
});

test('both values, the gap and what is allowed have the digits that their errors leave', () => {
  const of = (one: Check, words = english): string[] =>
    [simulatedOf, measuredOf, gapOf, allowedOf].map((text) => plain(text(words, one)));
  const gap = { value: 0.005, half_width: 0.0006 };
  assert.deepEqual(of(check('throughput(out)', 'differs', { gap })), [
    '72.0 ± 1.8',
    '54.0 ± 1.4',
    '+18 ± 2',
    '3 (5 %)',
  ]);
  const share = check('state_shares(weld)', 'differs', {
    unit: 'share',
    simulated: side(0.064, 0.004),
    measured: side(0.25, 0.06),
    gap: { value: -0.186, half_width: 0.09 },
    threshold: { value: 0.025 },
  });
  assert.deepEqual(of(share, german), ['6,4 ± 0,4 %', '25 ± 6 %', '-19 ± 9 %', '2,5 %']);
  const time = check('lead_time(out)', 'not_judged', {
    unit: 's',
    simulated: side(300),
    measured: side(),
    threshold: { relative: 0.125 },
  });
  assert.deepEqual(of(time), ['5 min', 'no value', 'no value', '12.5 % of the measured value']);
});

test('a gap that computing leaves, or none, has no sign and no error', () => {
  const gap = (value: number, half_width?: number): string =>
    plain(
      gapOf(
        english,
        check('state_shares(weld)', 'agrees', {
          unit: 'share',
          gap: half_width === undefined ? { value } : { value, half_width },
        }),
      ),
    );
  assert.equal(gap(0), '0 %');
  assert.equal(gap(0, 0), '0 %');
  assert.equal(gap(0.0001, 0.03), '0 ± 3 %');
  assert.equal(gap(0.2), '+20 %');
  assert.equal(gap(-0.2), '-20 %');
});

test('what was allowed keeps the digits that somebody wrote', () => {
  const allowed = (relative: number): string =>
    plain(allowedOf(english, check('throughput(out)', 'agrees', { threshold: { relative } })));
  for (const [relative, text] of [
    [0.05, '5'],
    [0.025, '2.5'],
    [0.0725, '7.25'],
    [0.3, '30'],
    [0.07, '7'],
  ] as const)
    assert.equal(allowed(relative), `${text} % of the measured value`);
});

test('a list says which periods it is of and how many of its values do not match', () => {
  const checks = [check('throughput(out)', 'differs'), check('oee(weld)', 'agrees')];
  const title = (more: Partial<FitPart>, some = checks, words = english): string =>
    titleOf(words, part(some, more), some);
  assert.equal(title({}), 'Compared, 3 periods: 1 of 2 doesn’t match');
  assert.equal(title({ which: 'held_out', shifts: true, periods: 1 }, []), 'Kept back from the fit, 1 shift');
  assert.equal(title({ which: 'fitted' }, [checks[1]!], german), 'Daran angepasst, 3 Zeiträume');
});

test('a list says the first and the last day of its periods', () => {
  const title = (first: string, last: readonly string[], words = english): string =>
    titleOf(words, part([], { first, last }), []);
  const shift = (day: string): string[] => [`${day}T06:00:00+01:00`, `${day}T14:00:00+01:00`];
  assert.equal(title('2026-03-12T06:00:00+01:00', shift('2026-03-15')), 'Compared, 3 periods (12 to 15 Mar 2026)');
  assert.equal(
    title('2026-03-02T06:00:00+01:00', shift('2026-03-05'), german),
    'Verglichen, 3 Zeiträume (02. bis 05.03.2026)',
  );
  const days = (first: string, last: readonly string[], words = english): string =>
    /\((.*)\)$/.exec(title(first, last, words))![1]!;
  assert.equal(days('2026-02-27T06:00:00Z', shift('2026-03-02')), '27 Feb to 2 Mar 2026');
  assert.equal(days('2026-02-27T06:00:00Z', shift('2026-03-02'), german), '27.02. bis 02.03.2026');
  assert.equal(days('2025-12-30T06:00:00Z', shift('2026-01-02')), '30 Dec 2025 to 2 Jan 2026');
  assert.equal(days('2025-12-30T06:00:00Z', shift('2026-01-02'), german), '30.12.2025 bis 02.01.2026');
  assert.equal(days('2026-03-02T06:00:00Z', shift('2026-03-02')), '2 Mar 2026');
  assert.equal(days('2026-03-02T06:00:00Z', shift('2026-03-02'), german), '02.03.2026');
  // A night shift and a day of 24 hours belong to the day on which they start, also where the offset moves the date.
  assert.equal(
    days('2026-03-02T00:30:00+05:00', ['2026-03-04T22:00:00+05:00', '2026-03-05T06:00:00+05:00']),
    '2 to 4 Mar 2026',
  );
  assert.equal(days('2026-03-02T06:00:00Z', ['2026-03-04T06:00:00Z', '2026-03-05T06:00:00Z']), '2 to 4 Mar 2026');
  // Weeks end on a Sunday, also the one in which the clocks change.
  assert.equal(
    days('2026-03-16T00:00:00+01:00', ['2026-03-23T00:00:00+01:00', '2026-03-30T00:00:00+02:00']),
    '16 to 29 Mar 2026',
  );
  const week = (from: string, to: string): string => days(`${from}:00+01:00`, [`${from}:00+01:00`, `${to}:00+01:00`]);
  assert.equal(week('2026-03-02T06:00', '2026-03-09T06:00'), '2 to 8 Mar 2026');
  // From the night shift of Sunday to the late shift of Friday.
  assert.equal(week('2026-03-01T22:00', '2026-03-06T22:00'), '1 to 6 Mar 2026');
  assert.equal(week('2026-03-02T22:00', '2026-03-04T14:00'), '2 to 4 Mar 2026');
  assert.equal(title('a day', ['another', 'later']), 'Compared, 3 periods');
});

test('a calibration says its verdict, and what kind of it', () => {
  const answer = (verdict: string, more: Partial<Fit> = {}, words = english): string =>
    answerOf(words, { verdict, parts: [], ...more });
  const say = english.fit;
  for (const verdict of ['calibrated', 'partially_calibrated', 'rejected', 'cannot_tell_yet'])
    assert.ok(say.calibration[verdict], verdict);
  assert.equal(answer('calibrated'), say.calibration['calibrated']);
  assert.equal(answer('partially_calibrated', { reason: 'reaches_limit' }), say.reachesLimit);
  assert.equal(answer('partially_calibrated', { reason: 'not_shown_within' }), say.calibration['partially_calibrated']);
  const wrong = part([check('throughput(out)', 'differs')], { which: 'fitted' });
  assert.equal(answer('rejected', { parts: [wrong] }), say.calibration['rejected']);
  const later = [
    { ...wrong, which: 'held_out' as const },
    { ...wrong, checks: [check('throughput(out)', 'agrees')] },
  ];
  assert.equal(answer('rejected', { parts: later }, german), german.fit.rejectedLater);
  assert.equal(answer('a_new_one'), 'a new one');
});

test('a rejected fit names the values that went as far as they may', () => {
  const wrong = part([check('throughput(out)', 'differs')], { which: 'fitted' });
  const fit = (...at_limit: string[]): Fit => ({ verdict: 'rejected', parts: [wrong], at_limit });
  const [weld, cut] = ['components.weld.cycle_time', 'components.cut.cycle_time'] as const;
  assert.equal(
    answerOf(english, fit(weld)),
    `${english.fit.calibration['rejected']!} ${weld} stopped at the limit of \`within\`. Widen it if a larger change is plausible. Otherwise something is missing in the model.`,
  );
  assert.ok(answerOf(german, fit(weld)).includes(`${weld} ging bis an die Grenze`));
  assert.ok(answerOf(german, fit(weld, cut)).includes(`${weld}, ${cut} gingen bis an die Grenze`));
  assert.equal(answerOf(english, fit()), english.fit.calibration['rejected']);
});

test('a comparison says how many values do not match, could not be checked or cannot be told', () => {
  const answer = (...verdicts: [string, string?][]): string =>
    answerOf(english, {
      parts: [part(verdicts.map(([verdict, reason = '']) => check('throughput(out)', verdict, { reason })))],
    });
  assert.equal(answer(['agrees']), 'The model matches the data on the one value checked.');
  assert.equal(answer(['agrees'], ['agrees']), 'The model matches the data on all 2 values checked.');
  assert.equal(
    answer(['differs'], ['agrees'], ['not_judged', 'no_measured_value'], ['cannot_tell_yet', 'not_shown_within']),
    'The model does not match the data on 1 of 4 values. 1 of 4 values could not be checked.',
  );
  assert.equal(answer(['not_judged'], ['cannot_tell_yet', 'too_few_readings']), '2 of 2 values could not be checked.');
  assert.match(answer(['agrees'], ['cannot_tell_yet', 'not_shown_within']), /^Nothing .* 1 of 2 values can’t be told/);
});

test('the notes say what the values are of, and only those of the component that is chosen', () => {
  const weld = check('oee(weld)', 'differs', { simulated: side(0.5, 0.1, 'ideal_time_not_stated') });
  const fit: Fit = {
    doubts: 2,
    made_with: '9.9.9',
    parts: [
      part([weld, check('throughput(out)', 'agrees')], {
        notes: [{ message: 'of weld', metric: 'oee(weld)' }, { message: 'of all' }],
      }),
      part([weld], { notes: [{ message: 'of weld', metric: 'oee(weld)' }] }),
    ],
  };
  const say = english.fit;
  const own = english.results.ownAverage('weld');
  const version = say.madeWith('9.9.9');
  const all = [say.about(20), say.marked, say.doubts(2), version, own, 'of weld', 'of all'];
  assert.deepEqual(fitNotes(english, fit), all);
  assert.deepEqual(fitNotes(english, fit, 'weld'), [say.about(20), version, own, 'of weld']);
  assert.deepEqual(fitNotes(english, fit, 'out'), [say.about(20), version]);
  // A component without a value needs none of it.
  assert.deepEqual(fitNotes(english, { parts: fit.parts! }, 'cut'), []);
  assert.match(say.about(1), /one run/);
});
