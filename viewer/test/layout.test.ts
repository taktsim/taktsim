import assert from 'node:assert/strict';
import { test } from 'vitest';
import { canMove, isAside, isStation, layOut, makeWay, nudged, settle } from '../src/layout.ts';
import type { Place, Positions } from '../src/layout.ts';
import type { Three } from '../src/motion.ts';
import { boxes, read, referenceModels } from './models.ts';

const overlap = (a: Place, b: Place): boolean =>
  a.x - a.left < b.x + b.right &&
  b.x - b.left < a.x + a.right &&
  a.z - a.back < b.z + b.front &&
  b.z - b.back < a.z + a.front;

const covers = (place: Place, x: number, z: number): boolean =>
  x > place.x - place.left && x < place.x + place.right && z > place.z - place.back && z < place.z + place.front;

test('there are reference models to look at', () => {
  assert.ok(referenceModels.size >= 25);
});

test('a shift calendar is no station', () => {
  const listed = referenceModels
    .get('brick_line_calendar.yaml')!
    .parts.filter(isStation)
    .map((part) => part.type);
  assert.ok(listed.length > 0);
  assert.ok(!listed.includes('ShiftCalendar'));
});

for (const [name, model] of referenceModels) {
  const { places, paths } = layOut(model);
  const stations = model.parts.filter((part) => part.type !== 'Line');

  test(`${name}: no station stands on another`, () => {
    for (const a of stations)
      for (const b of stations)
        if (a.index < b.index) assert.ok(!overlap(places[a.index]!, places[b.index]!), `${a.id} and ${b.id}`);
  });

  test(`${name}: every flow has a path, and none runs through a station`, () => {
    assert.equal(paths.length, model.flows.length);
    for (const path of paths)
      for (const [x, z] of path.steps)
        for (const part of stations)
          assert.ok(
            !covers(places[part.index]!, x, z),
            `${model.parts[path.from]!.id} to ${model.parts[path.to]!.id} crosses ${part.id}`,
          );
  });
}

test('a line of 1,000 stations is laid out as one row', () => {
  const ids = Array.from({ length: 1000 }, (_, i) => `m${String(i)}`);
  const model = read(
    JSON.stringify({
      format: '1.0',
      model: { name: 'long' },
      components: ids.map((id) => ({ id, type: 'Machine', cycle_time: '1s' })),
      flow: [ids],
    }),
  );
  const { places } = layOut(model);
  for (let i = 1; i < places.length; i++) {
    assert.equal(places[i]!.z, places[0]!.z);
    assert.ok(places[i]!.x > places[i - 1]!.x);
  }
});

test('an Assembly takes each material from the side it comes from', () => {
  const model = referenceModels.get('three_level_assembly.yaml')!;
  const { places } = layOut(model);
  const join = places[model.byId.get('join')!.index]!;
  const side = (material: string): string | undefined => join.trayOf.get(model.materials.indexOf(material))?.side;
  assert.equal(side('plate'), 'left');
  assert.equal(side('bolt'), 'back');
});

for (const [name, model] of referenceModels)
  test(`${name}: what a hand moves stays there, and no path runs through a station`, () => {
    const before = layOut(model);
    const { left, right, back, front } = before.bounds;
    let seed = 11;
    const random = (from: number, to: number): number =>
      from + ((seed = (seed * 48271) % 2147483647) / 2147483647) * (to - from);
    for (const part of model.parts.filter(canMove)) {
      // A free spot with room for a path around everything, which a person would leave too.
      const place = before.places[part.index]!;
      const free = (x: number, z: number): boolean =>
        model.parts.every((other) => {
          const there = before.places[other.index]!;
          const apart =
            Math.abs(there.x - x) > place.left + there.right + 2.4 ||
            Math.abs(there.z - z) > place.back + there.front + 2.4;
          return other.type === 'Line' || other.index === part.index || apart;
        });
      const spot = (): [number, number] => [random(left - 8, right + 8), random(back - 12, front + 12)];
      let at = spot();
      while (!free(...at)) at = spot();
      const layout = layOut(model, new Map([[part.id, { x: at[0], y: at[1] }]]));
      const moved = layout.places[part.index]!;
      assert.deepEqual([moved.x, moved.z], at);
      for (const other of model.parts)
        if (other.type !== 'Line' && !isAside(other) && other.index !== part.index)
          assert.equal(layout.places[other.index]!.x, before.places[other.index]!.x);
      for (const path of layout.paths) {
        assert.ok(path.length > 0);
        for (const [x, z] of path.steps)
          for (const other of model.parts)
            if (other.type !== 'Line' && other.type !== 'ShiftCalendar')
              assert.ok(
                !covers(layout.places[other.index]!, x, z),
                `${part.id} at ${at.join()}: ${model.parts[path.from]!.id} to ${model.parts[path.to]!.id} crosses ${other.id}`,
              );
      }
    }
  });

test('positions of what the model does not have change nothing, and a Line follows its stations', () => {
  const model = referenceModels.get('paced_line.yaml')!;
  const line = model.parts.find((part) => part.type === 'Line')!;
  const station = model.parts[line.stations[0]!]!;
  const plain = layOut(model);
  const strange: Positions = new Map([
    ['gone', { x: 1, y: 1 }],
    [line.id, { x: 500, y: 500 }],
  ]);
  assert.deepEqual(layOut(model, strange), plain);
  const far = layOut(model, new Map([[station.id, { x: plain.places[station.index]!.x, y: -20 }]]));
  const [frame, inside] = [far.places[line.index]!, far.places[station.index]!];
  assert.ok(frame.z - frame.back < inside.z - inside.back);
});

for (const [name, model] of referenceModels)
  test(`${name}: what stands where a hand puts another makes way, and nothing else does`, () => {
    const { places } = layOut(model);
    const stands = model.parts.filter((part) => canMove(part) && part.type !== 'ShiftCalendar');
    stands.forEach((part, i) => {
      const other = stands[(i + 1) % stands.length]!;
      const { x, z } = places[part.index]!;
      const layout = layOut(model, new Map([[other.id, { x, y: z }]]));
      const put = layout.places[other.index]!;
      assert.deepEqual([put.x, put.z], [x, z]);
      for (const one of stands) {
        const now = layout.places[one.index]!;
        for (const two of stands)
          if (one !== two) assert.ok(!overlap(now, layout.places[two.index]!), `${one.id} on ${two.id}`);
        const before = places[one.index]!;
        if (one !== other && !isAside(one) && !overlap(before, { ...put }))
          assert.deepEqual([now.x, now.z], [before.x, before.z]);
      }
    });
  });

const EDITED = (first: string, places: number): string => `
model: {name: edited}
components:
  - {id: in, type: Source}
  - {id: wash, type: Machine, cycle_time: 1min}
  - {id: cut, type: Machine, cycle_time: 1min}
  - {id: queue, type: Buffer, capacity: ${String(places)} parts}
  - {id: weld, type: Machine, cycle_time: 1min}
  - {id: out, type: Sink}
flow:
  - [in, ${first}cut, queue, weld, out]
`;

test('an edit of the model puts nothing on a station that a hand has moved', () => {
  const plain = read(EDITED('', 5));
  const { x, z } = layOut(plain).places[plain.byId.get('weld')!.index]!;
  const positions: Positions = new Map([['weld', { x, y: z + 1 }]]);
  for (const text of [EDITED('wash, ', 5), EDITED('', 12)]) {
    const model = read(text);
    const { places } = layOut(model, positions);
    const queue = places[model.byId.get('queue')!.index]!;
    const weld = places[model.byId.get('weld')!.index]!;
    assert.deepEqual([weld.x, weld.z], [x, z + 1]);
    assert.ok(!overlap(queue, weld));
    // Nor behind it, where its height would hide the queue.
    assert.ok(queue.z + queue.front < weld.z - weld.back - 2);
  }
});

test('a path goes around what has made way', () => {
  const model = referenceModels.get('three_level_assembly.yaml')!;
  const { places } = layOut(model);
  for (const one of model.parts.filter(canMove))
    for (const other of model.parts.filter(canMove)) {
      const { x, z } = places[one.index]!;
      if (one === other || one.type === 'ShiftCalendar' || other.type === 'ShiftCalendar') continue;
      const layout = layOut(model, new Map([[other.id, { x, y: z }]]));
      const makes = layout.places[one.index]!;
      for (const path of layout.paths)
        assert.ok(!path.steps.some(([a, b]) => covers(makes, a, b)), `${other.id} on ${one.id}`);
    }
});

test('a clock that is put back makes way for one that a hand has put there', () => {
  const clock = (id: string): string => `  - {id: ${id}, type: ShiftCalendar}\n`;
  const model = read(EDITED('', 5).replace('components:\n', `components:\n${clock('early')}${clock('late')}`));
  const [early, late] = [model.byId.get('early')!.index, model.byId.get('late')!.index];
  const { x, z } = layOut(model).places[early]!;
  const { places } = layOut(model, new Map([['late', { x, y: z }]]));
  assert.deepEqual([places[late]!.x, places[late]!.z], [x, z]);
  assert.ok(!overlap(places[early]!, places[late]!));
});

test('what only rounding makes overlap stays where it is', () => {
  const model = read(EDITED('', 5));
  const { places } = layOut(model);
  const [queue, weld] = [places[model.byId.get('queue')!.index]!, places[model.byId.get('weld')!.index]!];
  const x = queue.x + queue.right + weld.left - 1e-12;
  const now = layOut(model, new Map([['weld', { x, y: weld.z }]])).places[model.byId.get('queue')!.index]!;
  assert.deepEqual([now.x, now.z], [queue.x, queue.z]);
});

test('making way in a dense hall looks at each other station a few times, not once for every spot', () => {
  const [columns, rows] = [25, 20];
  const { places } = layOut(read(EDITED('', 5)));
  let looks = 0;
  const hall = Array.from({ length: columns * rows }, (_, i): Place => {
    const place = { ...places[1]!, z: Math.floor(i / columns) * 3 };
    let x = (i % columns) * 3;
    Object.defineProperty(place, 'x', {
      enumerable: true,
      get: () => {
        looks++;
        return x;
      },
      set: (to: number) => {
        x = to;
      },
    });
    return place;
  });
  // Five that were moved stand on five others.
  const byHand = [0, 1, 2, 3, 4].map((i) => hall.push({ ...places[1]!, x: 30 + i * 3, z: 30.5 }) - 1);
  const all = hall.map((_, i) => i);
  const late = makeWay(all, hall, () => 0, new Set(byHand));
  assert.ok(late.length >= 5);
  assert.ok(looks < 30 * late.length * hall.length, String(looks));
  for (const one of late) for (const other of all) assert.ok(one === other || !overlap(hall[one]!, hall[other]!));
});

test('a hand that lets go near a row puts the station into it', () => {
  const model = referenceModels.get('three_level_assembly.yaml')!;
  const layout = layOut(model);
  const [first, second] = model.parts.filter((part) => part.type === 'Assembly');
  const row = layout.places[second!.index]!.z;
  assert.equal(settle(model, layout, first!.index, 103.2, row + 0.3).y, Math.round(row * 1000) / 1000);
  assert.deepEqual(settle(model, layout, first!.index, 503.2, 700.1), { x: 503, y: 700 });
});

for (const [name, model] of referenceModels)
  test(`${name}: a component moved by hand stands on no other`, () => {
    const layout = layOut(model);
    const movable = model.parts.filter((part) => canMove(part));
    for (const part of movable) {
      const own = layout.places[part.index]!;
      const others = movable.filter((other) => other !== part).map((other) => layout.places[other.index]!);
      const stands = ({ x, y }: { x: number; y: number }): boolean =>
        others.every((other) => !overlap({ ...own, x, z: y }, other));
      // Let go of on each other one, and pushed towards each side.
      for (const other of others) assert.ok(stands(settle(model, layout, part.index, other.x + 0.1, other.z - 0.1)));
      for (const [dx, dz] of [
        [1, 0],
        [-1, 0],
        [0, 1],
        [0, -1],
      ] as const)
        assert.ok(stands(nudged(model, layout, part.index, dx, dz)), `${part.id} by ${String(dx)}, ${String(dz)}`);
    }
  });

/** Two assemblies in a row, with chains that feed them close to each other but on no station. */
const CLOSE = `
model: {name: close}
components:
${['s', 'f0', 'f1', 'f2', 'f3'].map((id) => `  - {id: ${id}, type: Source}`).join('\n')}
  - {id: q, type: Buffer, capacity: 4 parts}
${['k1', 'k2'].map((id) => `  - {id: ${id}, type: Assembly, cycle_time: 1min}`).join('\n')}
  - {id: out, type: Sink}
  - {id: in-b, type: Source}
  - {id: other, type: Machine, cycle_time: 1min}
  - {id: out-b, type: Sink}
flow:
  - [s, k1, k2, out]
  - [f0, k1]
  - [f1, k1]
  - [f3, q, k2]
  - [f2, k2]
  - [in-b, other, out-b]
`;

test('what has no shape, and is connected with none, stands as if there were no shapes', () => {
  const model = read(CLOSE);
  const row = ['s', 'f0', 'f1', 'f2', 'f3', 'q', 'k1', 'k2', 'out'];
  for (const shapes of [undefined, boxes({ other: [8, 4, 4] })]) {
    const { places } = layOut(model, undefined, shapes);
    const at = row.map((id) => places[model.byId.get(id)!.index]!.x.toFixed(2));
    assert.deepEqual(at, ['0.00', '5.20', '8.60', '13.80', '10.40', '10.40', '5.20', '10.40', '14.70']);
  }
  const wide = layOut(model, undefined, boxes({ k1: [8, 4, 4] })).places;
  assert.ok(wide[model.byId.get('k2')!.index]!.x > 10.41);
});

test('sources that feed stations side by side do not overlap, and no station moves farther than that takes', () => {
  // How many of them feed each of three assemblies, and where the assemblies stand.
  const cases: [number[], string[]][] = [
    [
      [1, 1, 1],
      ['5.20', '10.40', '15.60'],
    ],
    [
      [3, 0, 3],
      ['5.20', '10.40', '15.60'],
    ],
    [
      [2, 1, 1],
      ['5.20', '12.00', '17.20'],
    ],
    [
      [3, 3, 1],
      ['5.20', '15.40', '25.60'],
    ],
  ];
  for (const [feeds, expected] of cases) {
    const sources = feeds.flatMap((count, k) =>
      Array.from({ length: count }, (_, n) => ({ id: `f${String(k)}${String(n)}`, to: `k${String(k)}` })),
    );
    const model = read(`
model: {name: fed}
components:
  - {id: s, type: Source}
${sources.map(({ id }) => `  - {id: ${id}, type: Source}`).join('\n')}
${feeds.map((_, k) => `  - {id: k${String(k)}, type: Assembly, cycle_time: 1min}`).join('\n')}
  - {id: out, type: Sink}
flow:
  - [s, k0, k1, k2, out]
${sources.map(({ id, to }) => `  - [${id}, ${to}]`).join('\n')}
`);
    const { places } = layOut(model);
    for (const a of model.parts)
      for (const b of model.parts)
        if (a.index < b.index) assert.ok(!overlap(places[a.index]!, places[b.index]!), `${a.id} and ${b.id}`);
    const at = feeds.map((_, k) => places[model.byId.get(`k${String(k)}`)!.index]!.x.toFixed(2));
    assert.deepEqual(at, expected, feeds.join());
  }
});

test('without shapes, the way between stations that a hand put close together stays a short one', () => {
  const ids = ['m0', 'm1', 'm2', 'm3', 'm4'];
  const model = read(`
model: {name: by-hand}
components: [${ids.map((id) => `{id: ${id}, type: Machine, cycle_time: 1min}`).join(', ')}]
flow: [[${ids.join(', ')}]]
`);
  const put: Positions = new Map([
    ['m1', { x: 7, y: 1 }],
    ['m3', { x: 8, y: 1 }],
    ['m4', { x: 7, y: 3 }],
  ]);
  const ways = layOut(model, put).paths[3]!.points.map((point) => point.map((value) => value.toFixed(1)).join());
  assert.deepEqual(ways, ['9.4,1.0', '10.1,1.0', '10.1,3.0', '8.4,3.0']);
});

/** Much that can stand behind something else: chains that feed the same station, stations side by side, and two lines. */
const TANGLE = read(`
materials: [{id: a}, {id: b}, {id: c}, {id: d}, {id: e}]
model: {name: tangle}
products:
  - {id: inner, bom: [{material: a, qty: 1 parts}, {material: b, qty: 2 parts}, {material: c, qty: 1 parts}]}
  - {id: outer, bom: [{material: inner, qty: 1 parts}, {material: d, qty: 1 parts}, {material: e, qty: 1 parts}]}
components:
${['a', 'b', 'c', 'd', 'e'].map((id) => `  - {id: in-${id}, type: Source, material: ${id}}`).join('\n')}
${['a1', 'a2', 'a3', 'b1', 'b2', 'c1', 'd1', 'd2', 'e1', 'p1', 'p2', 'p3', 'p4', 'q1', 'q2', 'q3', 'q4', 'q5'].map((id) => `  - {id: ${id}, type: Machine, cycle_time: 1min}`).join('\n')}
  - {id: join, type: Assembly, produces: inner, cycle_time: 1min}
  - {id: marry, type: Assembly, produces: outer, cycle_time: 1min}
  - {id: check, type: Inspection, cycle_time: 1min, rework_to: a2}
  - {id: out, type: Sink}
  - {id: in-q, type: Source}
  - {id: out-q, type: Sink}
flow:
  - [in-a, a1, a2, a3, join, p1, marry, check, out]
  - [in-b, b1, b2, join]
  - [in-c, c1, join]
  - [in-d, d1, d2, marry]
  - [in-e, e1, marry]
  - [join, p2, marry]
  - [join, p3, marry]
  - [join, p4, marry]
  - [in-q, q1, q2, q3, q4, q5, out-q]
`);

for (const [name, model] of [...referenceModels, ['tangle', TANGLE] as const])
  test(`${name}: shapes of any size stand free, and nothing hides the plate that shows the state`, () => {
    let seed = 7;
    const random = (from: number, to: number): number =>
      from + ((seed = (seed * 48271) % 2147483647) / 2147483647) * (to - from);
    const stations = model.parts.filter((part) => part.type !== 'Line');
    for (let round = 0; round < 60; round++) {
      // Some keep their symbols, and some are as large as they may be.
      const size = (): Three => (random(0, 1) < 0.2 ? [8, 4, 4] : [random(0.4, 8), random(0.4, 4), random(0.4, 4)]);
      const shaped = model.parts.filter(() => random(0, 1) < 0.75);
      const shapes = boxes(Object.fromEntries(shaped.map(({ id }) => [id, size()])));
      const { places, paths } = layOut(model, undefined, shapes);
      const where = `round ${String(round)}`;
      for (const a of stations)
        for (const b of stations)
          if (a.index < b.index)
            assert.ok(!overlap(places[a.index]!, places[b.index]!), `${where}: ${a.id} and ${b.id} overlap`);
      for (const path of paths)
        for (const [x, z] of path.steps)
          for (const { index, id } of stations)
            assert.ok(
              !covers(places[index]!, x, z),
              `${where}: ${model.parts[path.from]!.id} to ${model.parts[path.to]!.id} crosses ${id}`,
            );
      for (const { index, id } of stations) {
        const { x, z, plate } = places[index]!;
        if (plate === null) continue;
        for (const other of stations) {
          const there = places[other.index]!;
          const { shape } = there;
          const [across, deep] = shape === null ? [there.right, there.front] : [shape.width / 2, shape.depth / 2];
          const high = shape?.height ?? { Buffer: 0.7, Source: 2, Sink: 3.2 }[other.type as string] ?? 2.35;
          for (const right of [-0.5, 0, 0.5])
            for (const front of [-0.5, 0, 0.5]) {
              const [px, pz] = [x + plate.dx + right * plate.width, z + plate.dz + front * plate.depth];
              // Everybody looks along the diagonal: what is so high hides the floor as far behind it and to its left.
              const from = Math.max(0, there.x - across - px, there.z - deep - pz);
              const to = Math.min(high, there.x + across - px, there.z + deep - pz);
              assert.ok(from >= to - 1e-9, `${where}: ${other.id} hides the plate of ${id}`);
            }
        }
      }
    }
  });
