import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'vitest';
import { amount } from '../src/amount.ts';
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
