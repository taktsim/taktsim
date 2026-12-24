// What stations and units with a shape of their own put into the arrays that are drawn. All else is checked by pictures.
import assert from 'node:assert/strict';
import { test } from 'vitest';
import type { Batch, Batches, Moments } from '../src/batch.ts';
import { layOut } from '../src/layout.ts';
import { batchesFor, SceneBuilder } from '../src/scene.ts';
import type { Frame } from '../src/scene.ts';
import { TOP } from '../src/shaders.ts';
import { pathKey } from '../src/run.ts';
import type { Tracks } from '../src/run.ts';
import { NO_SHAPES, Shapes } from '../src/shapes.ts';
import { THEMES } from '../src/theme.ts';
import { box } from './models.ts';
import { mostRises, played, wild } from './played.ts';
import { run } from './run.ts';

const recording = run();
const { model } = recording;

const SHAPES = new Shapes({
  shapes: {
    saw: {
      size: [2, 2, 2],
      work: [0.4, 0.3, 1.5],
      motions: [
        { slide: [0, 0, -1], course: 'swing' },
        { slide: [0, 0, -1], course: 'hold' },
        { slide: [0, 0, -1], course: 'round' },
        { grow: 0, around: [0, 0, 1], steps: [0, 0.2, 0.25, 0.8, 0.5, 0.2] },
      ],
      parts: [{ solids: [box(1, 1, 1)], tone: 0, lit: true, moves: [0] }],
    },
  },
  stations: { cut: 'saw' },
  units: {},
  other_units: { parts: [{ solids: [box(0.4, 0.3, 0.2)], tone: 0 }] },
});

/** What is drawn at a moment of the run. */
function build(time: number, given: Partial<Frame> = {}, shapes = SHAPES): Batches {
  const layout = layOut(model, new Map(), shapes);
  const batches = batchesFor(model, shapes);
  const { x, z } = layout.places[1]!;
  new SceneBuilder(model, layout, batches, shapes).build(recording.at(time), {
    time,
    now: 1e6,
    speed: 1,
    paused: false,
    theme: THEMES.dark,
    calm: false,
    camera: { x, z, zoom: 40 },
    size: { width: 1600, height: 900 },
    born: model.parts.map(() => 0),
    ...given,
  });
  return batches;
}

/** Of that, the copies of the saw and their moments, its plate, and the units. */
function drawn(
  time: number,
  given: Partial<Frame> = {},
): { saw: Batch; moments: Moments; plates: Batch; units: Batch } {
  const { copies, plates } = build(time, given);
  const [saw, units] = copies.map(({ batch }) => batch) as [Batch, Batch];
  assert.equal(copies[1]!.moments, null);
  return { saw, moments: copies[0]!.moments!, plates, units };
}

const strength = (colour: number): number => colour >>> 24;
/** How far the copy is out on each motion: out and back, out and staying, steadily on, and by steps. */
const outs = ({ moments }: { moments: Moments }): string[] =>
  [...moments.outs[0].subarray(0, 4)].map((amount) => amount.toFixed(3));
/** How bright what shines with each of them is. */
const glows = ({ moments }: { moments: Moments }): string[] =>
  [...moments.glows[0].subarray(0, 4)].map((amount) => (amount / 255).toFixed(2));

test('a shape is drawn once, with its plate and the eight steps on that', () => {
  const { saw, plates } = drawn(6);
  assert.equal(saw.count, 1);
  assert.equal(plates.count, 10);
  // 4 of 20 s are 2 steps, the last of them just begun.
  const lit = [...plates.lights.subarray(2, 10)].filter((light) => strength(light) > 0);
  assert.equal(lit.length, 2);
});

test('what else stands on the floor is drawn before the plates, and the ways and the units after them', () => {
  // The Source has 5 boxes and the Sink 2, with or without the saw between them.
  assert.equal(build(6).standing.count, 7);
  const plain = build(6, {}, NO_SHAPES);
  assert.deepEqual([plain.standing.count, plain.standing.most, plain.plates.count], [0, 0, 0]);
  assert.ok(plain.boxes.count > build(6).boxes.count + 7);
});

test('its parts move with the cycle, and stand still while that is interrupted', () => {
  assert.deepEqual(outs(drawn(7)), ['0.500', '1.000', '0.250', '0.800']);
  // Down from 10 s to 15 s, after 8 of 20 s.
  assert.deepEqual(outs(drawn(11)), outs(drawn(14)));
  assert.deepEqual(outs(drawn(11))[2], '0.400');
  // At the end of the cycle all is back, and without one each is where a cycle begins.
  assert.deepEqual(outs(drawn(26.999)).slice(0, 2), ['0.000', '0.000']);
  assert.deepEqual(outs(drawn(40)), REST);
});

const REST = ['0.000', '0.000', '0.000', '0.200'];

test('nothing moves for who wants less motion, nor when nobody could follow it', () => {
  assert.deepEqual(outs(drawn(7, { calm: true })), REST);
  // The cycle of 20 s is over in less than a tenth of a second.
  assert.deepEqual(outs(drawn(7, { speed: 210 })), REST);
  assert.deepEqual(outs(drawn(7, { speed: 190 })), ['0.500', '1.000', '0.250', '0.800']);
  assert.deepEqual(outs(drawn(7, { speed: 3600, paused: true })), ['0.500', '1.000', '0.250', '0.800']);
});

test('what shines with a motion follows it, and shines evenly for who wants less motion', () => {
  // What works has 0.95 of the light.
  const [exact, even] = [
    ['0.47', '0.95', '0.24', '0.76'],
    ['0.47', '0.76', '0.47', '0.33'],
  ];
  assert.deepEqual(glows(drawn(7, { paused: true })), exact);
  assert.deepEqual(glows(drawn(7, { speed: 3600, paused: true })), exact);
  assert.deepEqual(glows(drawn(7, { calm: true })), even);
  assert.deepEqual(glows(drawn(7, { calm: true, paused: true })), even);
  // In play it goes straight on between four values a second (`glow.test.ts`).
  glows(drawn(7)).forEach((light, i) => {
    assert.ok(Math.abs(Number(light) - Number(exact[i])) < 0.03, `${light} is not ${exact[i]!}`);
  });
  // A signal lamp and the plate show the state, whatever the light of the work does.
  assert.deepEqual(glows(drawn(12, { paused: true })), ['0.00', '0.00', '0.00', '0.00']);
});

test('its parts shine only while it works, and the plate shows every state', () => {
  const at = (time: number): { lit: number; plate: number; kind: number } => {
    const { saw, moments, plates } = drawn(time, { paused: true });
    // A signal lamp has the light of the plate, and its colour.
    assert.equal(moments.states[0], plates.lights[1]);
    return { lit: strength(saw.lights[0]!), plate: strength(plates.lights[1]!), kind: plates.origins[7]! };
  };
  const [works, down, waits] = [at(6), at(12), at(40)];
  assert.ok(works.lit > 200 && works.plate === works.lit && works.kind === TOP.plain);
  assert.ok(down.lit === 0 && down.plate > 0 && down.kind === TOP.crossed);
  assert.ok(waits.lit === 0 && waits.plate === 0);
});

test('a unit has its shape, and lies where the shape of the station says', () => {
  const { units } = drawn(9);
  assert.equal(units.count, 1);
  const { x, z } = layOut(model, new Map(), SHAPES).places[1]!;
  const lies = [...units.origins.subarray(0, 3)];
  [x + 0.4, 1.5, z + 0.3].forEach((where, i) => {
    assert.ok(Math.abs(lies[i]! - where) < 1e-4, `${lies.join()} is not ${String(where)}`);
  });
  // From far away it is a box.
  assert.equal(drawn(9, { camera: { x, z, zoom: 5 } }).units.count, 0);
});

/** What is seen from near by at the middle of everything that is drawn while a busy station plays, picture by picture. */
function watched(speed: number, paused: boolean, shapes: Shapes): number[][] {
  const { track } = wild(0.15 * speed, 5);
  const tracks = recording.at(6)!;
  // Eight units in a second of watching.
  const arrived = Array.from({ length: 200 }, (_, i) => (i * speed) / 8);
  const left = arrived.map((at) => at + (0.7 * speed) / 8);
  const same = <T>(value: T): T[] => arrived.map(() => value);
  const visits = { arrived, left, leftMax: left, unit: same(0), from: same(0), end: same('moved' as const) };
  const all: Tracks = {
    ...tracks,
    from: 0,
    components: tracks.components.map((component, i) => (i === 1 ? { ...track, visits } : component)),
    passes: new Map([[pathKey(0, 1), arrived]]),
  };
  const layout = layOut(model, new Map(), shapes);
  const batches = batchesFor(model, shapes);
  const { x, z } = layout.places[1]!;
  const scene = new SceneBuilder(model, layout, batches, shapes);
  const seen: (readonly number[])[][] = [];
  for (let i = 0; i < 600; i++) {
    const time = 4 * speed + (i / 60) * speed;
    const now = 1e6 + (i / 60) * 1000;
    const size = { width: 1600, height: 900 };
    const born = model.parts.map(() => 0);
    scene.build(all, {
      time,
      now,
      speed,
      paused,
      theme: THEMES.dark,
      calm: false,
      camera: { x, z, zoom: 60 },
      size,
      born,
    });
    const boxes: (readonly number[])[] = [];
    for (const { count, origins, sizes, lights } of [batches.standing, batches.plates, batches.boxes])
      for (let k = 0; k < count; k++) {
        const [cx, y, cz] = origins.subarray(k * 4) as unknown as [number, number, number];
        const [w, h, d] = sizes!.subarray(k * 3) as unknown as [number, number, number];
        boxes.push([cx, cz, w / 2, d / 2, y + h, (strength(lights[k]!) / 255) * ((lights[k]! & 255) / 255)]);
      }
    seen.push(boxes);
  }
  const spots = new Map(seen.flat().map(([cx, cz]) => [`${cx!.toFixed(1)} ${cz!.toFixed(1)}`, [cx!, cz!] as const]));
  // What is seen from above there: the light of the highest.
  return [...spots.values()].map(([px, pz]) =>
    seen.map((boxes) => {
      let [high, light] = [-1, 0];
      for (const [cx, cz, w, d, top, its] of boxes as [number, number, number, number, number, number][])
        if (Math.abs(px - cx) < w && Math.abs(pz - cz) < d && top > high) [high, light] = [top, its];
      return light;
    }),
  );
}

test('nothing that is drawn of a busy station near by flashes more than three times in a second', () => {
  for (const shapes of [NO_SHAPES, SHAPES]) {
    // Where all just follows the run, it does.
    assert.ok(Math.max(...watched(60, true, shapes).map((light) => mostRises(light, 60))) > 3);
    for (const speed of [10, 60, 3600])
      for (const light of watched(speed, false, shapes)) assert.ok(mostRises(light, 60) <= 3);
  }
});

/** The line with units that come to its station at these times and leave it at those, seen from near by. */
function player(speed: number, arrived: number[], left: number[], type: 'Machine' | 'Assembly' = 'Machine') {
  const { track } = played({ capacity: 1, cycle: 'fixed', mean: 20, gap: 0, seed: 1 });
  const tracks = recording.at(6)!;
  const same = <T>(value: T): T[] => arrived.map(() => value);
  const visits = { arrived, left, leftMax: left, unit: same(0), from: same(0), end: same('moved' as const) };
  const components = tracks.components.map((component, i) => (i === 1 ? { ...track, visits } : component));
  const all: Tracks = { ...tracks, from: 0, components, passes: new Map([[pathKey(0, 1), arrived]]) };
  const line = { ...model, parts: model.parts.map((part, i) => (i === 1 ? { ...part, type } : part)) };
  const layout = layOut(line);
  const batches = batchesFor(line, NO_SHAPES);
  const scene = new SceneBuilder(line, layout, batches);
  const { x, z } = layout.places[1]!;
  const born = line.parts.map(() => 0);
  const [camera, size] = [
    { x, z, zoom: 60 },
    { width: 1600, height: 900 },
  ];
  return (seconds: number): Batch => {
    const [time, now] = [seconds * speed, 1e6 + seconds * 1000];
    scene.build(all, { time, now, speed, paused: false, theme: THEMES.dark, calm: false, camera, size, born });
    return batches.boxes;
  };
}

/** In how many pictures the units have moved since the one before, between two of the four moments of each second. */
function glides(speed: number, arrived: number[], left: number[], from: number, to: number): number {
  const picture = player(speed, arrived, left);
  let [moved, before, step] = [0, '', -1];
  for (let i = from * 60; i < to * 60; i++) {
    const { count, origins, sizes } = picture((i + 0.5) / 60);
    const units: number[] = [];
    // A unit is a box of this width.
    for (let k = 0; k < count; k++)
      if (Math.abs(sizes![k * 3]! - 0.66) < 1e-6) units.push(...origins.subarray(k * 4, k * 4 + 3));
    const now = units.join();
    if (now !== before && Math.floor(i / 15) === step) moved++;
    [before, step] = [now, Math.floor(i / 15)];
  }
  return moved;
}

test('units that come and go together glide near by, and those of a flow that is too fast never do', () => {
  // A kit of four parts every 20 s, which leaves at once as well.
  const kits = Array.from({ length: 40 }, (_, i) => 20 + Math.floor(i / 4) * 20);
  const gone = kits.map((at) => at + 15);
  assert.ok(glides(1, kits, gone, 19, 100) > 300);
  // Two and a half in each second of watching: in a second and a quarter that is now three, now four.
  const steady = Array.from({ length: 100 }, (_, i) => i * 24);
  const next = steady.map((at) => at + 20);
  assert.equal(glides(60, steady, next, 5, 30), 0);
  // Slower, they glide.
  assert.ok(glides(20, steady, next, 5, 30) > 100);
});

test('the tool of an Assembly passes no place more than three times in a second', () => {
  let strokes = 0;
  // Cycles of 20 s that take from 0.2 s to 10 s of watching.
  for (const lasts of [0.2, 0.4, 0.6, 0.7, 1, 1.4, 2, 2.7, 4, 10]) {
    const picture = player(20 / lasts, [], [], 'Assembly');
    const tops: number[] = [];
    for (let i = 0; i < 900; i++) {
      const { count, origins, sizes } = picture(2 + i / 60);
      for (let k = 0; k < count; k++)
        if (Math.abs(sizes![k * 3]! - 0.8) < 1e-6 && Math.abs(sizes![k * 3 + 1]! - 0.3) < 1e-6)
          tops.push(origins[k * 4 + 1]!);
    }
    assert.equal(tops.length, 900);
    for (let height = 0.9; height < 1.8; height += 0.05) {
      const light = tops.map((low) => (low < height && height < low + 0.3 ? 1 : 0));
      const most = mostRises(light, 60);
      assert.ok(most <= 3, `${String(most)} at ${String(lasts)} s`);
      strokes = Math.max(strokes, most);
    }
  }
  assert.ok(strokes > 1);
});
