// Blocks that the program has written, read as the page reads them. The program's own test writes the file and reads the
// same out of it in its own way (`the_page_reads_the_same_blocks` in `taktsim-run/tests/recording.rs`).
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'vitest';
import { deliver } from '../src/connection.ts';
import type { Listener } from '../src/connection.ts';
import { Playback } from '../src/playback.ts';
import { BlockRecording } from '../src/recording/recording.ts';
import type { Header } from '../src/recording/recording.ts';
import type { Tracks } from '../src/run.ts';
import { lastAt, stateIndex } from '../src/tracks.ts';

interface File {
  header: Header;
  /** In hexadecimal digits. */
  blocks: string[];
  /** Second by second: the state of the machine, how far it is on its way, and how long that was to take. */
  cut: [second: number, state: string, far: number, lasts: number][];
}
const path = new URL('../../crates/taktsim-run/tests/data/two_at_once.json', import.meta.url);
const { header, blocks, cut } = JSON.parse(readFileSync(path, 'utf8')) as File;

function recorded(): BlockRecording {
  const recording = new BlockRecording(header);
  for (const block of blocks) recording.add(Uint8Array.from(Buffer.from(block, 'hex')));
  recording.complete = true;
  return recording;
}

/** What the tracks of the page say of the machine, as in the file. */
function read(tracks: Tracks, second: number): File['cut'][number] {
  const { beats, station } = tracks.components[1]!;
  const { at, far, rate, lasts } = beats!;
  const i = lastAt(at, second);
  // With nothing in work there is no way.
  const gone = Math.max(0, far[i]! + rate[i]! * (second - at[i]!));
  return [second, station!.state[stateIndex(station!, second)]!, gone, gone === 0 ? 0 : lasts[i]! * 1e9];
}

/** Compares all that these tracks hold with what the program has read. */
function compare(tracks: Tracks): void {
  for (const [second, state, far, lasts] of cut.slice(tracks.from)) {
    const [, reads, gone, takes] = read(tracks, second);
    const says = `at ${String(second)} s: ${JSON.stringify([reads, gone, takes, state, far, lasts])}`;
    assert.equal(reads, state, says);
    assert.ok(Math.abs(gone - far) < 1e-5, says);
    if (far > 0) assert.ok(Math.abs(takes - lasts) < 10, says);
  }
}

test('what the program has written is read as the program reads it', () => {
  assert.equal(blocks.length, 2);
  assert.equal(cut.length, header.horizon + 1);
  // From the start, through both blocks.
  const played = recorded();
  let tracks = played.at(0)!;
  for (let second = 0; tracks.till < header.horizon; second++) tracks = played.at(second)!;
  assert.equal(tracks.from, 0);
  compare(tracks);
});

test('tracks that begin with a later block go on as the program does', () => {
  const tracks = recorded().at(header.horizon)!;
  assert.equal(tracks.from, 90);
  // There the machine has two units in work and is on its way: the block itself says how far.
  const [, , far] = cut[tracks.from]!;
  assert.ok(far > 0.2 && far < 0.8);
  compare(tracks);
});

test('a page that reads other columns than the program writes refuses the run by its header, and keeps what it shows', () => {
  const [state, first, ...tables] = header.columns;
  const others: (number[] | undefined)[] = [
    [state! - 2, first!, ...tables],
    [state!, first! + 1, ...tables],
    [state!, first!, ...tables.slice(1)],
    [state!, first!, ...tables, 3],
    [],
    // A program from before the header said it.
    undefined,
  ];
  const playback = new Playback<BlockRecording>();
  const start: Pick<Listener, 'start'> = {
    start: (next) => {
      playback.begin(JSON.stringify(next), () => new BlockRecording(next as Header), 0);
    },
  };
  const hear = deliver(start as Listener);
  const send = (columns: number[] | undefined): void => {
    hear(0, new TextEncoder().encode(JSON.stringify({ ...header, run: 2, columns })));
  };
  send(header.columns);
  const shown = playback.change(0);
  assert.notEqual(shown, null);
  for (const columns of others) {
    assert.throws(() => {
      send(columns);
    }, /written in another way/);
    assert.equal(playback.newest, shown);
    assert.equal(playback.change(0), null);
  }
});
