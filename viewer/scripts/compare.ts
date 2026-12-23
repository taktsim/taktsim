// Compares what the page reads in a recording with what the engine's own state says, for every reference model
// (ADR-0061 §4, D4): between any two instants, played forward and reached by a jump. Run it with `npm run compare`;
// it needs cargo, which builds the program that writes both.
import { execFileSync } from 'node:child_process';
import { closeSync, mkdtempSync, openSync, readFileSync, readSync, readdirSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { basename, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { BlockRecording } from '../src/recording/recording.ts';
import type { Header } from '../src/recording/recording.ts';
import type { ComponentTrack, Tracks } from '../src/run.ts';
import { cycleProgress, delivered, eachInside, lastAt, scrapped, sharesSoFar, stateIndex } from '../src/tracks.ts';
import { waitAt } from '../src/waits.ts';

/** What the program writes per moment (crates/taktsim-run/examples/moments.rs). */
interface Moment {
  time: number;
  components: Component[];
}
interface Component {
  state: { name: string; since: number; working: boolean } | null;
  times: Record<string, number>;
  wait: { reason: string; on: number[] } | null;
  delivered: number;
  scrapped: number;
  takt: number | null;
  units: Unit[];
}
interface Unit {
  arrived: number;
  from: number | null;
  material: number;
  variant: number;
  orders: number[];
  cycle: { started: number; work: number | null; done: number } | null;
}

/** Moments that are jumped to, per model. */
const JUMPS = 200;
/** How far a time in seconds may be off: the page counts in floating-point numbers. */
const NEAR = 2e-6;
/** The same for a sum of many times. */
const NEAR_SUM = 1e-5;

const near = (a: number, b: number, by = NEAR): boolean => Math.abs(a - b) <= by;
const same = (a: readonly unknown[], b: readonly unknown[]): boolean =>
  a.length === b.length && a.every((value, i) => value === b[i]);

type Say = (what: string, page: unknown, engine: unknown) => void;

function compareState(tracks: Tracks, track: ComponentTrack, engine: Component, time: number, say: Say): void {
  const states = track.station ?? track.line ?? track.calendar;
  if (engine.state === null || states === null) {
    if (engine.state !== states) say('has a state', states !== null, engine.state !== null);
    return;
  }
  const i = stateIndex(states, time);
  // The page has a name of its own for a finished station that waits for its Line to move.
  const name = states.state[i] === 'held' ? 'blocked' : states.state[i];
  if (name !== engine.state.name) say('state', name, engine.state.name);
  if (!near(states.since[i]!, engine.state.since)) say('state since', states.since[i], engine.state.since);
  if (states.working[i] !== engine.state.working) say('work goes on', states.working[i], engine.state.working);
  if (track.station === null) return;
  const shares: Record<string, number> = sharesSoFar(tracks, track, time);
  for (const [state, spent] of Object.entries(engine.times)) {
    const page = (shares[state]! + (state === 'blocked' ? shares['held']! : 0)) * time;
    if (!near(page, spent, NEAR_SUM)) say(`time ${state}`, page, spent);
  }
}

function compareUnits(tracks: Tracks, track: ComponentTrack, engine: Component, time: number, say: Say): void {
  const inside: number[] = [];
  eachInside(track, time, (visit) => inside.push(visit));
  if (inside.length !== engine.units.length) {
    say('units', inside.length, engine.units.length);
    return;
  }
  const { cycles, visits } = track;
  const open = new Map<number, number>();
  if (engine.units.length > 0)
    for (let i = lastAt(cycles.start, time); i >= 0; i--) if (cycles.end[i]! > time) open.set(cycles.unit[i]!, i);
  inside.forEach((visit, i) => {
    const unit = visits.unit[visit]!;
    const { arrived, from, material, variant, orders, cycle } = engine.units[i]!;
    if (!near(visits.arrived[visit]!, arrived)) say('unit arrived', visits.arrived[visit], arrived);
    if (visits.from[visit] !== (from ?? -1)) say('unit from', visits.from[visit], from);
    // A unit that its Source still holds gets its material and variant with its first move, and the page has them before.
    if (material !== 0 && tracks.units.material[unit] !== material)
      say('material', tracks.units.material[unit], material);
    if (variant !== 0 && tracks.units.variant[unit] !== variant) say('variant', tracks.units.variant[unit], variant);
    if (!same(tracks.units.orders[unit]!, orders)) say('orders', tracks.units.orders[unit], orders);
    const page = open.get(unit);
    if (page === undefined || cycle === null) {
      if ((page === undefined) !== (cycle === null)) say('has a cycle', page !== undefined, cycle !== null);
      return;
    }
    if (!near(cycles.start[page]!, cycle.started)) say('cycle began', cycles.start[page], cycle.started);
    if (cycle.work === null) return;
    if (!near(cycles.work[page]!, cycle.work)) say('cycle takes', cycles.work[page], cycle.work);
    const progress = cycleProgress(tracks, track, page, time);
    const done = cycle.work > 0 ? cycle.done / cycle.work : 1;
    if (!near(progress, done)) say('cycle done', progress, done);
  });
}

/** Everything the page reads of one component. */
function compare(
  tracks: Tracks,
  track: ComponentTrack,
  isSink: boolean,
  engine: Component,
  time: number,
  say: Say,
): void {
  compareState(tracks, track, engine, time, say);
  compareUnits(tracks, track, engine, time, say);
  // Elsewhere than in a Sink the page counts what was handed on.
  if (isSink && delivered(track, time) !== engine.delivered) say('delivered', delivered(track, time), engine.delivered);
  if (scrapped(track, time) !== engine.scrapped) say('scrapped', scrapped(track, time), engine.scrapped);
  const last = lastAt(track.advances, time);
  const takt = last < 0 ? null : track.advances[last]!;
  if (takt === null || engine.takt === null ? takt !== engine.takt : !near(takt, engine.takt))
    say('takt began', takt, engine.takt);
  const wait = waitAt(track, time);
  if (wait?.reason !== engine.wait?.reason || !same(wait?.on ?? [], engine.wait?.on ?? []))
    say('waits', wait, engine.wait);
}

/** The recording as the page gets it, from the frames in the file. */
function readRecording(path: string): BlockRecording {
  const bytes = readFileSync(path);
  let recording: BlockRecording | null = null;
  for (let at = 0; at < bytes.length;) {
    const length = bytes.readUInt32LE(at);
    const body = bytes.subarray(at + 5, at + 4 + length);
    if (bytes[at + 4] === 0) recording = new BlockRecording(JSON.parse(body.toString('utf8')) as Header);
    else recording!.add(new Uint8Array(body));
    at += 4 + length;
  }
  return recording!;
}

/** Where each line of a file begins, and its end: the file is too large to hold as one text. */
function lineStarts(file: number): number[] {
  const starts = [0];
  const chunk = Buffer.alloc(1 << 20);
  for (let at = 0; ;) {
    const count = readSync(file, chunk, 0, chunk.length, at);
    if (count === 0) return starts;
    for (let i = chunk.indexOf(10); i >= 0 && i < count; i = chunk.indexOf(10, i + 1)) starts.push(at + i + 1);
    at += count;
  }
}

/** Compares one model and says what differs; returns how many readings do. */
function compareModel(directory: string, name: string): number {
  const recording = readRecording(join(directory, `${name}.rec`));
  const file = openSync(join(directory, `${name}.jsonl`), 'r');
  const starts = lineStarts(file);
  const count = starts.length - 1;
  const first = new Map<string, { count: number; example: string }>();
  let differences = 0;
  const look = (how: string, line: number): void => {
    const bytes = Buffer.alloc(starts[line + 1]! - starts[line]!);
    readSync(file, bytes, 0, bytes.length, starts[line]!);
    const { time, components } = JSON.parse(bytes.toString('utf8')) as Moment;
    const tracks = recording.at(time);
    components.forEach((engine, i) => {
      const say: Say = (what, page, says) => {
        differences++;
        const key = `${how}: ${what}`;
        const example = `${recording.model.parts[i]!.id} at ${String(time)} s: page ${JSON.stringify(page)}, engine ${JSON.stringify(says)}`;
        const known = first.get(key) ?? { count: 0, example };
        first.set(key, { ...known, count: known.count + 1 });
      };
      if (tracks === null) say('has arrived', false, true);
      else compare(tracks, tracks.components[i]!, recording.model.parts[i]!.type === 'Sink', engine, time, say);
    });
  };
  for (let line = 0; line < count; line++) look('played', line);
  // Jumps back and forth, the same ones each time.
  let random = 12345;
  for (let jump = 0; jump < JUMPS; jump++) {
    random = (random * 1_103_515_245 + 12_345) % 2_147_483_648;
    look('jumped', random % count);
  }
  closeSync(file);
  console.log(
    `${name}: ${String(count)} moments played, ${String(JUMPS)} jumped to, ${String(differences)} differences`,
  );
  for (const [key, { count: times, example }] of first)
    console.log(`  ${key}, ${String(times)} times, first ${example}`);
  if (count === 0) throw new Error(`${name} has no moments`);
  return differences;
}

const root = fileURLToPath(new URL('../../', import.meta.url));
const models = readdirSync(join(root, 'benchmarks/models'))
  .filter((file) => file.endsWith('.yaml'))
  .map((file) => join(root, 'benchmarks/models', file));
// A Line that changes over as one, which no reference model has, and the line of the reality check.
models.push(join(root, 'benchmarks/try-it/joint-changeover/line.yaml'));
models.push(join(root, 'benchmarks/reality-check/heavy_clay.yaml'));

const directory = mkdtempSync(join(tmpdir(), 'taktsim-compare-'));
let differences = 0;
try {
  const cargo = ['build', '--release', '--locked', '-p', 'taktsim-run', '--example', 'moments'];
  execFileSync('cargo', cargo, { cwd: root, stdio: 'inherit' });
  const program = join(root, 'target/release/examples/moments');
  for (const model of models) {
    execFileSync(program, [directory, model], { stdio: 'inherit' });
    const name = basename(model, '.yaml');
    differences += compareModel(directory, name);
    rmSync(join(directory, `${name}.jsonl`));
  }
} finally {
  rmSync(directory, { recursive: true, force: true });
}
if (differences > 0) {
  console.error('the page does not read what the engine says');
  process.exitCode = 1;
}
