import assert from 'node:assert/strict';
import { test } from 'node:test';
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
  ]);
  const expected = ['start {"run":1}', 'block 300', 'end 1', 'errors line.yaml 1'];
  assert.deepEqual(heard([bytes]), expected);
  assert.deepEqual(heard([...bytes].map((byte) => new Uint8Array([byte]))), expected);
  assert.deepEqual(heard([bytes.subarray(0, 7), bytes.subarray(7, 200), bytes.subarray(200)]), expected);
});

test('an answer the page cannot read is closed, said, and not asked for again', async (t) => {
  let cancelled = false;
  let asked = 0;
  t.mock.method(console, 'warn', () => undefined);
  t.mock.method(globalThis, 'fetch', (_: string, { signal }: { signal: AbortSignal }) => {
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
  await listen('x', { start: nothing, block: refuse, end: nothing, errors: nothing, link: (s) => log.push(s) });
  assert.deepEqual([log, asked, cancelled], [['connected', 'unreadable'], 1, true]);
});
