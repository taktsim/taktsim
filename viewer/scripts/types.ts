// Writes src/generated/model.ts from the JSON Schema of the model format. Never edit that file by hand.
// `--check` fails instead if the committed file is not what the schema gives.
import { readFileSync, writeFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { compileFromFile } from 'json-schema-to-typescript';

const target = new URL('../src/generated/model.ts', import.meta.url);
const schema = new URL('../../schemas/model/1.0.json', import.meta.url);
const text = (
  await compileFromFile(fileURLToPath(schema), {
    bannerComment: '// Generated from schemas/model/1.0.json by `npm run types`. Do not edit.',
    unreachableDefinitions: false,
    format: false,
  })
).replace(/\bTaktsimModelFormat10\b/g, 'ModelDocument');

if (process.argv.includes('--check')) {
  if (readFileSync(target, 'utf8') !== text) {
    console.error('src/generated/model.ts is not what the schema gives: run `npm run types` and commit it');
    process.exit(1);
  }
} else {
  writeFileSync(target, text);
}
