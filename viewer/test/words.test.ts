import assert from 'node:assert/strict';
import { test } from 'vitest';
import { firstLanguage, keep, setting } from '../src/settings.ts';
import { german } from '../src/words.de.ts';
import { english } from '../src/words.ts';

/** Every text of a language by its place, with each function called on its own marks. */
function texts(value: unknown, path = ''): Map<string, string> {
  if (typeof value === 'string') return new Map([[path, value]]);
  if (typeof value === 'function') {
    const marks = ['⟨1⟩', '⟨2⟩', '⟨3⟩'];
    const call = value as (...given: unknown[]) => string;
    const given: Readonly<Record<string, unknown[]>> = {
      '.fix': [[marks[0], marks[1]]],
      '.number': [1.25, 1],
      '.date': [1, 30, 2, 2026],
      '.stops.ifWaiting': [marks[0], [marks[1], marks[2]]],
      '.stops.trying': [marks],
      '.stops.notKnown': [marks],
      '.stops.list': [marks[0], true],
      '.stops.without': [[marks[0], marks[1]], marks[2]],
    };
    return new Map([[path, call(...(given[path] ?? marks))]]);
  }
  return new Map(Object.entries(value as object).flatMap(([key, one]) => [...texts(one, `${path}.${key}`)]));
}

/** The same in both languages. */
const ALIKE = new Set(['Takt', '+ −', 'Tab', 'F', 'P', '?']);

test('every text exists in both languages, and says everything it is given', () => {
  const [en, de] = [texts(english), texts(german)];
  assert.deepEqual([...de.keys()].sort(), [...en.keys()].sort());
  for (const [path, text] of en) {
    const other = de.get(path)!;
    assert.notEqual(text.trim(), '', path);
    assert.notEqual(other.trim(), '', path);
    if (!ALIKE.has(text)) assert.notEqual(other, text, path);
    assert.deepEqual((other.match(/⟨\d⟩/g) ?? []).sort(), (text.match(/⟨\d⟩/g) ?? []).sort(), path);
  }
  assert.deepEqual([english.number(1234.56, 1), german.number(1234.56, 1)], ['1234.6', '1234,6']);
});

test('the page keeps what was chosen, and an unknown language counts as none', () => {
  const store = new Map<string, string>();
  const browser = (localStorage: unknown): void => {
    Object.defineProperty(globalThis, 'localStorage', { value: localStorage, configurable: true });
  };
  browser({
    getItem: (key: string) => store.get(key) ?? null,
    setItem: (key: string, value: string) => store.set(key, value),
  });
  assert.deepEqual(['de-AT', 'de', 'en-GB', 'fr', 'den'].map(firstLanguage), ['de', 'de', 'en', 'en', 'en']);
  keep('language', 'en');
  keep('theme', 'light');
  assert.equal(setting('theme'), 'light');
  assert.equal(firstLanguage('de-DE'), 'en');
  keep('language', 'tlh');
  assert.equal(firstLanguage('de-DE'), 'de');
  // A browser that refuses to keep anything.
  const refuse = (): never => {
    throw new Error('no');
  };
  browser({ getItem: refuse, setItem: refuse });
  keep('theme', 'dark');
  assert.equal(setting('theme'), null);
  assert.equal(firstLanguage('en'), 'en');
});
