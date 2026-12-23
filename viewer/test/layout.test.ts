import assert from 'node:assert/strict';
import { test } from 'vitest';
import { canMove, layOut, nudged, ownPlace, settle } from '../src/layout.ts';
import type { Place, Positions } from '../src/layout.ts';
import { read, referenceModels } from './models.ts';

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
        if (other.type !== 'Line' && other.type !== 'ShiftCalendar' && other.index !== part.index)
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
  test(`${name}: what is put back goes to its own place, or beside what stands there now`, () => {
    const layout = layOut(model);
    const movable = model.parts.filter((part) => canMove(part));
    movable.forEach((part, i) => {
      const away = [part.id, { x: 500, y: 500 }] as const;
      assert.equal(ownPlace(model, new Map([away]), part.index), null, part.id);
      const { x, z } = layout.places[part.index]!;
      const other = movable[(i + 1) % movable.length]!;
      const put = new Map([[other.id, { x, y: z }]]);
      const beside = ownPlace(model, new Map([away, ...put]), part.index);
      // A calendar stands where the line leaves it room, and needs none beside.
      if (part.type !== 'ShiftCalendar' && other.type !== 'ShiftCalendar') assert.ok(beside !== null, part.id);
      if (beside !== null) put.set(part.id, beside);
      const now = layOut(model, put).places;
      assert.ok(!overlap(now[part.index]!, now[other.index]!), part.id);
    });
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
