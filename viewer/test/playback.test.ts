// Everything that can happen to the page, in the orders in which it can happen, with the lines it then shows.
import assert from 'node:assert/strict';
import { test } from 'vitest';
import type { LoadError } from '../src/error.ts';
import { noticeLines, warningLines } from '../src/notice.ts';
import { PATIENCE, Playback } from '../src/playback.ts';
import type { Playable } from '../src/playback.ts';
import { german } from '../src/words.de.ts';
import { english } from '../src/words.ts';

const FILE = 'line.yaml';
const typo: LoadError[] = [{ type: 'model.value', message: 'no such type' }];
const stalled: LoadError[] = [{ type: 'run.stalled', message: 'nothing moves' }];
const run = (end: number, complete = false): Playable & { end: number } => ({ end, complete, again: () => undefined });

/** A page that plays a whole run of 1,000 s and stands at 500 s. */
function watching(): { play: Playback<Playable>; lines: () => string[] } {
  const play = new Playback<Playable>();
  play.start(run(1000, true), 0);
  play.change(0);
  play.seek(500);
  play.play(true);
  return { play, lines: () => noticeLines(english, play) };
}

test('each warning about the model says where it is, what it is and what helps, in its own words', () => {
  const warning: LoadError = {
    type: 'model.unused_calendar',
    message: 'no component follows the calendar `day`',
    path: 'components[3]',
    file: FILE,
    line: 8,
    found: 'day',
    allowed: 'a calendar that is named',
  };
  const { file: _, line: __, ...bare } = warning;
  assert.equal(warningLines(english, null), null);
  assert.equal(warningLines(english, { file: FILE, warnings: [] }), null);
  assert.deepEqual(warningLines(english, { file: FILE, warnings: [warning, { ...warning, file: 'hours.yaml' }] }), {
    title: '2 warnings about the model',
    lines: [
      'line 8, components[3]: no component follows the calendar `day`',
      'Allowed: a calendar that is named.',
      'hours.yaml, line 8, components[3]: no component follows the calendar `day`',
      'Allowed: a calendar that is named.',
    ],
  });
  // A stored run and a saved page name no file.
  const said = warningLines(german, { file: 'taktsim-core-1', warnings: [bare] })!;
  assert.deepEqual(
    [said.title, said.lines[0]],
    ['1 Warnung zum Modell', 'components[3]: no component follows the calendar `day`'],
  );
});

test('an edited version is shown once it holds the moment, which stays', () => {
  const { play, lines } = watching();
  const next = run(100);
  play.start(next, 0);
  assert.equal(play.change(10), null);
  next.end = 600;
  assert.equal(play.change(20), next);
  assert.deepEqual([play.time, play.playing, lines()], [500, true, []]);
});

for (const late of [false, true])
  test(`a new run that ends before the moment: the page goes to its end, ${late ? 'also after it was shown' : 'at once'}`, () => {
    const { play, lines } = watching();
    const next = run(100);
    play.start(next, 0);
    if (late) {
      assert.equal(play.change(PATIENCE), next);
      play.advance(0.1);
      assert.deepEqual([play.time, lines()], [500, []]);
    }
    play.finish([]);
    play.change(PATIENCE + 1);
    play.advance(0.1);
    assert.deepEqual([play.time, play.playing], [100, false]);
    assert.deepEqual(lines(), ['The run ends at 00:01:40, before the moment you wanted to see.']);
  });

test('a file saved broken while a new version is awaited: the error stays, over a dimmed drawing', () => {
  const { play, lines } = watching();
  play.start(run(100), 0);
  play.report(FILE, typo);
  play.change(PATIENCE);
  assert.equal(play.stale, true);
  assert.deepEqual(lines(), ['line.yaml does not load. You see the last version that did.', 'no such type']);
  play.report(FILE, []);
  assert.deepEqual([play.stale, lines()], [false, []]);
});

test('an edited model whose run fails: the reason stays, and the page does not wait', () => {
  const { play, lines } = watching();
  const next = run(0);
  play.start(next, 0);
  play.change(PATIENCE);
  next.end = 60;
  play.finish(stalled);
  play.report(FILE, stalled);
  play.advance(0.1);
  assert.deepEqual([play.time, play.stale], [60, false]);
  const reason = ['The run of line.yaml stopped at 00:01:00.', 'nothing moves'];
  assert.deepEqual(lines(), [...reason, 'The run ends at 00:01:00, before the moment you wanted to see.']);
  play.seek(10);
  assert.deepEqual(lines(), reason);
  play.play(true);
  play.advance(10);
  assert.deepEqual([play.playing, lines()], [false, reason]);
});

test('the same run once more: the moment stays, and so does the error until the server speaks of it', () => {
  const play = new Playback<Playable>();
  const log: string[] = [];
  const begin = (header: string): void => {
    const recording = { ...run(1000), again: () => log.push(`${header} again`) };
    play.begin(
      header,
      () => {
        log.push(header);
        return recording;
      },
      0,
    );
  };
  const lines = (): string[] => noticeLines(english, play);
  const error = ['line.yaml does not load. You see the last version that did.', 'no such type'];
  begin('first');
  const first = play.change(0);
  play.finish([]);
  play.seek(500);
  play.report(FILE, typo);
  begin('first');
  assert.deepEqual(
    [log, play.newest, play.time, play.stale, lines()],
    [['first', 'first again'], first, 500, true, error],
  );
  // Its blocks and its end come again: the server has not spoken of the file yet.
  play.finish([]);
  assert.deepEqual([play.stale, lines()], [true, error]);
  play.report(FILE, []);
  assert.deepEqual([play.stale, lines()], [false, []]);
  // A version that is still waited for is the newest run too.
  begin('second');
  begin('second');
  assert.deepEqual(log.slice(2), ['second', 'second again']);
  // Another run is a new version of the file, which loaded.
  play.report(FILE, typo);
  begin('third');
  assert.deepEqual([log.at(-1), play.stale, lines()], ['third', false, []]);
});

test('an old drawing that plays to its end keeps the error', () => {
  const { play, lines } = watching();
  play.report(FILE, typo);
  play.advance(100);
  assert.equal(play.time, 1000);
  assert.equal(play.stale, true);
  assert.deepEqual(lines(), [
    'line.yaml does not load. You see the last version that did.',
    'no such type',
    'The run ends here, at 00:16:40.',
  ]);
});

test('a model that cannot be run: with a recording it is shown as it stands, without one the old drawing is dimmed', () => {
  const noSeed: LoadError[] = [{ type: 'run.no_seed', message: 'no seed' }];
  const { play, lines } = watching();
  play.report(FILE, noSeed);
  assert.equal(play.stale, true);
  assert.deepEqual(lines(), ['line.yaml cannot be run. You see the last version that did.', 'no seed']);
  play.start(run(0), 0);
  play.finish(noSeed);
  play.report(FILE, noSeed);
  play.change(1);
  assert.equal(play.stale, false);
  assert.deepEqual(lines(), ['line.yaml cannot be run.', 'no seed']);
});

test('an edit taken back shows the errors of the run again', () => {
  const { play, lines } = watching();
  play.finish(stalled);
  play.report(FILE, stalled);
  play.report(FILE, typo);
  assert.equal(play.stale, true);
  play.report(FILE, stalled);
  assert.equal(play.stale, false);
  assert.equal(lines()[0], 'The run of line.yaml stopped at 00:16:40.');
});

test('a moment pointed to is waited for, unless the person goes elsewhere', () => {
  const { play, lines } = watching();
  play.point(700);
  play.advance(1);
  assert.deepEqual([play.time, play.playing], [700, false]);
  // Not computed as far yet.
  const next = run(100);
  play.start(next, 0);
  play.change(PATIENCE);
  play.point(800);
  play.advance(1);
  assert.deepEqual([play.time, lines()], [800, []]);
  play.seek(50);
  next.end = 900;
  play.advance(1);
  assert.equal(play.time, 50);
  play.point(950);
  play.finish([]);
  play.advance(1);
  assert.deepEqual([play.time, lines()], [900, ['The run ends at 00:15:00, before the moment you wanted to see.']]);
});

test('who was brought elsewhere can go back, or stay', () => {
  const { play } = watching();
  play.point(700);
  // A second one before they have gone back: they still want the place that was theirs.
  play.point(null);
  play.point(900);
  assert.deepEqual([play.time, play.playing, play.left], [900, false, { time: 500, playing: true }]);
  play.back();
  assert.deepEqual([play.time, play.playing, play.left], [500, true, null]);
  play.back();
  assert.equal(play.time, 500);
  play.play(false);
  play.point(null);
  assert.deepEqual([play.time, play.playing], [500, false]);
});

test('the page learns that the person has moved the clock since somebody pointed', () => {
  const { play } = watching();
  play.point(700);
  play.advance(1);
  assert.equal(play.movedOn, false);
  play.seek(710);
  assert.equal(play.movedOn, true);
  play.point(800);
  assert.equal(play.movedOn, false);
  play.play(true);
  assert.equal(play.movedOn, true);
});

test('the way back leads to a moment that an edited run has yet to reach', () => {
  const back = (): ReturnType<typeof watching> & { next: ReturnType<typeof run> } => {
    const all = watching();
    all.play.point(100);
    const next = run(200);
    all.play.start(next, 0);
    all.play.change(0);
    all.play.back();
    all.play.advance(1);
    assert.deepEqual([all.play.time, all.lines()], [500, []]);
    return { ...all, next };
  };
  const reached = back();
  reached.next.end = 900;
  reached.play.advance(1);
  assert.deepEqual([reached.play.time, reached.play.playing], [560, true]);
  const { play, lines } = back();
  play.finish([]);
  play.advance(1);
  assert.deepEqual([play.time, lines()], [200, ['The run ends at 00:03:20, before the moment you wanted to see.']]);
});

test('what the page says of a moment names its local date and time', () => {
  const play = new Playback<Playable>();
  play.start({ ...run(3600, true), model: { local: [{ from: 0, zero: Date.UTC(2026, 2, 2, 6) / 1000 }] } }, 0);
  play.change(0);
  play.remark = 'ends';
  assert.deepEqual(noticeLines(english, play), ['The run ends here, at Mon 2 Mar 2026, 07:00:00.']);
});

test('the clock waits for a run that is still computed, and while a hand holds it', () => {
  const { play, lines } = watching();
  const next = run(510);
  play.start(next, 0);
  play.change(0);
  play.advance(1);
  assert.deepEqual([play.time, play.playing, lines()], [510, true, []]);
  next.end = 2000;
  play.held = true;
  play.advance(1);
  assert.equal(play.time, 510);
  play.held = false;
  play.advance(1);
  assert.equal(play.time, 570);
});

test('an error says where it is, what is allowed and how to mend it, and nothing twice', () => {
  const { play, lines } = watching();
  play.report(FILE, [
    {
      type: 'model.reference',
      file: 'week/orders.csv',
      line: 5,
      path: 'orders[3].product',
      message: 'no product `frme`',
      found: 'frme',
      allowed: 'frame or door',
      example: 'frame',
      fix: [{ action: 'set', path: 'orders[3].product', value: 'frame' }],
    },
    { file: '/home/me/line.yaml', line: 2, path: 'a', message: 'gone', fix: [{ action: 'remove', path: 'a' }] },
  ]);
  assert.deepEqual(lines().slice(1), [
    'week/orders.csv, line 5, orders[3].product: no product `frme`',
    'Allowed: frame or door. Example: frame',
    'Fix: set orders[3].product to "frame"',
    'line 2, a: gone',
    'Fix: remove a',
  ]);
});

test('an included file with the name of the model is named, and errors of a run are not called errors of the file', () => {
  const { play, lines } = watching();
  play.report(FILE, [{ type: 'model.value', file: 'cell/line.yaml', line: 3, message: 'bad' }]);
  assert.equal(lines()[1], 'cell/line.yaml, line 3: bad');
  const full: LoadError[] = [{ type: 'store.write', message: 'no space' }];
  play.finish(full);
  play.report(FILE, full);
  assert.deepEqual(lines(), ['The run of line.yaml stopped at 00:16:40.', 'no space']);
});

test('a recording that ended before the day: the clock stays where the day begins, and a line says why', () => {
  const play = new Playback<Playable>();
  const cut: Playable = { ...run(500), from: 600 };
  play.start(cut, 0);
  play.change(PATIENCE);
  play.advance(0.1);
  assert.deepEqual([play.time, play.remark], [600, null], 'it may still come');
  play.play(true);
  play.finish([]);
  play.advance(0.1);
  assert.deepEqual([play.time, play.playing], [600, false]);
  for (const [words, said] of [
    [english, /^The recording ended at 00:08:20, before this day/],
    [german, /^Die Aufnahme endete bei 00:08:20, vor diesem Tag/],
  ] as const)
    assert.match(noticeLines(words, play)[0]!, said);
  play.seek(100);
  play.play(true);
  play.advance(0.1);
  assert.deepEqual([play.time, play.playing, play.remark], [600, false, 'ends before day']);
});

test('a run that is shown from a later moment on opens there, and goes no further back', () => {
  const play = new Playback<Playable>();
  play.start({ ...run(1000, true), from: 600 }, 0);
  play.change(0);
  assert.equal(play.time, 600);
  play.seek(100);
  assert.equal(play.time, 600);
  play.seek(700);
  assert.equal(play.time, 700);
});
