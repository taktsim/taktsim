import assert from 'node:assert/strict';
import { test } from 'node:test';
import { german } from '../src/words.de.ts';
import { english } from '../src/words.ts';

/** Every text of a language by its place, with each function called on its own marks. */
function texts(value: unknown, path = ''): Map<string, string> {
  if (typeof value === 'string') return new Map([[path, value]]);
  if (typeof value === 'function') {
    const marks = ['⟨1⟩', '⟨2⟩', '⟨3⟩'];
    const call = value as (...given: unknown[]) => string;
    return new Map([
      [path, path === '.fix' ? call([marks[0], marks[1]]) : path === '.number' ? call(1.25, 1) : call(...marks)],
    ]);
  }
  return new Map(Object.entries(value as object).flatMap(([key, one]) => [...texts(one, `${path}.${key}`)]));
}

/** The same in both languages. */
const ALIKE = new Set([
  '.takt',
  '.keyList.5.0',
  '.keyList.7.0',
  '.keyList.8.0',
  '.keyList.9.0',
  '.keyList.10.0',
  '.keyList.11.0',
]);

test('every text exists in both languages, and says everything it is given', () => {
  const [en, de] = [texts(english), texts(german)];
  assert.deepEqual([...de.keys()].sort(), [...en.keys()].sort());
  for (const [path, text] of en) {
    const other = de.get(path)!;
    assert.notEqual(text.trim(), '', path);
    assert.notEqual(other.trim(), '', path);
    if (!ALIKE.has(path)) assert.notEqual(other, text, path);
    assert.deepEqual((other.match(/⟨\d⟩/g) ?? []).sort(), (text.match(/⟨\d⟩/g) ?? []).sort(), path);
  }
  assert.deepEqual([english.number(1234.56, 1), german.number(1234.56, 1)], ['1234.6', '1234,6']);
});
