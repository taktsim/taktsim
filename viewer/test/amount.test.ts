import assert from 'node:assert/strict';
import { test } from 'vitest';
import { amount } from '../src/amount.ts';
import { german } from '../src/words.de.ts';
import { english } from '../src/words.ts';

/** Each as the program prints it: `printed_is_what_the_page_says` in `text/sweep.rs` has the same list. */
const PRINTED: readonly (readonly [unit: string, value: number, half: number | null, text: string])[] = [
  ['items/s', 0.01595, 0.0000472, '57.42 ± 0.17'],
  ['items/s', 0.0152, null, '54.7'],
  ['items/s', -0.4, 0.05, '-1440 ± 180'],
  ['items', 0, null, '0'],
  ['items', 438, null, '438'],
  ['items', 0.0123, null, '0.012'],
  ['items', -0.01, 0.4, '0.0 ± 0.4'],
  ['share', 0.326, null, '33 %'],
  ['share', 0.004, null, '<1 %'],
  ['share', 0.7362, 0.0008, '73.62 ± 0.08 %'],
  ['share', -0.0123, 0.002, '-1.2 ± 0.2 %'],
  ['s', 212.41, 0.66, '3 min 32.4 s ± 0.7 s'],
  ['s', -27, 637, '0 s ± 10 min'],
  ['s', -210, 12, '-3 min 30 s ± 12 s'],
  ['s', 3630, 2, '1 h 0 min 30 s ± 2 s'],
  ['s', 9000, 700, '2 h 30 min ± 11 min 40 s'],
  ['s', 7384, null, '2 h 3 min'],
  ['s', 59.6, null, '1 min'],
  ['share', -0.004, null, '>-1 %'],
  ['share', -0.995, null, '<-99 %'],
  ['share', 0.625, null, '62 %'],
  ['items', 0.25, 0.5, '0.2 ± 0.5'],
  ['items', -250, 200, '-300 ± 200'],
  ['items', 1, 4e-15, '1.000000000000 ± 0.000000000000'],
  ['s', -1.800000000000003, 4e-15, '-1.8 s'],
  ['s', 1, null, '1.0 s'],
  ['s', 1.25, 0.04, '1.25 s ± 0.04 s'],
  ['s', 0.0123, null, '0.012 s'],
];

test('a value is rounded as the program prints it', () => {
  for (const [unit, value, half, text] of PRINTED)
    assert.equal(amount(english, unit, value, half).replaceAll('\u00a0', ' '), text, `${unit} ${String(value)}`);
  assert.equal(amount(german, 's', 212.41, 0.66), '3\u00a0min 32,4\u00a0s ± 0,7\u00a0s');
});
