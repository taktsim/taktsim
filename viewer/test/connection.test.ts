import assert from 'node:assert/strict';
import { test } from 'node:test';
import { aboutRun, deliver, Frames } from '../src/connection.ts';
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
    end: () => log.push('end'),
    errors: (file, errors) => log.push(`errors ${file} ${String(errors.length)}`),
    connected: () => log.push('connected'),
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
    ...frame(2, '{}'),
    ...frame(3, '{"file":"line.yaml","errors":[{"message":"no"}]}'),
  ]);
  const expected = ['start {"run":1}', 'block 300', 'end', 'errors line.yaml 1'];
  assert.deepEqual(heard([bytes]), expected);
  assert.deepEqual(heard([...bytes].map((byte) => new Uint8Array([byte]))), expected);
  assert.deepEqual(heard([bytes.subarray(0, 7), bytes.subarray(7, 200), bytes.subarray(200)]), expected);
});

test('an error of the run is not taken for one of the file', () => {
  assert.equal(aboutRun([{ type: 'run.stalled', message: 'no' }]), true);
  assert.equal(aboutRun([{ type: 'view.recording_too_long', message: 'no' }]), true);
  assert.equal(aboutRun([{ type: 'model.value', message: 'no' }]), false);
  assert.equal(aboutRun([{ message: 'no' }]), false);
  assert.equal(aboutRun([]), false);
});
