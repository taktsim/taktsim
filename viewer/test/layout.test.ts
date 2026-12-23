import assert from 'node:assert/strict';
import { test } from 'node:test';
import { layOut } from '../src/layout.ts';
import type { Place } from '../src/layout.ts';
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
