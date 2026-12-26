// Where the people of a group are drawn (ADR-0068).
import assert from 'node:assert/strict';
import { test } from 'vitest';
import { layOut } from '../src/layout.ts';
import { eachPerson, markOf, roomFor } from '../src/people.ts';
import type { Crew, PersonTrack } from '../src/run.ts';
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
