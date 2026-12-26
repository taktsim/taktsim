import assert from 'node:assert/strict';
import { test } from 'vitest';
import { changeOf, evidenceOf, firstChanges, gainOf, goalOf, marksOf, sentenceOf } from '../src/first.ts';
import type { Change, Explained } from '../src/first.ts';
import { german } from '../src/words.de.ts';
import { english } from '../src/words.ts';
import { read } from './models.ts';

const model = read(`
format: "1.0"
model: {name: m}
experiment: {type: terminating, horizon: 8h}
components:
  - {id: crew, type: Operator, people: 1}
  - {id: in, type: Source}
  - {id: rack, type: Buffer, capacity: 5 parts}
  - {id: cut, type: Machine, cycle_time: 50s, capacity: 2 parts, cycle_by: crew}
  - {id: out, type: Sink}
flow: [[in, rack, cut, out]]
`);

const change = (component: string, what: string, more: Partial<Change> = {}): Change => ({
  component,
  what,
  values: [{ from: '50s', to: '45s' }],
  gain: { value: 0.001, accuracy: [{ interval: { half_width: 0.00005 } }], verdict: 'better' },
  standing: 'behind',
  evidence: [],
  ...more,
});

const explained = (changes: readonly Change[], more: Partial<Explained> = {}): Explained => ({
  metric: 'throughput(out)',
  labels: {},
  unit: 'items/s',
  better: 'higher',
  replications: 20,
  answer: 'one',
  changes,
  ...more,
});

test('the first three that gain are marked, each component once, and lit where nothing is better', () => {
  const none = { value: 0, accuracy: [], verdict: 'no_significant_difference' };
  const answer = explained([
    change('crew', 'people', { standing: 'leading' }),
    change('rack', 'capacity', { gain: none }),
    change('cut', 'cycle_time', { standing: 'leading' }),
    change('cut', 'mttr'),
    change('in', 'interarrival'),
  ]);
  assert.deepEqual(
    firstChanges(answer).map(({ what }) => what),
    ['people', 'cycle_time', 'mttr'],
  );
  assert.deepEqual(
    [...marksOf(answer)],
    [
      ['crew', { place: 1, leads: true }],
      ['cut', { place: 2, leads: true }],
    ],
  );
  assert.equal(marksOf(null).size, 0);
  assert.equal(marksOf(explained([change('crew', 'people', { gain: none })])).size, 0);
});

test('a change says what is changed and by how much', () => {
  const say = (one: Change): string => changeOf(english, model, one);
  assert.equal(say(change('cut', 'cycle_time')), 'Cycle time: 50s → 45s');
  assert.equal(say(change('rack', 'capacity', { values: [{ from: '5 parts', to: '6 parts' }] })), 'Places: 5 → 6');
  assert.equal(
    say(change('cut', 'capacity', { values: [{ from: '2 parts', to: '3 parts' }] })),
    'Units at once: 2 → 3',
  );
  const spread = [{ from: '{dist: normal, mean: 1min, sd: 5s}', to: '{dist: normal, mean: 54s, sd: 4.5s}' }];
  assert.equal(say(change('cut', 'stops', { of: 'jam', values: spread })), 'Stops (jam): 10 % less');
  assert.equal(say(change('cut', 'new_word')), 'new_word: 50s → 45s');
});

test('a gain has its unit, the digits its error allows, and what is to be known of it', () => {
  const rate = explained([]);
  const time = explained([], { metric: 'lead_time(out)', unit: 's', better: 'lower' });
  const gain = (value: number, half: number, verdict: string): Change =>
    change('cut', 'cycle_time', { gain: { value, accuracy: [{ interval: { half_width: half } }], verdict } });
  assert.equal(gainOf(english, rate, gain(0.00114, 0.00003, 'better')), '+4.10 ± 0.11');
  assert.equal(gainOf(german, rate, gain(0.00114, 0.00008, 'better')), '+4,1 ± 0,3');
  assert.equal(gainOf(english, time, gain(-210, 12, 'better')), '-3.5 ± 0.2\u00a0min');
  assert.equal(gainOf(english, time, gain(30, 4, 'worse')), '+30 ± 4\u00a0s, worse');
  assert.equal(gainOf(english, time, gain(1, 4, 'no_significant_difference')), '+1 ± 4\u00a0s, may be chance');
  assert.equal(gainOf(english, time, gain(1, 0, 'not_judged')), '+1.0\u00a0s, not judged');
  assert.equal(
    gainOf(english, rate, { component: 'cut', what: 'count', values: [], standing: 'failed', evidence: [] }),
    'its run failed',
  );
});

test('the answer and what is to get better are said in both languages', () => {
  const two = [change('cut', 'cycle_time', { standing: 'leading' }), change('crew', 'people', { standing: 'leading' })];
  assert.match(sentenceOf(english, explained(two, { answer: 'several' })), /^One of 2 brings most, but/);
  assert.match(sentenceOf(german, explained(two, { answer: 'several' })), /^Eine von 2 bringt am meisten, aber/);
  assert.equal(sentenceOf(english, explained(two)), english.first.one);
  assert.equal(sentenceOf(english, explained([], { answer: 'none' })), english.first.none);
  assert.equal(sentenceOf(english, explained([], { answer: 'not_judged' })), english.first.notJudged);
  assert.equal(goalOf(english, explained([])), 'For more parts per hour (out)');
  const other = { metric: 'state(x)', labels: { resource: 'x', order: 'A' }, better: 'lower' };
  assert.equal(goalOf(german, explained([], other)), 'Für weniger state(x) (A)');
});

test('the evidence is said once, in the words of the panel', () => {
  const share = (place: string, state: string, value: number) => ({
    metric: `state_shares(${place})`,
    labels: { resource: place, state },
    unit: 'share',
    value,
    accuracy: [{ interval: { half_width: 0.002 } }],
  });
  const evidence = [share('crew', 'busy', 0.5), share('cut', 'unattended', 0.123), share('crew', 'busy', 0.5)];
  assert.deepEqual(evidenceOf(english, model, [change('crew', 'people', { evidence })]), [
    ['at a station', '50.0 ± 0.2\u00a0%'],
    ['cut: waiting for people', '12.3 ± 0.2\u00a0%'],
  ]);
  const stops = {
    metric: 'stops(cut)',
    labels: { resource: 'cut', stop: 'jam' },
    unit: 'stops',
    value: 4,
    accuracy: [],
  };
  const scrap = {
    metric: 'outcome_shares(cut)',
    labels: { outcome: 'scrap' },
    unit: 'share',
    value: 0.02,
    accuracy: [],
  };
  assert.deepEqual(evidenceOf(german, model, [change('cut', 'stops', { evidence: [stops, scrap] })]), [
    ['Anzahl der Halte (jam)', '4,0'],
    ['Ausschussanteil', '2,0\u00a0%'],
  ]);
});
