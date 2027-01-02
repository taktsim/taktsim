import assert from 'node:assert/strict';
import { afterEach, test, vi } from 'vitest';
import { deliver, Frames, listen, replay } from '../src/connection.ts';
import type { Listener } from '../src/connection.ts';

const frame = (kind: number, payload: string): number[] => {
  const bytes = new TextEncoder().encode(payload);
  return [(bytes.length + 1) & 255, (bytes.length + 1) >> 8, 0, 0, kind, ...bytes];
};

const logging = (log: string[]): Listener => ({
  start: (header) => log.push(`start ${JSON.stringify(header)}`),
  block: (bytes) => log.push(`block ${String(bytes.length)}`),
  end: (errors, result) => log.push(`end ${String(errors.length)}${result === null ? '' : ' with a result'}`),
  errors: (file, errors) => log.push(`errors ${file} ${String(errors.length)}`),
  focus: (component, time) => log.push(`focus ${String(component)} ${String(time)}`),
  layout: ({ file, version }) => log.push(`layout ${file} ${version}`),
  warnings: (file, { length }) => log.push(`warnings ${file} ${String(length)}`),
  explained: (told) => log.push(`explained ${String(told?.answer)}`),
  fit: (fit) => log.push(`fit ${String(fit?.verdict)}`),
  day: (day) => log.push(`day ${String(day?.struck.join())}`),
  shapes: ({ file, shapes }) => log.push(`shapes ${file} ${Object.keys(shapes).join()}`),
  link: (state) => log.push(state),
});

function heard(chunks: Uint8Array[]): string[] {
  const log: string[] = [];
  const frames = new Frames(deliver(logging(log)));
  for (const chunk of chunks) frames.push(chunk);
  return log;
}

test('frames are read however the network cuts them; unknown kinds are skipped', () => {
  const bytes = new Uint8Array([
    ...frame(0, '{"run":1}'),
    ...frame(1, 'x'.repeat(300)),
    ...frame(4, ''),
    ...frame(200, 'later'),
    ...frame(2, '{"errors":[{"message":"no"}]}'),
    ...frame(3, '{"file":"line.yaml","errors":[{"message":"no"}]}'),
    ...frame(5, '{"file":"line.layout.json","positions":{},"version":"a","errors":[]}'),
    ...frame(6, '{"component":"weld","time":null}'),
    ...frame(8, '{"answer":"one","changes":[]}'),
    ...frame(10, '{"parts":[],"verdict":"rejected"}'),
    ...frame(11, '{"begins":86400,"document":{},"struck":[3,5],"waits":false}'),
    ...frame(9, '{"file":"line.yaml","warnings":[{"message":"no"}]}'),
    ...frame(7, '{"file":"line.shapes.yaml","errors":[],"shapes":{"press":{}},"stations":{},"units":{}}'),
  ]);
  const expected = [
    'start {"run":1}',
    'explained undefined',
    'fit undefined',
    'day undefined',
    'block 300',
    'end 1',
    'errors line.yaml 1',
    'layout line.layout.json a',
    'focus weld null',
    'explained one',
    'fit rejected',
    'day 3,5',
    'warnings line.yaml 1',
    'shapes line.shapes.yaml press',
  ];
  assert.deepEqual(heard([bytes]), expected);
  assert.deepEqual(heard([...bytes].map((byte) => new Uint8Array([byte]))), expected);
  assert.deepEqual(heard([bytes.subarray(0, 7), bytes.subarray(7, 200), bytes.subarray(200)]), expected);
});

test('a run that nothing was found of says so before its first block, whatever was found before', () => {
  const [header, block, end] = [frame(0, '{}'), frame(1, 'x'), frame(2, '{}')];
  const told = frame(8, '{"answer":"one","changes":[]}');
  const fit = frame(10, '{"verdict":"calibrated"}');
  const said = (...frames: number[][]): string[] =>
    heard([new Uint8Array(frames.flat())]).map((line) => line.replace(/ [{\d].*/, ''));
  assert.deepEqual(said(header, told, fit, block, block, end, header, block, block, end), [
    'start',
    'explained one',
    'fit calibrated',
    'day undefined',
    'block',
    'block',
    'end',
    'start',
    'explained undefined',
    'fit undefined',
    'day undefined',
    'block',
    'block',
    'end',
  ]);
  assert.deepEqual(said(header, end), ['start', 'explained undefined', 'fit undefined', 'day undefined', 'end']);
});

afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

/** A document that can be hidden. */
class Page extends EventTarget {
  hidden = false;
  show(yes: boolean): void {
    this.hidden = !yes;
    this.dispatchEvent(new Event('visibilitychange'));
  }
}

test('a hidden page lets go of its answer, says nothing of it, and asks again when it is seen', async () => {
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });
  const turn = (): Promise<void> => new Promise((resolve) => setImmediate(resolve));
  const open = new Set<AbortSignal>();
  let asked = 0;
  vi.stubGlobal('fetch', (_: string, { signal }: { signal: AbortSignal }) => {
    asked++;
    open.add(signal);
    const body = new ReadableStream({
      start: (to) => {
        signal.addEventListener('abort', () => {
          open.delete(signal);
          to.error(new Error('aborted'));
        });
      },
    });
    return Promise.resolve(new Response(body));
  });
  const page = new Page();
  page.hidden = true;
  const links: string[] = [];
  const nothing = (): void => undefined;
  void listen(
    'x',
    {
      start: nothing,
      block: nothing,
      end: nothing,
      errors: nothing,
      focus: nothing,
      layout: nothing,
      shapes: nothing,
      explained: nothing,
      fit: nothing,
      day: nothing,
      warnings: nothing,
      link: (s) => links.push(s),
    },
    page,
  );
  await turn();
  assert.equal(asked, 0, 'hidden from the start');
  page.show(true);
  await turn();
  assert.deepEqual([asked, open.size], [1, 1]);
  // A glance at another tab changes nothing.
  page.show(false);
  vi.advanceTimersByTime(500);
  page.show(true);
  vi.advanceTimersByTime(5000);
  await turn();
  assert.deepEqual([asked, open.size], [1, 1]);
  page.show(false);
  vi.advanceTimersByTime(1000);
  await turn();
  await turn();
  assert.deepEqual([asked, open.size], [1, 0]);
  page.show(true);
  await turn();
  await turn();
  assert.deepEqual([asked, open.size], [2, 1]);
  assert.deepEqual(links, ['connected', 'connected']);
});

test('an answer the page cannot read is closed, said, and not asked for again', async () => {
  let cancelled = false;
  let asked = 0;
  vi.spyOn(console, 'warn').mockReturnValue(undefined);
  vi.stubGlobal('fetch', (_: string, { signal }: { signal: AbortSignal }) => {
    asked++;
    signal.addEventListener('abort', () => (cancelled = true));
    const body = new ReadableStream({
      start: (to) => {
        to.enqueue(new Uint8Array(frame(1, 'x')));
      },
    });
    return Promise.resolve(new Response(body));
  });
  const log: string[] = [];
  const nothing = (): void => undefined;
  const refuse = (): void => {
    throw new Error('no block');
  };
  await listen(
    'x',
    {
      start: nothing,
      block: refuse,
      end: nothing,
      errors: nothing,
      focus: nothing,
      layout: nothing,
      shapes: nothing,
      explained: nothing,
      fit: nothing,
      day: nothing,
      warnings: nothing,
      link: (s) => log.push(s),
    },
    new Page(),
  );
  assert.deepEqual([log, asked, cancelled], [['connected', 'unreadable'], 1, true]);
});

test('a saved page plays the frames it holds, however long they are', async () => {
  // Longer than what is read at once.
  const long = 4_000_000;
  const block = new Uint8Array(long + 5);
  block[4] = 1;
  new DataView(block.buffer).setUint32(0, long + 1, true);
  const saved = Buffer.concat([Buffer.from(frame(0, '{"run":1}')), block, Buffer.from(frame(2, '{}'))]);
  const log: string[] = [];
  await replay(saved.toString('base64'), logging(log));
  assert.deepEqual(log, [
    'connected',
    'start {"run":1}',
    'explained undefined',
    'fit undefined',
    'day undefined',
    `block ${String(long)}`,
    'end 0',
  ]);
});

test('a saved page that cannot be read says so', async () => {
  vi.spyOn(console, 'warn').mockImplementation(() => {});
  for (const text of ['no base64!', Buffer.from(frame(0, 'no JSON')).toString('base64')]) {
    const log: string[] = [];
    await replay(text, logging(log));
    assert.deepEqual(log, ['connected', 'unreadable']);
  }
});
