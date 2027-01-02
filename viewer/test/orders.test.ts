import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'vitest';
import { datesOf, latenessOf, momentOf, readOrders } from '../src/orders.ts';
import type { Order, Orders } from '../src/orders.ts';
import { ORDER_STATES } from '../src/result.ts';
import type { Result, Value } from '../src/result.ts';
import { german } from '../src/words.de.ts';
import { english } from '../src/words.ts';
import type { Words } from '../src/words.ts';
import { document, read } from './models.ts';

const text = readFileSync(new URL('four-orders.yaml', import.meta.url), 'utf8');
const model = document(text);
const { local } = read(text);

const row = (order: string, value: number, left?: number): Value => ({
  labels: { order },
  value,
  accuracy: left === undefined ? [] : [{ kind: 'none' }, { kind: 'censored', units_inside: left }],
});
const all = (value: number): Value => ({ value, accuracy: [] });
const result = (values: Readonly<Record<string, readonly Value[]>>): Result => ({
  metrics: Object.entries(values).map(([name, of]) => ({ name, unit: '', values: of })),
});

/** What `taktsim run` says of the model, computed by hand in its file; but that `on-time` lost a part. */
const FOUR = result({
  'order_on_time()': [all(1 / 3), row('on-time', 1), row('late', 0), row('open', 0)],
  'order_on_time_in_full()': [all(0), row('on-time', 0), row('late', 0), row('open', 0)],
  'order_lateness()': [
    { labels: { statistic: 'max' }, value: 1800, accuracy: [{ kind: 'censored', units_inside: 25 }] },
    row('on-time', -3000),
    row('late', 1200),
    row('open', 1800, 25),
  ],
  'order_completion()': [row('on-time', 600), row('late', 2400), row('early', 2700)],
  'order_scrapped()': [all(1), row('on-time', 1)],
});

const told = (words: Words, { by }: Orders): string[] =>
  ORDER_STATES.flatMap((state) =>
    by[state].map((order) =>
      [words.orders.states[state](by[state].length), order.id, latenessOf(words, order), datesOf(words, local, order)]
        .join('; ')
        .replaceAll('\u00a0', ' '),
    ),
  );

test('each order has its state, its due date, how late it was, and when it was complete or what is left', () => {
  const orders = readOrders(model, FOUR)!;
  assert.deepEqual(told(english, orders), [
    'Late (1); late; 20 min late; due Mon 2 Mar, 06:20 · complete Mon 2 Mar, 06:40:00',
    'Still open (1); open; 30 min late so far; due Mon 2 Mar, 07:30 · 25 parts left, in the line or not yet released',
    'On time (1); on-time; 50 min early; due Mon 2 Mar, 07:00 · complete Mon 2 Mar, 06:10:00 · 1 part scrapped',
    'Not due yet (2); early; ; due Wed 4 Mar · complete Mon 2 Mar, 06:45:00',
    'Not due yet (2); later; ; due Tue 3 Mar',
  ]);
  assert.equal(
    told(german, orders)[1],
    'Noch offen (1); open; bisher 30 min zu spät; fällig Mo 02.03., 07:30 · 25 Teile fehlen noch, in der Linie oder nicht freigegeben',
  );
  assert.equal(orders.due, 3);
  assert.deepEqual(orders.onTime, { kept: 1, share: 1 / 3 });
  assert.deepEqual(orders.inFull, { kept: 0, share: 0 });
  // Only what is complete leads anywhere, due or not.
  const ways = ORDER_STATES.flatMap((state) => orders.by[state]).map(momentOf);
  assert.deepEqual(
    ways.map((time) => (time === null ? null : Math.round(time))),
    [2400, null, 600, 2700, null],
  );
});

test('an order that is complete just when it is due is on time', () => {
  const order: Order = {
    id: 'a',
    due: '2026-03-02T07:00',
    state: 'on_time',
    late: 0,
    complete: 3600,
    left: null,
    scrapped: 0,
  };
  assert.deepEqual([latenessOf(english, order), latenessOf(german, order)], ['on time', 'pünktlich']);
  assert.equal(latenessOf(english, { ...order, late: -0.5 }), '0.50\u00a0s early');
});

test('the latest come first, and the others stay as the model lists them', () => {
  const ids = ['a', 'b', 'c', 'd', 'e'];
  const orders = readOrders(
    document(`orders: [${ids.map((id) => `{id: ${id}, quantity: 1 part, release: x, due: y}`).join(', ')}]`),
    result({
      'order_on_time()': [all(0.4), row('a', 0), row('b', 1), row('c', 0), row('d', 1), row('e', 0)],
      'order_lateness()': [row('a', 5), row('b', -1), row('c', 9), row('d', -7), row('e', 7)],
      'order_completion()': ids.map((id, i) => row(id, i)),
    }),
  )!;
  const names = (of: readonly Order[]): string => of.map(({ id }) => id).join('');
  assert.equal(names(orders.by.late), 'cea');
  assert.equal(names(orders.by.on_time), 'bd');
});

test('without an order that is due there is no share, and without orders no list', () => {
  const orders = readOrders(model, result({}))!;
  assert.deepEqual([orders.due, orders.onTime, orders.inFull, orders.by.not_due.length], [0, null, null, 5]);
  assert.equal(readOrders(document('model: {name: x}'), FOUR), null);
});

test('a year is named where it is not that of the start, and an order without a part delivered says why', () => {
  const order: Order = {
    id: 'a',
    due: '2027-01-04',
    state: 'open',
    late: 60,
    complete: null,
    left: 0,
    scrapped: 3,
  };
  assert.equal(datesOf(english, local, order), 'due Mon 4 Jan 2027 · all its parts were scrapped');
  const complete = { ...order, complete: 306 * 86400, left: null, scrapped: 0 };
  assert.equal(datesOf(english, local, complete), 'due Mon 4 Jan 2027 · complete Sat 2 Jan 2027, 06:00:00');
});
