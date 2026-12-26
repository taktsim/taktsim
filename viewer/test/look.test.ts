// The light of the states over whole runs. People can be harmed by light that flashes more than three times in a second.
import assert from 'node:assert/strict';
import { test } from 'vitest';
import { exactLook, LIT_STEPS, Looks, noLook, seenState } from '../src/look.ts';
import type { Look } from '../src/look.ts';
import type { Part } from '../src/model.ts';
import type { ComponentTrack, StationState, Tracks } from '../src/run.ts';
import { TOP } from '../src/shaders.ts';
import { lastAt } from '../src/tracks.ts';
import { mostRises, played, wild } from './played.ts';
import type { Played } from './played.ts';

const PICTURES = 60;
const SPEEDS = [1, 5, 10, 25, 60, 600, 3600];
const partOf = (capacity: number, index = 0): Part => ({ index, type: 'Machine', capacity }) as unknown as Part;
const tracksOf = (track: ComponentTrack): Tracks => ({ from: 0, components: [track] }) as unknown as Tracks;

const BRIGHTNESS = { ink: 1, muted: 0.55, signal: 0.7 };
const PATTERNS = [TOP.hatched, TOP.dotted, TOP.crossed, TOP.framed];
/** What a person can see of a look, each a light: every place of the plate, as its patterns cover it; and all else. */
function lights(look: Look, time: number, speed: number): number[] {
  const bright = look.strength * BRIGHTNESS[look.tone];
  const places = Array.from({ length: 16 }, (_, covered) =>
    look.kind === TOP.plain || ((covered >> PATTERNS.indexOf(look.kind as 2 | 3 | 4 | 5)) & 1) === 1 ? bright : 0,
  );
  const floor = look.down === null ? 0.42 * look.work : 0.6;
  const ring = look.rings && time - look.down! < 0.1 * speed ? 1 : 0;
  // Red counts for itself.
  const red = look.tone === 'signal' ? 1 : 0;
  return [...places, look.edge * BRIGHTNESS[look.tone], floor, look.work, red, ring, ...look.steps];
}

function watch({ track, end }: { track: ComponentTrack; end: number }, capacity: number, speed: number): number[][] {
  const looks = new Looks();
  const look = noLook();
  const seen: number[][] = [];
  const count = Math.min((end / speed) * PICTURES, 120 * PICTURES);
  for (let i = 0; i < count; i++) {
    const time = (i / PICTURES + 0.1) * speed;
    looks.at(partOf(capacity, 3), tracksOf(track), track, { time, speed, calm: false }, look);
    lights(look, time, speed).forEach((light, k) => (seen[k] ??= []).push(light));
  }
  return seen;
}

const RUNS: readonly Omit<Played, 'seed'>[] = [
  { capacity: 1, cycle: 'fixed', mean: 20, gap: 0 },
  { capacity: 1, cycle: 'fixed', mean: 20, gap: 5 },
  { capacity: 1, cycle: 'in turn', mean: 20, gap: 0 },
  { capacity: 1, cycle: 'exponential', mean: 20, gap: 20, fails: 200 },
  { capacity: 1, cycle: 'exponential', mean: 20, gap: 5, fails: 30 },
  { capacity: 2, cycle: 'uniform', mean: 20, gap: 10 },
  { capacity: 4, cycle: 'exponential', mean: 20, gap: 5, fails: 100 },
  { capacity: 1, cycle: 'uniform', mean: 2, gap: 1 },
];

for (const speed of SPEEDS)
  test(`in whole runs at ${String(speed)} times the speed, no light of a state goes up more than three times in a second`, () => {
    const runs = [
      ...RUNS.map((run, nth) => ({ capacity: run.capacity, run: played({ ...run, seed: nth + 1 }) })),
      // From states that nobody can follow to those that stay for seconds of watching.
      ...[0.05, 0.15, 0.3, 0.6, 1.5].map((mean, nth) => ({ capacity: 1, run: wild(mean * speed, nth + 1) })),
    ];
    for (const [nth, { capacity, run }] of runs.entries())
      for (const [k, light] of watch(run, capacity, speed).entries()) {
        assert.ok(light.every((now) => now >= -1e-9 && now <= 1 + 1e-9));
        const most = mostRises(light, PICTURES);
        assert.ok(most <= 3, `run ${String(nth)}, light ${String(k)}: ${String(most)} times`);
      }
  });

test('the counting finds more than three in a second where the light just follows the state', () => {
  const { track, end } = wild(6, 1);
  const look = noLook();
  const seen: number[][] = [];
  for (let time = 0; time < Math.min(end, 7200); time++) {
    exactLook(partOf(1), tracksOf(track), track, time, look);
    lights(look, time, 60).forEach((light, k) => (seen[k] ??= []).push(light));
  }
  assert.ok(mostRises(seen[0]!, PICTURES) > 3);
});

test('at a speed that a person can follow the look is the state, half a second later at most', () => {
  for (const [run, capacity] of [
    [wild(20, 7), 1],
    [played({ capacity: 1, cycle: 'uniform', mean: 20, gap: 10, fails: 100, seed: 3 }), 1],
    [played({ capacity: 4, cycle: 'uniform', mean: 80, gap: 10, fails: 100, seed: 3 }), 4],
  ] as const) {
    const [looks, look, exact] = [new Looks(), noLook(), noLook()];
    const { track } = run;
    let compared = 0;
    for (let time = 0.1; time < 900; time += 1 / 15) {
      looks.at(partOf(capacity), tracksOf(track), track, { time, speed: 1, calm: true }, look);
      const { at } = track.station!;
      // Nothing has changed for half a second, neither the state nor the steps.
      const last = lastAt(at, time);
      if (time - at[last]! < 0.5 || (at[last + 1] ?? Infinity) - time < 0.5) continue;
      exactLook(partOf(capacity), tracksOf(track), track, time, exact);
      assert.deepEqual([look.kind, look.tone], [exact.kind, exact.tone]);
      assert.ok(Math.abs(look.strength - exact.strength) < 1e-9 && Math.abs(look.edge - exact.edge) < 1e-9);
      compared++;
    }
    assert.ok(compared > 1200);
  }
});

test('the steps show how far the cycle is, and where cycles are too fast to follow, how it is on average', () => {
  const { track } = played({ capacity: 1, cycle: 'fixed', mean: 20, gap: 0, seed: 1 });
  const [looks, look, exact] = [new Looks(), noLook(), noLook()];
  for (let time = 20; time < 100; time += 1 / 60) {
    looks.at(partOf(1), tracksOf(track), track, { time, speed: 1, calm: false }, look);
    // A step takes 2.5 s: half a second around its beginning it changes.
    if (((time + 0.5) % 2.5) - 0.5 < 0.5) continue;
    exactLook(partOf(1), tracksOf(track), track, time, exact);
    look.steps.forEach((light, i) => {
      assert.ok(Math.abs(light - exact.steps[i]!) < 1e-6);
    });
  }
  for (let time = 300; time < 900; time++) {
    looks.at(partOf(1), tracksOf(track), track, { time, speed: 60, calm: false }, look);
    look.steps.forEach((light, i) => {
      assert.ok(Math.abs(light - (1 - i / LIT_STEPS)) < 1e-6);
    });
  }
});

test('a station that waits for people is framed and one that waits for equipment slatted, unlike one that is broken down, stuck or changing over', () => {
  const kindOf = (state: StationState): unknown => {
    const { track } = played({ capacity: 1, cycle: 'fixed', mean: 20, gap: 0, seed: 1 });
    const look = noLook();
    const station = { at: [0], state: [state], since: [0], stop: [-1], working: [false] };
    const one: ComponentTrack = { ...track, station };
    new Looks().at(partOf(1), tracksOf(one), one, { time: 50, speed: 1, calm: true }, look);
    return look.kind;
  };
  assert.deepEqual((['unattended', 'unequipped', 'down', 'blocked', 'setup'] as const).map(kindOf), [
    TOP.framed,
    TOP.slatted,
    TOP.crossed,
    TOP.hatched,
    TOP.dotted,
  ]);
});

test('a breakdown always shows, however short it is, and one ring goes out from it', () => {
  const { track } = played({ capacity: 1, cycle: 'fixed', mean: 20, gap: 0, seed: 1 });
  // Down for one second, between two choices at each of the speeds.
  const station = {
    at: [0, 7207, 7208],
    state: ['busy', 'down', 'busy'] as StationState[],
    since: [0, 7207, 7208],
    stop: [-1, -1, -1],
    working: [true, false, true],
  };
  for (const speed of [60, 600, 3600]) {
    const [looks, look] = [new Looks(), noLook()];
    const one: ComponentTrack = { ...track, station };
    let [red, ringed] = [0, 0];
    for (let time = 7207 - 3 * speed; time < 7207 + 5 * speed; time += speed / PICTURES) {
      looks.at(partOf(1), tracksOf(one), one, { time, speed, calm: false }, look);
      if (look.tone === 'signal') red++;
      if (look.rings) ringed++;
    }
    assert.ok(red >= 14 && red <= 46, `${String(red)} pictures at ${String(speed)}`);
    assert.ok(ringed === red);
  }
});

test('of states that change too fast to follow, the one that took most of the last second is seen', () => {
  const at = Array.from({ length: 200 }, (_, i) => Math.floor(i / 2) * 10 + (i % 2) * 7);
  const state = at.map((_, i) => (i % 2 === 0 ? 'blocked' : 'busy'));
  const track = { at, state, since: at, stop: at.map(() => -1), working: at.map(() => false) };
  for (let time = 60; time < 900; time += 7) assert.equal(seenState(track, time, 60, 0), 'blocked');
  assert.equal(seenState(track, 308, 1, 0), 'busy');
});
