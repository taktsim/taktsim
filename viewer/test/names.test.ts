// Names that give way to plates (ADR-0066 §4).
import assert from 'node:assert/strict';
import { test } from 'vitest';
import { toPixels } from '../src/camera.ts';
import type { Layout, Place } from '../src/layout.ts';
import { Plates } from '../src/names.ts';
import type { Box } from '../src/names.ts';

const size = { width: 800, height: 600 };
const plate = { dx: 0, dz: 0, width: 2.4, depth: 1.1 };
const at = (...places: (readonly [x: number, z: number])[]): Layout =>
  ({ places: places.map(([x, z]) => ({ x, z, plate }) as unknown as Place) }) as unknown as Layout;
const box = (left: number, top: number, width = 60, height = 20): Box => ({ left, top, width, height });
const camera = { x: 0, z: 0, zoom: 40 };
const seen = (layout: Layout, from = camera): Plates => {
  const plates = new Plates(layout);
  plates.look(from, size);
  return plates;
};
const moved = (one: Box, by: { dx: number; dy: number }): Box => ({
  ...one,
  left: one.left + by.dx,
  top: one.top + by.dy,
});

/** Whether a point of the plate, or of the edge that one sees, is under a name: looked at point by point. */
function hides(name: Box, [x, z]: readonly [number, number], from = camera): boolean {
  // The view keeps straight lines straight, so every point lies between the corners: a plate whose
  // corners are all beside the name, by more than the last digits could be off, has no point under it.
  const corners = [-0.5, 0.5].flatMap((a) =>
    [-0.5, 0.5].flatMap((b) => [0, 0.23].map((y) => toPixels(from, size, x + a * 2.4, z + b * 1.1, y))),
  );
  const across = corners.map(([px]) => px);
  const down = corners.map(([, py]) => py);
  if (Math.max(...across) < name.left - 1 || Math.min(...across) > name.left + name.width + 1) return false;
  if (Math.max(...down) < name.top - 1 || Math.min(...down) > name.top + name.height + 1) return false;
  for (let a = 0; a <= 40; a++)
    for (let b = 0; b <= 40; b++)
      for (const y of [0, 0.23]) {
        const [px, py] = toPixels(from, size, x + (a / 40 - 0.5) * 2.4, z + (b / 40 - 0.5) * 1.1, y);
        if (px > name.left && px < name.left + name.width && py > name.top && py < name.top + name.height) return true;
      }
  return false;
}

test('a name covers a plate where it is over it, and not where only its corners come near', () => {
  const plates = seen(at([0, 0]));
  assert.ok(plates.covered(box(370, 290)));
  assert.ok(!plates.covered(box(370, 400)));
  // The plate lies aslant: at the right above it is floor.
  const [right] = toPixels(camera, size, 1.2, -0.55);
  assert.ok(!plates.covered(box(right - 15, 255, 60, 12)));
  assert.ok(!seen({ places: [{ plate: null }] } as unknown as Layout).any);
});

test('after a move, and when shapes come or go, the plates are where the layout has them then', () => {
  const layout = at([0, 0]);
  const name = box(370, 290);
  const plates = seen(layout);
  assert.ok(plates.covered(name));
  // As the page lays a line out again: into the same object.
  Object.assign(layout, at([5, 0]));
  plates.look(camera, size);
  assert.ok(!plates.covered(name));
  Object.assign(layout, { places: [{ plate: null }] });
  plates.look(camera, size);
  assert.equal(plates.any, false);
  assert.ok(!plates.covered(name));
  Object.assign(layout, at([5, 0], [0, 0]));
  plates.look(camera, size);
  assert.ok(plates.covered(name));
});

test('wherever a name is, it comes to cover no plate, by a short way', () => {
  let last = 1;
  const random = (): number => (last = (last * 48271) % 2147483647) / 2147483647;
  let gaveWay = 0;
  for (let i = 0; i < 400; i++) {
    const zoom = 11 + random() * 60;
    const places = Array.from({ length: 6 }, () => [random() * 16 - 8, random() * 16 - 8] as const);
    const from = { x: random(), z: random(), zoom };
    const plates = seen(at(...places), from);
    const name = box(250 + random() * 300, 200 + random() * 200, 30 + random() * 120, 20 + random() * 16);
    const covers = places.some((place) => hides(name, place, from));
    if (covers) assert.ok(plates.covered(name));
    const given = plates.giveWay(name, [], -1, true)!;
    assert.equal(given.way === -1, !plates.covered(name));
    assert.ok(!places.some((place) => hides(moved(name, given), place, from)));
    if (!covers) continue;
    gaveWay++;
    const near = plates.giveWay(name, [], -1, false);
    if (near === null) assert.ok(Math.hypot(given.dx, given.dy) > Math.max(64, 1.6 * zoom));
    else assert.ok(Math.hypot(near.dx, near.dy) <= Math.max(64, 1.6 * zoom));
  }
  assert.ok(gaveWay > 60);
});

test('it goes down first, not onto another name, and stays with its way while that is not much longer', () => {
  const plates = seen(at([0, 0]));
  const [, front] = toPixels(camera, size, 1.2, 0.55);
  const [, rear] = toPixels(camera, size, -1.2, -0.55, 0.23);
  // As far from the end of the plate at the front as from the one at the back.
  const name = box(370, (front + rear) / 2 - 10);
  const down = plates.giveWay(name, [], -1, false)!;
  assert.ok(down.dy > 0 && down.dx === 0);
  assert.ok(plates.giveWay(name, [moved(name, down)], -1, false)!.dy < 0);
  assert.ok(plates.giveWay(name, [], 1, false)!.dy < 0);
  assert.ok(plates.giveWay(moved(name, { dx: 0, dy: 15 }), [], 1, false)!.dy > 0);
});

test('the name of what is selected goes as far as it must, and any other is left out there', () => {
  // Plates all around it.
  const plates = seen(
    at(...[-3, -2, -1, 0, 1, 2, 3].flatMap((x) => [-3, -2, -1, 0, 1, 2, 3].map((z) => [2.4 * x, 1.2 * z] as const))),
  );
  const name = box(330, 290, 140, 20);
  assert.equal(plates.giveWay(name, [], -1, false), null);
  assert.ok(!plates.covered(moved(name, plates.giveWay(name, [], -1, true)!)));
});

test('in a hall full of plates each name is held against those near it only', () => {
  // 500 plates as near as they can stand, and a name on each: every one has to give way, or to go.
  const places = Array.from({ length: 500 }, (_, i) => [(i % 25) * 3, Math.floor(i / 25) * 4] as const);
  const from = { x: 36, z: 38, zoom: 11.2 };
  const plates = seen(at(...places), from);
  const names = places.map(([x, z]) => {
    const [left, top] = toPixels(from, size, x, z);
    return box(left - 40, top - 10, 80, 36);
  });
  const placed: Box[] = [];
  for (const name of names) {
    assert.ok(plates.covered(name));
    const given = plates.giveWay(name, placed, -1, false);
    if (given !== null) placed.push(moved(name, given));
  }
  // Against all of them it would be 500 for each, and each round.
  assert.ok(plates.looked / names.length < 400, String(plates.looked / names.length));
});
