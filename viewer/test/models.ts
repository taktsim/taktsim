// The reference models of benchmarks/models, as the drawing reads them, and shapes for them.
import { readdirSync, readFileSync } from 'node:fs';
import { parse } from 'yaml';
import type { ModelDocument } from '../src/generated/model.ts';
import { readModel } from '../src/model.ts';
import type { Model } from '../src/model.ts';
import type { Three } from '../src/motion.ts';
import { Shapes } from '../src/shapes.ts';
import type { Solid } from '../src/shapes.ts';

const folder = new URL('../../benchmarks/models/', import.meta.url);

export const document = (text: string): ModelDocument => parse(text) as ModelDocument;

export function read(text: string): Model {
  const doc = document(text);
  const named = [...(doc.materials ?? []), ...(doc.products ?? [])].map((entry) => entry.id);
  return readModel(doc, named);
}

export const referenceModels: ReadonlyMap<string, Model> = new Map(
  readdirSync(folder)
    .filter((name) => name.endsWith('.yaml'))
    .sort()
    .map((name) => [name, read(readFileSync(new URL(name, folder), 'utf8'))]),
);

/** A box of a size, as the program sends it. */
export const box = (width: number, depth: number, height: number): Solid => {
  const [x, y] = [width / 2, depth / 2];
  const round = (z: number): number[] => [-x, -y, z, x, -y, z, x, y, z, -x, y, z];
  return { block: [...round(0), ...round(height)] };
};

/** Shapes that are one box each, for the stations of these ids. */
export const boxes = (sizes: Readonly<Record<string, Three>>): Shapes =>
  new Shapes({
    shapes: Object.fromEntries(
      Object.entries(sizes).map(([id, size]) => [
        id,
        { size, work: [0, 0, size[2]], motions: [], parts: [{ solids: [box(...size)], tone: 0 }] },
      ]),
    ),
    stations: Object.fromEntries(Object.keys(sizes).map((id) => [id, id])),
    units: {},
  });
