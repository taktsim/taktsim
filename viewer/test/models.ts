// The reference models of benchmarks/models, as the drawing reads them.
import { readdirSync, readFileSync } from 'node:fs';
import { parse } from 'yaml';
import type { ModelDocument } from '../src/generated/model.ts';
import { readModel } from '../src/model.ts';
import type { Model } from '../src/model.ts';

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
