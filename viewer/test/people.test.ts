// Where the people of a group are drawn (ADR-0068).
import assert from 'node:assert/strict';
import { test } from 'vitest';
import { layOut } from '../src/layout.ts';
import { eachPerson, MARKS, markOf, roomFor } from '../src/people.ts';
import type { Crew, PersonTrack, Tracks } from '../src/run.ts';
import { headcount, peopleAt, peopleSoFar } from '../src/tracks.ts';
import { read } from './models.ts';

const model = read(`
components:
  - {id: source, type: Source}
  - {id: cut, type: Machine, cycle_time: 20s}
  - {id: weld, type: Machine, cycle_time: 20s}
  - {id: sink, type: Sink}
  - {id: fitters, type: Operator, people: 2, walking_time: 10s}
flow: [[source, cut, weld, sink]]
model: {name: x}
`);
const { places, bounds } = layOut(model);
const [CUT, WELD, FITTERS] = [1, 2, 4];
const home = places[FITTERS]!;

/** The first walks to `cut`, is there from 10 s, walks on to `weld`, is there from 30 s and is free at 40 s. */
const first: PersonTrack = {
  at: [0, 0, 10, 20, 30, 40],
  state: ['free', 'walking', 'busy', 'walking', 'busy', 'free'],
  station: [-1, CUT, CUT, WELD, WELD, -1],
  task: [-1, 0, 0, 0, 0, -1],
};
const second: PersonTrack = { at: [0, 50], state: ['free', 'off'], station: [-1, -1], task: [-1, -1] };
const crew = { people: [first, second] } as unknown as Crew;

const drawn = (time: number, of = crew): [number, number][] => {
  const found: [number, number][] = [];
  eachPerson(of, home, places, { time, glide: 1, calm: false }, new Map(), (x, z) => found.push([x, z]));
  return found;
};
const near = ([x, z]: readonly [number, number], [a, b]: readonly [number, number]): boolean =>
  Math.hypot(x - a, z - b) < 1e-6;

test('a person walks to the station, stands in front of it, and goes back to the group', () => {
  const mark = markOf(home, 0, 2);
  const [atCut] = drawn(15);
  const [atWeld] = drawn(35);
  const cut = places[CUT]!;
  assert.ok(atCut![1] > cut.z + cut.front && Math.abs(atCut![0] - cut.x) <= cut.left);
  assert.ok(atWeld![0] > atCut![0]);
  // On the way they go around the station, not through it.
  assert.ok(near(drawn(0)[0]!, mark));
  for (let time = 0; time < 10; time += 0.1) {
    const [x, z] = drawn(time)[0]!;
    const inside = x > cut.x - cut.left && x < cut.x + cut.right && z > cut.z - cut.back && z < cut.z + cut.front;
    assert.ok(!inside, `${String(time)}: ${String(x)}, ${String(z)}`);
  }
  // From one task to the next without a way back.
  assert.ok(near(drawn(25)[0]!, [(atCut![0] + atWeld![0]) / 2, (atCut![1] + atWeld![1]) / 2]));
  assert.ok(near(drawn(45)[0]!, mark));
  assert.ok(near(drawn(45)[1]!, markOf(home, 1, 2)));
  // Who is off is not there.
  assert.equal(drawn(60).length, 1);
});

test('two people at one station stand beside each other', () => {
  const both = { people: [first, first] } as unknown as Crew;
  const [a, b] = drawn(15, both);
  assert.ok(Math.abs(b![0] - a![0]) > 0.4 && a![1] === b![1]);
});

test('many people at one station stand in rows in front of it, each in a place of their own', () => {
  const many = drawn(15, { people: Array.from({ length: 12 }, () => first) } as unknown as Crew);
  const cut = places[CUT]!;
  assert.ok(many.every(([x]) => x >= cut.x - cut.left && x <= cut.x + cut.right));
  assert.ok(new Set(many.map(([, z]) => z)).size > 1);
  assert.equal(new Set(many.map(String)).size, 12);
});

test('whoever is on the way already where the reading begins comes from the group', () => {
  // After a jump: nothing is known from before the walk.
  const jumped = {
    people: [{ at: [10, 20], state: ['walking', 'busy'], station: [CUT, CUT], task: [0, 0] }],
  } as unknown as Crew;
  const mark = markOf(home, 0, 1);
  assert.ok(near(drawn(10, jumped)[0]!, mark));
  const [half, there] = [drawn(15, jumped)[0]!, drawn(30, jumped)[0]!];
  assert.ok(!near(half, mark) && !near(half, there));
  // One who stands there already does not come once more.
  const stands = { people: [{ at: [10], state: ['busy'], station: [CUT], task: [0] }] } as unknown as Crew;
  assert.ok(near(drawn(10, stands)[0]!, there));
});

test('of a large group those without a mark are drawn while they are at a station', () => {
  const free: PersonTrack = { at: [0], state: ['free'], station: [-1], task: [-1] };
  const many = { people: [...Array.from({ length: MARKS }, () => free), first] } as unknown as Crew;
  assert.equal(drawn(15, many).length, MARKS + 1);
  assert.equal(drawn(60, many).length, MARKS);
});

test('the shares of a group add what was before the window to what is in it', () => {
  // From 25 s on: the first is on the way until 30 s and at work until 40 s, the second free. 75 s went before.
  const before = { busy: 10, walking: 25, free: 15, missing: 0, off: 0 };
  const share = peopleSoFar({ from: 25, begins: 0 } as unknown as Tracks, { ...crew, before }, 40);
  assert.deepEqual(share, { busy: 20 / 80, walking: 30 / 80, free: 30 / 80, missing: 0, off: 0 });
});

test('a person for whom nothing is said yet does nothing', () => {
  const late: PersonTrack = { at: [20], state: ['free'], station: [-1], task: [-1] };
  const two = { people: [first, late] } as unknown as Crew;
  assert.deepEqual(headcount(two, 15), { busy: 1, walking: 0, free: 0, missing: 0, off: 0 });
  assert.equal(peopleAt(two, 25).length, 2);
  assert.equal(drawn(15, two).length, 1);
});

test('a group stands apart from the line, with room for its people', () => {
  assert.ok(home.z + home.front < Math.min(places[0]!.z, places[CUT]!.z) - 1);
  assert.ok(bounds.left <= home.x - home.left);
  for (const people of [1, 2, 6, 7, 24, 1000]) {
    const { across, deep } = roomFor(people);
    for (const person of [0, Math.min(people, 24) - 1]) {
      const [x, z] = markOf({ ...home, x: 0, z: 0 }, person, people);
      assert.ok(Math.abs(x) + 0.23 <= across && Math.abs(z) + 0.23 <= deep, String(people));
    }
  }
});
