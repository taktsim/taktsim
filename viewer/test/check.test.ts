import { expect, test } from 'vitest';
import { movement, report, still } from '../src/check.ts';
import { drag, zoomAt } from '../src/camera.ts';
import type { Found, Phase, Reload } from '../src/check.ts';

const phase = (passed: number, long: number[] = []): Phase => ({
  name: 'drag',
  pictures: Array.from({ length: 100 }, () => ({ passed, chip: null, script: 1 })),
  long,
  lowered: null,
});
const reload: Reload = { shown: 1000, moment: 1800, together: false, kept: true };
const good: Found = {
  machine: ['a laptop'],
  phases: [phase(16.7)],
  jumps: [20, 200],
  clicks: [{ name: 'theme', took: 100 }],
  nextPicture: true,
  reloads: [reload, reload, reload],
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
  { phases: [{ name: 'drag', pictures: [], long: [], lowered: null }] },
  { jumps: [] },
  { clicks: [] },
  { nextPicture: false },
  { reloads: [reload, reload, { ...reload, shown: 1001 }] },
  { reloads: [reload, reload, { ...reload, kept: false }] },
  { reloads: [reload, reload, reload].map((one) => ({ ...one, together: true })) },
  { reloads: [reload, reload] },
  { reloads: [] },
  { clicks: [{ name: 'station', took: Infinity }] },
] satisfies Partial<Found>[])('each target can be missed by itself: %j', (found) => {
  expect(missed(found)).toBe(1);
});

test('it says what the numbers cannot tell', () => {
  const said = (found: Partial<Found>): string => report({ ...good, ...found }).join('\n');
  expect(said({})).not.toContain('again');
  expect(said({})).not.toContain('LOWERED');
  expect(said({ reloads: null })).toContain('not measured');
  expect(said({ hidden: true })).toContain('measure again');
  // One long gap among many pictures moves none of the three numbers.
  const covered = phase(11);
  const gap = {
    ...covered,
    pictures: covered.pictures.with(5, { passed: 10_000, chip: null, script: 1 }).concat(covered.pictures),
  };
  expect(said({ phases: [gap] })).toMatch(/longest 10000: MEASURE AGAIN[^]*please measure again/);
  expect(said({ phases: [{ ...covered, lowered: '1.25 pixels a point' }] })).toContain('LOWERED ITS DRAWING to 1.25');
  expect(said({ clicks: [{ name: 'station', took: Infinity }] })).toContain('station DID NOTHING');
});

test('how far the view has moved is told in pixels', () => {
  const size = { width: 1000, height: 600 };
  const from = { x: 3, z: -2, zoom: 20 };
  const to = { ...from };
  expect(still(from, to, 1000)).toBe(true);
  drag(to, 60, 30, 20);
  expect(movement(from, to).right).toBeCloseTo(60);
  expect(movement(from, to).down).toBeCloseTo(30);
  expect(still(from, to, 1000)).toBe(false);
  const near = { ...from };
  zoomAt(near, size, 500, 300, 1.02);
  expect(movement(from, near)).toMatchObject({ larger: expect.closeTo(1.02) as number });
  expect(still(from, near, 1000)).toBe(false);
});
