import assert from 'node:assert/strict';
import { test } from 'vitest';
import type { LayoutFile, Saved, Wanted } from '../src/positions.ts';
import { ByHand } from '../src/positions.ts';
import { layoutLines } from '../src/notice.ts';
import { english } from '../src/words.ts';

const file = (positions: LayoutFile['positions'], version: string): LayoutFile => ({
  file: 'line.layout.json',
  positions,
  version,
  errors: [],
});
const turn = (): Promise<void> => new Promise((resolve) => setImmediate(resolve));

/** A page and a server whose answers the test gives one by one. */
function page(): {
  hand: ByHand;
  asked: Wanted[];
  answer: (saved: Saved) => Promise<void>;
  at: (id: string) => number | undefined;
} {
  const asked: Wanted[] = [];
  const waiting: ((saved: Saved) => void)[] = [];
  const hand = new ByHand(
    (wanted) => {
      asked.push(wanted);
      return new Promise((resolve) => waiting.push(resolve));
    },
    () => undefined,
  );
  const answer = async (saved: Saved): Promise<void> => {
    waiting.shift()!(saved);
    await turn();
  };
  return { hand, asked, answer, at: (id) => hand.positions.get(id)?.x };
}

test('nothing is moved before the server has told of a file', () => {
  const { hand, asked } = page();
  hand.put(['weld'], { x: 1, y: 1 });
  assert.deepEqual([hand.positions.size, asked.length, hand.undo()], [0, 0, false]);
});

test('moves in quick succession are written one after the other, each on the version before', async () => {
  const { hand, asked, answer, at } = page();
  hand.heard(file({ cut: { x: 5, y: 0 } }, 'a'));
  for (const x of [1, 2, 3]) hand.put(['weld'], { x, y: 0 });
  assert.equal(asked.length, 1);
  // The echo of the first write must not take back the later moves, whether it comes before the answer or after.
  hand.heard(file(asked[0]!.positions, 'b'));
  assert.equal(at('weld'), 3);
  await answer({ version: 'b' });
  assert.equal(asked.length, 2);
  await answer({ version: 'c' });
  hand.heard(file(asked[1]!.positions, 'c'));
  assert.equal(asked.length, 2);
  assert.deepEqual(asked[1], { positions: { cut: { x: 5, y: 0 }, weld: { x: 3, y: 0 } }, version: 'b' });
  assert.equal(at('weld'), 3);
  // All three can still be taken back.
  assert.ok(hand.undo() && at('weld') === 2 && hand.undo() && hand.undo());
  assert.deepEqual([at('weld'), at('cut'), hand.undo()], [undefined, 5, false]);
  await answer({ version: 'd' });
  await answer({ version: 'e' });
  assert.deepEqual(asked.at(-1), { positions: { cut: { x: 5, y: 0 } }, version: 'd' });
});

test('when somebody else changes the file, the file wins, and the page says so', async () => {
  const { hand, asked, answer, at } = page();
  hand.heard(file({}, 'a'));
  hand.put(['weld'], { x: 1, y: 0 });
  hand.put(['weld'], { x: 2, y: 0 });
  hand.heard(file({ weld: { x: 9, y: 9 } }, 'z'));
  await answer('changed');
  assert.deepEqual([at('weld'), asked.length], [9, 1]);
  assert.deepEqual(layoutLines(english, hand), [english.layoutChanged]);
  hand.put(['weld'], { x: 3, y: 0 });
  assert.equal(asked[1]!.version, 'z');
  await answer({ version: 'y' });
  assert.deepEqual(layoutLines(english, hand), []);
});

test('a move that cannot be written stays on the page, which says that it is not kept', async () => {
  const { hand, answer, at } = page();
  hand.heard(file({}, 'a'));
  hand.put(['weld'], { x: 1, y: 0 });
  await answer({ message: 'the folder is read-only' });
  assert.equal(at('weld'), 1);
  assert.deepEqual(layoutLines(english, hand), ['The move is not saved: the folder is read-only']);
});

test('a file that does not load is named with its error', () => {
  const { hand } = page();
  hand.heard({ ...file({}, 'a'), errors: [{ line: 3, message: 'expected a number' }] });
  assert.deepEqual(layoutLines(english, hand), [
    english.layoutNotRead('line.layout.json'),
    'line 3: expected a number',
  ]);
});

test('putting back takes only what was moved by hand out of the file', async () => {
  const { hand, asked, answer } = page();
  hand.heard(file({ cut: { x: 5, y: 0 }, weld: { x: 6, y: 0 } }, 'a'));
  hand.put(['cut'], null);
  assert.deepEqual(asked[0]!.positions, { weld: { x: 6, y: 0 } });
  await answer({ version: 'b' });
});

test('a file that does not load is never written over, and everything stays where it was', async () => {
  const { hand, asked, answer, at } = page();
  hand.heard(file({ cut: { x: 5, y: 0 } }, 'a'));
  hand.put(['weld'], { x: 1, y: 0 });
  hand.heard({ ...file({}, 'b'), errors: [{ line: 3, message: 'expected a comma' }] });
  await answer('changed');
  hand.put(['weld'], { x: 2, y: 0 });
  assert.deepEqual([hand.open, hand.undo(), asked.length, at('cut'), at('weld')], [false, false, 1, 5, 1]);
  hand.heard(file({ cut: { x: 6, y: 0 } }, 'c'));
  assert.deepEqual([hand.open, at('cut'), at('weld')], [true, 6, undefined]);
  hand.put(['weld'], { x: 2, y: 0 });
  assert.equal(asked[1]!.version, 'c');
  await answer({ version: 'd' });
});

test('news of a change by somebody else before the answer to a write: the next move builds on the change', async () => {
  const { hand, asked, answer, at } = page();
  hand.heard(file({}, 'a'));
  hand.put(['weld'], { x: 1, y: 0 });
  hand.heard(file({ weld: { x: 1, y: 0 }, cut: { x: 7, y: 0 } }, 'z'));
  await answer({ version: 'b' });
  assert.deepEqual([at('cut'), layoutLines(english, hand)], [7, []]);
  hand.put(['weld'], { x: 2, y: 0 });
  assert.deepEqual(asked[1], { positions: { weld: { x: 2, y: 0 }, cut: { x: 7, y: 0 } }, version: 'z' });
  await answer({ version: 'y' });
});

test('late news of its own writes takes nothing back', async () => {
  const { hand, asked, answer, at } = page();
  hand.heard(file({}, '0'));
  for (let x = 1; x <= 20; x++) {
    hand.put(['weld'], { x, y: 0 });
    await answer({ version: String(x) });
    // Two writes late.
    if (x > 2) hand.heard(file(asked[x - 3]!.positions, String(x - 2)));
    assert.equal(at('weld'), x);
  }
  assert.deepEqual([asked.length, asked.at(-1)!.version, layoutLines(english, hand)], [20, '19', []]);
  // Somebody goes back to a version that this page wrote and never heard of: the next write finds out.
  hand.heard(file(asked[18]!.positions, '19'));
  hand.put(['weld'], { x: 30, y: 0 });
  await answer('changed');
  assert.deepEqual([at('weld'), layoutLines(english, hand)], [19, [english.layoutChanged]]);
  hand.put(['weld'], { x: 31, y: 0 });
  assert.equal(asked.at(-1)!.version, '19');
  await answer({ version: '21' });
  assert.deepEqual(layoutLines(english, hand), []);
});

for (const late of [false, true])
  test(`a lost answer to a write that was done is no failure, ${late ? 'also when the news comes later' : 'when the news came before'}`, async () => {
    const { hand, asked, answer, at } = page();
    hand.heard(file({}, 'a'));
    hand.put(['weld'], { x: 1, y: 0 });
    if (!late) hand.heard(file(asked[0]!.positions, 'b'));
    await answer({ message: 'network' });
    assert.equal(layoutLines(english, hand).length, late ? 1 : 0);
    if (late) hand.heard(file(asked[0]!.positions, 'b'));
    assert.deepEqual([at('weld'), layoutLines(english, hand)], [1, []]);
    hand.put(['weld'], { x: 2, y: 0 });
    assert.equal(asked[1]!.version, 'b');
    await answer({ version: 'c' });
  });

test('without anywhere to write, the positions of the file are shown and nothing is moved', () => {
  const hand = new ByHand(null, () => undefined);
  hand.heard(file({ cut: { x: 5, y: 0 } }, 'a'));
  hand.put(['cut'], { x: 1, y: 1 });
  assert.deepEqual([hand.open, hand.positions.get('cut')?.x, hand.undo()], [false, 5, false]);
});
