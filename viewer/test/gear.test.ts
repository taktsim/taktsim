// Where equipment stands in the drawing (ADR-0069).
import assert from 'node:assert/strict';
import { test } from 'vitest';
import { layOut } from '../src/layout.ts';
import { read } from './models.ts';

test('equipment stands apart from the line, behind the people, with room for its pieces', () => {
  const model = read(`
components:
  - {id: source, type: Source}
  - {id: load, type: Machine, cycle_time: 20s, attaches: pallets}
  - {id: unload, type: Machine, cycle_time: 20s, releases: pallets}
  - {id: sink, type: Sink}
  - {id: hands, type: Operator, people: 2}
  - {id: pallets, type: Equipment, count: 7}
  - {id: gripper, type: Equipment, count: 1}
flow: [[source, load, unload, sink]]
model: {name: x}
`);
  assert.deepEqual(
    model.parts.map((part) => part.pieces),
    [0, 0, 0, 0, 0, 7, 1],
  );
  const { places } = layOut(model);
  const [load, hands, pallets, gripper] = [places[1]!, places[4]!, places[5]!, places[6]!];
  assert.ok(hands.z + hands.front < load.z - load.back);
  assert.ok(pallets.z + pallets.front < hands.z - hands.back);
  assert.ok(pallets.left > gripper.left && pallets.front > gripper.front);
  assert.ok(pallets.x + pallets.right < gripper.x - gripper.left);
});
