import { expect, test } from 'vitest';
import { report } from '../src/check.ts';
import type { Found, Phase } from '../src/check.ts';

const phase = (passed: number, long: number[] = []): Phase => ({
  name: 'drag',
  pictures: Array.from({ length: 100 }, () => ({ passed, chip: null, script: 1 })),
  long,
});
const good: Found = {
  machine: ['a laptop'],
  phases: [phase(16.7)],
  jumps: [20, 200],
  clicks: [{ name: 'theme', took: 100 }],
  nextPicture: true,
  reloads: [{ shown: 1000, moment: 1800, kept: true }],
  hidden: false,
};
const missed = (found: Partial<Found>): number =>
  report({ ...good, ...found }).filter((line) => line.includes('MISSED')).length;

test('a machine that reaches every target has no miss', () => {
  expect(missed({})).toBe(0);
  expect(report(good).join('\n')).toContain('slowest theme 100 of 100: ok');
});

test.each([
  { phases: [phase(18)] },
  { phases: [phase(11, [51])] },
  { jumps: [20, 201] },
  { clicks: [{ name: 'theme', took: 101 }] },
  // Nothing measured is no pass.
  { phases: [{ name: 'drag', pictures: [], long: [] }] },
  { jumps: [] },
  { clicks: [] },
  { nextPicture: false },
  { reloads: [{ shown: 1001, moment: 1001, kept: true }] },
  { reloads: [{ shown: 900, moment: 900, kept: false }] },
] satisfies Partial<Found>[])('each target can be missed by itself: %j', (found) => {
  expect(missed(found)).toBe(1);
});

test('it says when nobody edited the model, and when the window was hidden', () => {
  expect(report({ ...good, reloads: [] }).at(-1)).toContain('not measured');
  expect(report({ ...good, hidden: true }).at(-1)).toContain('measure again');
});
