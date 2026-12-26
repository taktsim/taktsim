import assert from 'node:assert/strict';
import { afterEach, test, vi } from 'vitest';
import { deliver, Frames, listen } from '../src/connection.ts';
import type { Listener } from '../src/connection.ts';

const frame = (kind: number, payload: string): number[] => {
  const bytes = new TextEncoder().encode(payload);
  return [(bytes.length + 1) & 255, (bytes.length + 1) >> 8, 0, 0, kind, ...bytes];
};

function heard(chunks: Uint8Array[]): string[] {
  const log: string[] = [];
  const listener: Listener = {
    start: (header) => log.push(`start ${JSON.stringify(header)}`),
    block: (bytes) => log.push(`block ${String(bytes.length)}`),
    end: (errors) => log.push(`end ${String(errors.length)}`),
    errors: (file, errors) => log.push(`errors ${file} ${String(errors.length)}`),
    focus: (component, time) => log.push(`focus ${String(component)} ${String(time)}`),
    layout: ({ file, version }) => log.push(`layout ${file} ${version}`),
    explained: (told) => log.push(`explained ${String(told?.answer)}`),
    shapes: ({ file, shapes }) => log.push(`shapes ${file} ${Object.keys(shapes).join()}`),
    link: (state) => log.push(state),
  };
  const frames = new Frames(deliver(listener));
  for (const chunk of chunks) frames.push(chunk);
  return log;
}

test('frames are read however the network cuts them; unknown kinds are skipped', () => {
  const bytes = new Uint8Array([
    ...frame(0, '{"run":1}'),
    ...frame(1, 'x'.repeat(300)),
    ...frame(4, ''),
    ...frame(9, 'later'),
    ...frame(2, '{"errors":[{"message":"no"}]}'),
    ...frame(3, '{"file":"line.yaml","errors":[{"message":"no"}]}'),
    ...frame(5, '{"file":"line.layout.json","positions":{},"version":"a","errors":[]}'),
    ...frame(6, '{"component":"weld","time":null}'),
    ...frame(8, '{"answer":"one","changes":[]}'),
    ...frame(7, '{"file":"line.shapes.yaml","errors":[],"shapes":{"press":{}},"stations":{},"units":{}}'),
  ]);
  const expected = [
    'start {"run":1}',
    'explained undefined',
    'block 300',
    'end 1',
    'errors line.yaml 1',
    'layout line.layout.json a',
    'focus weld null',
    'explained one',
    'shapes line.shapes.yaml press',
  ];
  assert.deepEqual(heard([bytes]), expected);
  assert.deepEqual(heard([...bytes].map((byte) => new Uint8Array([byte]))), expected);
  assert.deepEqual(heard([bytes.subarray(0, 7), bytes.subarray(7, 200), bytes.subarray(200)]), expected);
});

test('a run without an answer says so before its first block, whatever was explained before', () => {
  const [header, block, end] = [frame(0, '{}'), frame(1, 'x'), frame(2, '{}')];
  const told = frame(8, '{"answer":"one","changes":[]}');
  const said = (...frames: number[][]): string[] =>
    heard([new Uint8Array(frames.flat())]).map((line) => line.replace(/ [{\d].*/, ''));
  assert.deepEqual(said(header, told, block, block, end, header, block, block, end), [
    'start',
    'explained one',
    'block',
    'block',
    'end',
    'start',
    'explained undefined',
    'block',
    'block',
    'end',
  ]);
  assert.deepEqual(said(header, end), ['start', 'explained undefined', 'end']);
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
      link: (s) => log.push(s),
    },
    new Page(),
  );
  assert.deepEqual([log, asked, cancelled], [['connected', 'unreadable'], 1, true]);
});
