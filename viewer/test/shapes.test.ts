import assert from 'node:assert/strict';
import { test } from 'vitest';
import { toFloor, toPixels } from '../src/camera.ts';
import { layOut, shapeUnder } from '../src/layout.ts';
import type { Motion } from '../src/motion.ts';
import { shapesLines } from '../src/notice.ts';
import { Shapes, triangles } from '../src/shapes.ts';
import type { Mesh, Piece, ShapesFile, Solid } from '../src/shapes.ts';
import { german } from '../src/words.de.ts';
import { english } from '../src/words.ts';
import { box, boxes, read } from './models.ts';

type Point = readonly [number, number, number];

const minus = (a: Point, b: Point): Point => [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
const dot = (a: Point, b: Point): number => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
const cross = (a: Point, b: Point): Point => [
  a[1] * b[2] - a[2] * b[1],
  a[2] * b[0] - a[0] * b[2],
  a[0] * b[1] - a[1] * b[0],
];
const at = (numbers: Float32Array, i: number): Point => [numbers[i * 3]!, numbers[i * 3 + 1]!, numbers[i * 3 + 2]!];

const draw = (solid: Solid, motions: readonly Motion[] = []): Mesh => {
  const part: Piece = { solids: [solid], tone: 0, ...(motions.length > 0 && { moves: motions.map((_, i) => i) }) };
  return triangles([part], motions, () => [0, 0]);
};

/** Its triangles: their corners, the way they look by the order of those, and the way their first corner says. */
const sides = (mesh: Mesh): { corners: Point[]; looks: Point; says: Point }[] =>
  Array.from({ length: mesh.index.length / 3 }, (_, i) => {
    const corners = [0, 1, 2].map((k) => at(mesh.corner, mesh.index[i * 3 + k]!));
    const [a, b, c] = corners as [Point, Point, Point];
    return { corners, looks: cross(minus(b, a), minus(c, a)), says: at(mesh.normal, mesh.index[i * 3]!) };
  });

const CYLINDER: Solid = { round: [0, 0, 0, 0, 0, 2, 0.5, 0, 0, 0, 0.3, 0], taper: 1 };
const TURN: Motion = { axis: 'up', around: [0, 0, 0], degrees: 90, course: 'round' };

test('only the three sides of a box that anybody sees are drawn, unless it turns', () => {
  const looks = (mesh: Mesh): string[] =>
    [...new Set(sides(mesh).map(({ says }) => says.map(Math.round).join()))].sort();
  assert.deepEqual(looks(draw(box(1, 2, 3))), ['0,0,1', '0,1,0', '1,0,0']);
  assert.equal(looks(draw(box(1, 2, 3), [{ slide: [1, 0, 0], course: 'swing' }])).length, 3);
  assert.equal(looks(draw(box(1, 2, 3), [TURN])).length, 6);
  // One turn among its joints is enough.
  assert.equal(looks(draw(box(1, 2, 3), [{ slide: [1, 0, 0], course: 'swing' }, TURN])).length, 6);
});

test('every triangle looks out of its solid, the way that its corners say', () => {
  const cone: Solid = { round: [0, 0, 0, 1, 1, 1, 0.5, -0.5, 0, 0.2, 0.2, -0.4], taper: 0 };
  const funnel: Solid = { round: [0, 0, 0, 0, 0, 2, 0.5, 0, 0, 0, -0.3, 0], taper: 2 };
  const wedge: Solid = {
    block: [-1, -1, 0, 1, -1, 0, 1, 1, 0, -1, 1, 0, -1, -1, 1, 1, -1, 1, 1, 1, 0, -1, 1, 0],
  };
  for (const [solid, inside] of [
    [box(1, 2, 3), [0, 1.5, 0]],
    [wedge, [0, 0.2, -0.5]],
    [CYLINDER, [0, 1, 0]],
    [cone, [0.3, 0.3, 0.3]],
    [funnel, [0, 1, 0]],
  ] as const)
    for (const mesh of [draw(solid), draw(solid, [TURN])]) {
      assert.ok(mesh.index.length > 0);
      for (const { corners, looks, says } of sides(mesh)) {
        assert.ok(dot(looks, minus(corners[0]!, inside)) > 0, JSON.stringify([solid, corners]));
        assert.ok(dot(looks, says) > 0, JSON.stringify([solid, corners, says]));
      }
    }
});

test('a solid that turns is closed: every edge has a side on either hand', () => {
  for (const solid of [box(1, 2, 3), CYLINDER]) {
    const edges = new Map<string, number>();
    for (const { corners } of sides(draw(solid, [TURN])))
      corners.forEach((corner, i) => {
        const both = [corner, corners[(i + 1) % 3]!].map((point) => point.map((n) => n.toFixed(4)).join());
        for (const [key, one] of [
          [both.join('/'), 1],
          [both.toReversed().join('/'), -1],
        ] as const)
          edges.set(key, (edges.get(key) ?? 0) + one);
      });
    assert.deepEqual(
      [...edges.values()].filter((count) => count !== 0),
      [],
    );
  }
});

test('the outline runs where two sides meet, not where two triangles of one side do', () => {
  const mesh = draw(box(1, 1, 1));
  for (let i = 0; i < mesh.corner.length / 3; i++) {
    const edges = [...mesh.inside.subarray(i * 4, i * 4 + 4)];
    // Each corner is on two of the four edges, and as far as it can be from the others.
    assert.deepEqual(
      edges.sort((a, b) => a - b),
      [0, 0, 1, 1],
    );
  }
});

test('a part keeps its tone, its light and its motions', () => {
  const cube = { solids: [box(1, 1, 1)] };
  const slide: Motion = { slide: [1, 2, 3], course: 'hold' };
  const grow: Motion = { grow: 0.25, around: [1, 2, 3], steps: [0, 0, 1, 1] };
  const looks = (part: Partial<Piece>): { look: number[]; moves: number[] } => {
    const file: Omit<ShapesFile, 'file' | 'errors'> = {
      shapes: {
        s: { size: [2, 2, 2], work: [0, 0, 1], motions: [TURN, slide, grow], parts: [{ ...cube, tone: 0, ...part }] },
      },
      stations: { cut: 's' },
      units: {},
    };
    const { mesh } = new Shapes(file).station({ id: 'cut', type: 'Machine' })!;
    // Every corner of the part says the same.
    const same = (numbers: Float32Array, each: number): number[] => {
      for (let i = 0; i < numbers.length; i++) assert.equal(numbers[i], numbers[i % each]);
      return [...numbers.subarray(0, each)].map((n) => Math.round(n * 100) / 100);
    };
    return { look: same(mesh.look, 4), moves: same(mesh.moves, 3) };
  };
  // Its tone, whether it shines, what its light follows, and what one looks through.
  assert.deepEqual(looks({ tone: 2 }), { look: [0.2, 0, -1, 0], moves: [-1, -1, -1] });
  assert.deepEqual(looks({ lit: true, moves: [1] }), { look: [0, 1, -1, 0], moves: [1, -1, -1] });
  assert.deepEqual(looks({ lit: 0, moves: [2, 0] }), { look: [0, 1, 0, 0], moves: [2, 0, -1] });
  assert.deepEqual(looks({ lit: false, signal: true }).look, [0, 1, -2, 0]);
  assert.deepEqual(looks({ tone: 3 }).look, [0, 0, -1, 1]);
  assert.deepEqual(looks({ tone: 4 }).look, [0, 0, -1, 2]);

  const { kinds, ways } = triangles([{ ...cube, tone: 0 }], [TURN, slide, grow], () => [0, 0]);
  assert.deepEqual([...kinds.subarray(0, 4)], [3, 0, 4, 0]);
  // To the right, up and to the front.
  assert.deepEqual([...ways.subarray(0, 4)], [0, 0, 0, Math.fround(Math.PI / 2)]);
  assert.deepEqual([...ways.subarray(4, 12)], [1, 3, 2, 0, 1, 3, 2, 0.25]);
});

const FILE = {
  shapes: { s: { size: [2, 1, 3], work: [0, 0, 1], motions: [], parts: [{ solids: [box(1, 1, 1)], tone: 0 }] } },
  stations: { cut: 's', queue: 's', dock: 's' },
  units: { door: { parts: [{ solids: [box(0.6, 0.5, 0.2)], tone: 0 }] } },
} as const;

test('only what works with units has a shape, and each unit has its own or that of all others', () => {
  const shapes = new Shapes({ ...FILE, shapes: { s: { ...FILE.shapes.s, parts: [...FILE.shapes.s.parts] } } });
  const height = (id: string, type: 'Machine' | 'Split' | 'Buffer' | 'Sink'): number | undefined =>
    shapes.station({ id, type })?.height;
  assert.equal(height('cut', 'Machine'), 3);
  assert.equal(height('cut', 'Split'), 3);
  assert.equal(height('queue', 'Buffer'), undefined);
  assert.equal(height('dock', 'Sink'), undefined);
  assert.equal(height('weld', 'Machine'), undefined);
  assert.equal(shapes.unit('door')?.width, 0.6);
  assert.equal(shapes.unit('lid'), null);
  const others = new Shapes({ shapes: {}, stations: {}, units: FILE.units, other_units: FILE.units.door });
  assert.equal(others.unit('lid')?.depth, 0.5);
});

test('the mark of a variant lies on the highest part with room for it', () => {
  const moved = (solid: Solid, right: number, up: number): Solid => ({
    block: (solid as { block: readonly number[] }).block.map(
      (n, i) => n + (i % 3 === 0 ? right : i % 3 === 2 ? up : 0),
    ),
  });
  const part = (solid: Solid): Piece => ({ solids: [solid], tone: 0 });
  const unit = (...parts: Piece[]) => new Shapes({ shapes: {}, stations: {}, units: { a: { parts } } }).unit('a')!;
  const base = part(box(0.6, 0.5, 0.2));
  const handle = part(moved(box(0.1, 0.1, 0.2), 0.3, 0.2));
  const both = unit(base, handle);
  assert.deepEqual(both.mark, [0, 0, 0.2]);
  assert.ok(Math.abs(both.height - 0.4) < 1e-9 && Math.abs(both.width - 0.7) < 1e-9);
  assert.deepEqual(
    unit(handle).mark.map((n) => Math.round(n * 10) / 10),
    [0.3, 0, 0.4],
  );
});

test('a hand finds a shape by what is seen of it, and by its plate', () => {
  const model = read(`
model: {name: x}
components: [{id: a, type: Source}, {id: cut, type: Machine, cycle_time: 1s}, {id: z, type: Sink}]
flow: [[a, cut, z]]
`);
  const layout = layOut(model, new Map(), boxes({ cut: [2, 2, 3] }));
  const place = layout.places[1]!;
  const [camera, size] = [
    { x: 3, z: 1, zoom: 40 },
    { width: 800, height: 600 },
  ];
  const under = (x: number, z: number, y: number): number | null =>
    shapeUnder(place, ...toFloor(camera, size, ...toPixels(camera, size, x, z, y)));
  const { x, z, plate } = place;
  // Its top, its two sides that are seen, and the plate; nearer to the person is nearer.
  for (const [dx, dz, y] of [
    [0.9, 0.9, 3],
    [-0.9, -0.9, 3],
    [1, 0, 0.1],
    [0, 1, 0.1],
    [plate!.dx, plate!.dz, 0],
  ] as const)
    assert.notEqual(under(x + dx, z + dz, y), null, `${String(dx)} ${String(dz)} ${String(y)}`);
  assert.ok(under(x + 0.9, z + 0.9, 3)! > under(x + 1, z, 0.1)!);
  // Beside it, above it, and on the floor before it.
  for (const [dx, dz, y] of [
    [1.2, 0, 0],
    [0, 0, 5.2],
    [plate!.dx, plate!.dz + plate!.depth / 2 + 0.1, 0],
  ] as const)
    assert.equal(under(x + dx, z + dz, y), null, `${String(dx)} ${String(dz)} ${String(y)}`);
  assert.equal(shapeUnder(layout.places[0]!, 0, 0), null);
});

test('what is wrong with the file of shapes is said, in both languages, for as long as it is', () => {
  const error = { path: 'shapes.s.size', message: '`x` is no key', line: 3, example: '{width: 1}' };
  const file = { file: 'line.shapes.yaml', errors: [error] } as unknown as Parameters<typeof shapesLines>[1];
  for (const words of [english, german]) {
    const lines = shapesLines(words, file).join('\n');
    for (const part of ['line.shapes.yaml', 'shapes.s.size', '3', '`x` is no key'])
      assert.ok(lines.includes(part), part);
  }
  assert.deepEqual(shapesLines(english, { file: 'line.shapes.yaml', errors: [] }), []);
  assert.deepEqual(shapesLines(english, null), []);
});
