import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'vitest';
import { amount, near, stated } from '../src/amount.ts';
import { german } from '../src/words.de.ts';
import { english } from '../src/words.ts';

interface Printed {
  readonly unit: string;
  readonly value: number;
  readonly half: number | null;
  readonly text: string;
}

/** Each as the program prints it: `printed_is_what_the_page_says` in `text/sweep.rs` reads the same list. */
const path = new URL('../../crates/taktsim-run/tests/data/amounts.json', import.meta.url);
const PRINTED = JSON.parse(readFileSync(path, 'utf8')) as readonly Printed[];

test('a value is rounded as the program prints it', () => {
  assert.ok(PRINTED.length > 0);
  for (const { unit, value, half, text } of PRINTED)
    assert.equal(amount(english, unit, value, half).replaceAll('\u00a0', ' '), text, `${unit} ${String(value)}`);
  assert.equal(amount(german, 's', 212.41, 0.66), '3\u00a0min 32,4\u00a0s ± 0,7\u00a0s');
});

test('a value alone has the digits that an error leaves, and one at least', () => {
  const alone = (unit: string, value: number, half: number | null): string =>
    near(english, unit, value, half).replaceAll('\u00a0', ' ');
  assert.equal(alone('share', 0.0325, 0.004), '3.2 %');
  assert.equal(alone('share', 0.0325, 0.2), '3 %');
  assert.equal(alone('items/s', 0.00075, 0.0006), '3');
  assert.equal(alone('s', 49.6855, 79.4), '50 s');
  assert.equal(alone('s', 49.6855, 0.3), '49.7 s');
  assert.equal(alone('items', 12.345, null), '12.3');
});

test('a value that somebody wrote keeps its digits', () => {
  const written = (unit: string, value: number): string => stated(english, unit, value).replaceAll('\u00a0', ' ');
  assert.deepEqual(
    [0.05, 0.025, 0.0725, 0.3, 0.07, 1].map((share) => written('share', share)),
    ['5 %', '2.5 %', '7.25 %', '30 %', '7 %', '100 %'],
  );
  assert.equal(written('s', 12.5), '12.5 s');
  assert.equal(written('s', 300), '5 min');
  assert.equal(written('items/s', 2 / 3600), '2');
  assert.equal(written('items', 1), '1');
});
