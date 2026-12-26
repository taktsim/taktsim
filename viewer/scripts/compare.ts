// Compares what the page reads in a recording with what the engine's own state says, for every reference model
// (ADR-0061 §4, D4): between any two instants, played forward and reached by a jump. It needs cargo, which builds the
// program that writes both. Both are read while the run goes on, so that a run of any length needs little memory.
//
//   npm run compare                        the first 20,000 events of every model
//   npm run compare -- --whole             every run to its end; the longest take many minutes
//   npm run compare -- --whole line_c mm1  of these models only
import { execFileSync, spawn } from 'node:child_process';
import { once } from 'node:events';
import { mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { basename, join } from 'node:path';
import type { Readable } from 'node:stream';
import { fileURLToPath } from 'node:url';
import type { Flow, Part } from '../src/model.ts';
import { peek, taskOf } from '../src/recording/blocks.ts';
import { BlockRecording, LOOK_BACK } from '../src/recording/recording.ts';
import type { Header } from '../src/recording/recording.ts';
import { pathKey } from '../src/run.ts';
import type { ComponentTrack, Tracks } from '../src/run.ts';
import {
  cycleProgress,
  delivered,
  eachInside,
  lastAt,
  peopleAt,
  peopleSoFar,
  piecesAt,
  piecesSoFar,
  scrapped,
  sharesSoFar,
  stateIndex,
  whereAre,
} from '../src/tracks.ts';
import { waitAt } from '../src/waits.ts';

/** What the program writes per moment (crates/taktsim-run/examples/moments.rs). */
interface Moment {
  time: number;
  /** What holds from now on at the components where that has changed. */
  put: [number, Component][];
  /** The seconds in each state of each component, in the order of the header. */
  times: number[];
  /** The seconds done of each cycle under way, by component and by unit there. */
  done: number[];
  /** The visits that ended since the moment before: the component, when, how, and where the unit went, or -1. */
  gone: [number, number, string, number][];
}
interface Component {
  state: { name: string; since: number; working: boolean; stop: string | null } | null;
  wait: { reason: string; on: number[] } | null;
  delivered: number;
  scrapped: number;
  takt: number | null;
  units: Unit[];
  /**
   * Of a group of people, what each of them does, and of equipment what each piece does and where its unit is; the state
   * is empty for whom nothing is said yet.
   */
  people: { state: string; since: number; station: number; task: number }[];
  /** The task for which a station needs people, there or not, as the recording counts them; 0 for none. */
  wants: number;
}
interface Unit {
  arrived: number;
  from: number | null;
  material: number;
  variant: number;
  orders: number[];
  cycle: { started: number; work: number | null } | null;
}
/** What holds at a moment, put together from all moments up to it. */
interface Now extends Pick<Moment, 'time' | 'times' | 'done'> {
  components: Component[];
}
interface Counts {
  events: number;
  moments: number;
  /** Pairs of instants too near each other for a moment between them. */
  skipped: number;
  /** Seconds, of the last event and of the end of the run. */
  last: number;
  end: number;
  stopped: string;
}

/** The events of each model that are compared without `--whole`. */
const EVENTS = 20_000;
/** How far a time in seconds may be off: the page counts in floating-point numbers. */
const NEAR = 2e-6;
/** Ends of visits so near the start of the tracks are left out: the tracks may begin in the middle of an instant. */
const EDGE = 2e-5;
/** How far a sum of many times may be off. */
const NEAR_SUM = 1e-5;

const near = (a: number, b: number, by = NEAR): boolean => Math.abs(a - b) <= by;
const same = (a: readonly unknown[], b: readonly unknown[]): boolean =>
  a.length === b.length && a.every((value, i) => value === b[i]);

type Say = (what: string, page: unknown, engine: unknown) => void;
type Tell = (where: string, time: number, what: string, page: unknown, engine: unknown) => void;
/** When visits ended, by the component and how, and when units passed, by the path; in the order of time. */
type Ends = Map<string, number[]>;
/** The name of a path here; the page has its own. */
const path = (from: number, to: number): string => `${String(from)}>${String(to)}`;

function compareState(
  tracks: Tracks,
  track: ComponentTrack,
  engine: Component,
  movesOn: boolean,
  stops: Part['stops'],
  times: Map<string, number>,
  time: number,
  say: Say,
): void {
  const states = track.station ?? track.line ?? track.calendar;
  if (engine.state === null || states === null) {
    if (engine.state !== states) say('has a state', states !== null, engine.state !== null);
    return;
  }
  const i = stateIndex(states, time);
  // The page has a name of its own for a blocked station of a Line with a takt, and for no other.
  const held = states.state[i] === 'held';
  const says = engine.state.name === 'blocked' && movesOn;
  if (held !== says) say('held', states.state[i], says);
  const name = held ? 'blocked' : states.state[i];
  if (name !== engine.state.name) say('state', name, engine.state.name);
  if (!near(states.since[i]!, engine.state.since)) say('state since', states.since[i], engine.state.since);
  if (states.working[i] !== engine.state.working) say('work goes on', states.working[i], engine.state.working);
  // While it waits for people, the page's `stop` is the task that they are to do.
  if (name === 'unattended' && numberOf(states.stop[i]!) !== engine.wants)
    say('waits for', numberOf(states.stop[i]!), engine.wants);
  const stop = stops[states.stop[i]!]?.stop ?? null;
  if (stop !== engine.state.stop) say('stop', stop, engine.state.stop);
  if (track.station === null) return;
  const shares: Record<string, number> = sharesSoFar(tracks, track, time);
  for (const [state, spent] of times) {
    const page = (shares[state]! + (state === 'blocked' ? shares['held']! : 0)) * time;
    if (!near(page, spent, NEAR_SUM)) say(`time ${state}`, page, spent);
  }
}

/** The number of a task in the recording. */
function numberOf(task: number): number {
  for (let number = 0; ; number++) if (taskOf(number) === task) return number;
}

/** What each person of a group or each piece of equipment does, where and since when, and how they all spent their time. */
function comparePeople(
  tracks: Tracks,
  { crew, gear }: ComponentTrack,
  engine: Component,
  times: Map<string, number>,
  time: number,
  say: Say,
): void {
  const all = crew?.people ?? gear?.pieces ?? [];
  if (all.length !== engine.people.length) say('has people', all.length, engine.people.length);
  if (all.length === 0) return;
  const pieces = gear === null ? [] : piecesAt(gear, time);
  const where = whereAre(tracks, new Set(pieces.flatMap(({ unit }) => (unit < 0 ? [] : [unit]))), time);
  const page =
    crew !== null
      ? peopleAt(crew, time)
      : pieces.map(({ state, unit, since }) => ({ state, since, station: where.get(unit) ?? -1, task: -1 }));
  const says = engine.people.filter(({ state }) => state !== '');
  if (page.length !== says.length) {
    say('people', page.length, says.length);
    return;
  }
  page.forEach(({ state, since, station, task }, i) => {
    const person = says[i]!;
    if (state !== person.state) say('person', state, person.state);
    if (!near(since, person.since)) say('person since', since, person.since);
    if (station !== person.station) say('person at', station, person.station);
    if (numberOf(task) !== person.task) say('person does', numberOf(task), person.task);
  });
  const shares: Readonly<Record<string, number>> =
    crew !== null ? peopleSoFar(tracks, crew, time) : gear !== null ? piecesSoFar(tracks, gear, time) : {};
  for (const [state, spent] of times) {
    const sum = shares[state]! * time * all.length;
    if (!near(sum, spent, NEAR_SUM)) say(`people's time ${state}`, sum, spent);
  }
}

/** `done` gives how much of each cycle under way is done, one after the other. */
function compareUnits(
  tracks: Tracks,
  track: ComponentTrack,
  engine: Component,
  isSource: boolean,
  done: () => number,
  time: number,
  say: Say,
): void {
  const inside: number[] = [];
  eachInside(track, time, (visit) => inside.push(visit));
  const worked = engine.units.map(({ cycle }) => (cycle === null ? 0 : done()));
  if (inside.length !== engine.units.length) {
    say('units', inside.length, engine.units.length);
    return;
  }
  const { cycles, visits } = track;
  const open = new Map<number, number>();
  // No cycle here is older than the visit of its unit.
  const oldest = Math.min(...inside.map((visit) => visits.arrived[visit]!));
  for (let i = lastAt(cycles.start, time); i >= 0 && cycles.start[i]! >= oldest; i--)
    if (cycles.end[i]! > time) open.set(cycles.unit[i]!, i);
  inside.forEach((visit, i) => {
    const unit = visits.unit[visit]!;
    const { arrived, from, material, variant, orders, cycle } = engine.units[i]!;
    if (!near(visits.arrived[visit]!, arrived)) say('unit arrived', visits.arrived[visit], arrived);
    if (visits.from[visit] !== (from ?? -1)) say('unit from', visits.from[visit], from);
    // A unit that its Source still holds gets its material and variant with its first move, and the page has them before.
    if (!(isSource && material === 0) && tracks.units.material[unit] !== material)
      say('material', tracks.units.material[unit], material);
    if (!(isSource && variant === 0) && tracks.units.variant[unit] !== variant)
      say('variant', tracks.units.variant[unit], variant);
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
    const share = cycle.work > 0 ? worked[i]! / cycle.work : 1;
    if (!near(progress, share)) say('cycle done', progress, share);
  });
}

/** What the header says: the names of the states of each component, and the stations of Lines with a takt. */
interface Stated {
  states: string[][];
  movesOn: ReadonlySet<string>;
}

/** Everything the page reads of each component at a moment, and how the visits that are over ended. */
function compareAll(
  recording: BlockRecording,
  { states, movesOn }: Stated,
  now: Now,
  ends: Ends | null,
  tell: Tell,
): void {
  const { time } = now;
  const tracks = recording.at(time);
  if (tracks === null) throw new Error(`the page has nothing at ${String(time)} s`);
  let cycle = 0;
  let state = 0;
  const done = (): number => now.done[cycle++]!;
  now.components.forEach((engine, i) => {
    const track = tracks.components[i]!;
    const { id, type, stops } = recording.model.parts[i]!;
    const say: Say = (what, page, says) => {
      tell(id, time, what, page, says);
    };
    const times = new Map(states[i]!.map((name) => [name, now.times[state++]!]));
    compareState(tracks, track, engine, movesOn.has(id), stops, times, time, say);
    comparePeople(tracks, track, engine, times, time, say);
    compareUnits(tracks, track, engine, type === 'Source', done, time, say);
    compareCounts(track, type === 'Sink', engine, time, say);
  });
  if (cycle !== now.done.length || state !== now.times.length) throw new Error('a moment has numbers left over');
  if (ends !== null)
    compareEnds(tracks, recording.model.flows, ends, time, (where, ...rest) => {
      tell(where, time, ...rest);
    });
}

function compareCounts(track: ComponentTrack, isSink: boolean, engine: Component, time: number, say: Say): void {
  // What other components handed on is compared with the visits that ended (`compareEnds`).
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

/** Every visit that ended since the tracks began, and every unit that passed along a path. */
function compareEnds(
  tracks: Tracks,
  flows: readonly Flow[],
  engine: Ends,
  time: number,
  say: (where: string, ...rest: Parameters<Say>) => void,
) {
  const after = tracks.from === 0 ? -1 : tracks.from + EDGE;
  const page: Ends = new Map();
  for (const { from, to } of flows) {
    const times = tracks.passes.get(pathKey(from, to));
    if (times !== undefined)
      page.set(
        path(from, to),
        times.filter((t) => t > after && t <= time),
      );
  }
  // Each path has its own key, and the page tells of none that the model does not have.
  if (tracks.passes.size !== page.size) say('the model', 'paths', tracks.passes.size, page.size);
  tracks.components.forEach(({ visits }, i) => {
    for (const end of ENDS) page.set(`${String(i)} ${end}`, []);
    visits.end.forEach((end, visit) => {
      const left = visits.left[visit]!;
      if (end !== null && left > after && left <= time) page.get(`${String(i)} ${end}`)!.push(left);
    });
  });
  // A path that the page does not know has no units there.
  for (const where of engine.keys()) if (!page.has(where)) page.set(where, []);
  for (const [where, times] of page) {
    times.sort((a, b) => a - b);
    const says = (engine.get(where) ?? []).filter((t) => t > after);
    const wrong = times.findIndex((t, i) => says[i] === undefined || !near(t, says[i]));
    if (times.length !== says.length) say(where, 'units gone', times.length, says.length);
    else if (wrong >= 0) say(where, 'unit gone', times[wrong], says[wrong]);
  }
}
const ENDS = ['moved', 'delivered', 'scrapped', 'consumed'];

/** The frames of the program, each with its kind, as they come. */
async function* readFrames(from: Readable): AsyncGenerator<{ kind: number; body: Buffer }> {
  let rest: Buffer = Buffer.alloc(0);
  for await (const chunk of from as AsyncIterable<Buffer>) {
    rest = rest.length === 0 ? chunk : Buffer.concat([rest, chunk]);
    let at = 0;
    while (rest.length - at >= 4 && rest.length - at - 4 >= rest.readUInt32LE(at)) {
      const end = at + 4 + rest.readUInt32LE(at);
      yield { kind: rest[at + 4]!, body: rest.subarray(at + 5, end) };
      at = end;
    }
    rest = rest.subarray(at);
  }
  if (rest.length > 0) throw new Error('the last frame is cut off');
}
const HEADER = 0;
const BLOCK = 1;
const MOMENT = 2;

/** Compares the moments of one run with the recording, both as they come. */
class Comparison {
  readonly #stated: Stated;
  readonly #header: Header;
  /** The page that plays from the start. */
  readonly #played: BlockRecording;
  /**
   * One that has read nothing before it jumps. A jump begins with the block that a glide before the moment may need, so
   * a new one is made whenever that is another block: each moment is read from the block a jump to it reads from.
   */
  #jumped: BlockRecording;
  #jumpedFrom = -1;
  jumps = 0;
  readonly #blocks: Uint8Array[] = [];
  readonly #starts: number[] = [];
  /** Moments whose block has not come yet. */
  #waiting: Buffer[] = [];
  readonly #components: Component[] = [];
  readonly #ends: Ends = new Map();
  compared = 0;
  /** The last moment compared. */
  last = 0;
  differences = 0;
  readonly found = new Map<string, { count: number; example: string }>();

  constructor(header: Header) {
    this.#header = header;
    const lines = (header.doc.components ?? []).flatMap((part) =>
      part.type === 'Line' && part.takt !== undefined ? [part] : [],
    );
    this.#stated = { states: header.states, movesOn: new Set(lines.flatMap((line) => [...line.stations])) };
    this.#played = new BlockRecording(header);
    this.#jumped = new BlockRecording(header);
  }

  hold(moment: Buffer): void {
    this.#waiting.push(Buffer.from(moment));
  }

  /** One more block, and with it all moments up to its end. */
  add(block: Uint8Array): void {
    this.#played.add(block);
    this.#blocks.push(block);
    this.#starts.push(peek(block).start);
    // The next moment is a jump into this block.
    this.#jumpedFrom = -1;
    const read = (text: Buffer | undefined): Moment | null =>
      text === undefined ? null : (JSON.parse(text.toString('utf8')) as Moment);
    let next = read(this.#waiting[0]);
    let nth = 0;
    while (next !== null && next.time <= this.#played.end) {
      const moment = next;
      next = read(this.#waiting[++nth]);
      this.#compare(moment, next === null || next.time > this.#played.end);
    }
    this.#waiting = this.#waiting.slice(nth);
  }

  #jump(time: number): void {
    const from = Math.max(0, lastAt(this.#starts, time - LOOK_BACK));
    if (from === this.#jumpedFrom) return;
    this.#jumpedFrom = from;
    this.jumps++;
    this.#jumped = new BlockRecording(this.#header);
    for (const block of this.#blocks) this.#jumped.add(block);
  }

  #compare({ time, put, times, done, gone }: Moment, isLast: boolean): void {
    for (const [index, component] of put) this.#components[index] = component;
    for (const [from, at, how, to] of gone)
      for (const key of [`${String(from)} ${how}`, ...(to < 0 ? [] : [path(from, to)])]) {
        const known = this.#ends.get(key);
        if (known === undefined) this.#ends.set(key, [at]);
        else known.push(at);
      }
    this.#jump(time);
    this.last = time;
    const now: Now = { time, components: this.#components, times, done };
    const pages = { played: this.#played, jumped: this.#jumped };
    for (const [how, recording] of Object.entries(pages))
      compareAll(recording, this.#stated, now, isLast ? this.#ends : null, (where, when, what, page, engine) => {
        this.differences++;
        const key = `${how}: ${what}`;
        const says = `${where} at ${String(when)} s: page ${JSON.stringify(page)}, engine ${JSON.stringify(engine)}`;
        const known = this.found.get(key) ?? { count: 0, example: says };
        this.found.set(key, { ...known, count: known.count + 1 });
      });
    this.compared++;
    if (!isLast) return;
    // The page drops what is long past, and so does this.
    const from = Math.min(this.#played.at(time)!.from, this.#jumped.at(time)!.from);
    for (const [key, all] of this.#ends)
      this.#ends.set(
        key,
        all.filter((time) => time >= from),
      );
  }

  get left(): number {
    return this.#waiting.length;
  }
}

/** Compares one model and says what differs; returns how many readings do. */
async function compareModel(program: string, model: string, whole: boolean): Promise<number> {
  const name = basename(model, '.yaml');
  const began = performance.now();
  const child = spawn(program, whole ? [model] : [model, String(EVENTS)], { stdio: ['ignore', 'pipe', 'inherit'] });
  const closed = once(child, 'close');
  let comparison: Comparison | null = null;
  let counts: Counts | null = null;
  for await (const { kind, body } of readFrames(child.stdout)) {
    if (kind === HEADER) comparison = new Comparison(JSON.parse(body.toString('utf8')) as Header);
    else if (kind === BLOCK) comparison!.add(new Uint8Array(body));
    else if (kind === MOMENT) comparison!.hold(body);
    else counts = JSON.parse(body.toString('utf8')) as Counts;
  }
  const [code] = (await closed) as [number | null];
  if (code !== 0 || comparison === null || counts === null) throw new Error(`${name}: the program failed`);
  const { compared, differences, found, jumps, last, left } = comparison;
  if (compared === 0 || compared !== counts.moments || left > 0)
    throw new Error(`${name}: ${String(compared)} of ${String(counts.moments)} moments were compared`);
  if (whole && counts.stopped === 'event_limit') throw new Error(`${name}: the run stopped before its end`);
  if (counts.end - counts.last > EDGE && last <= counts.last)
    throw new Error(`${name}: the time after the last event was not compared`);
  const seconds = Math.round((performance.now() - began) / 1000);
  console.log(
    `${name}: ${String(counts.events)} events to ${String(counts.end)} s (${counts.stopped}), ${String(compared)} moments ` +
      `played and after ${String(jumps)} jumps, ${String(counts.skipped)} too near, ${String(differences)} differences, ${String(seconds)} s`,
  );
  for (const [key, { count, example }] of found) console.log(`  ${key}, ${String(count)} times, first ${example}`);
  return differences;
}

const root = fileURLToPath(new URL('../../', import.meta.url));
const all = readdirSync(join(root, 'benchmarks/models'))
  .filter((file) => file.endsWith('.yaml'))
  .map((file) => join(root, 'benchmarks/models', file));
// A Line that changes over as one, which no reference model has, and the line of the reality check.
all.push(join(root, 'benchmarks/try-it/joint-changeover/line.yaml'));
all.push(join(root, 'benchmarks/reality-check/heavy_clay.yaml'));
// The day and a bit with people and the one with equipment fit into the first blocks, and a jump reads it from the start. Three days do not: what
// each person and each piece did before the first block that is read then comes from the recording's sums. They always run to their end.
const folder = mkdtempSync(join(tmpdir(), 'taktsim-compare-'));
process.on('exit', () => {
  rmSync(folder, { recursive: true, force: true });
});
const long = ['shared_people', 'shared_equipment'].map((name) => {
  const threeDays = readFileSync(join(root, `benchmarks/models/${name}.yaml`), 'utf8')
    .replace(/horizon: \w+/, 'horizon: 72h')
    .replaceAll(/days: \[[^\]]*\]/g, 'days: [mon, tue, wed]');
  if (!threeDays.includes('horizon: 72h') || !threeDays.includes('days: [mon, tue, wed]'))
    throw new Error(`${name}.yaml is written in another way: its run of three days needs other replacements`);
  const model = join(folder, `${name.replace('shared_', '')}_three_days.yaml`);
  writeFileSync(model, threeDays);
  return model;
});
all.push(...long);

const given = process.argv.slice(2);
const whole = given.includes('--whole');
const names = given.filter((word) => word !== '--whole');
const unknown = names.filter((name) => !all.some((model) => basename(model, '.yaml') === name));
if (unknown.length > 0) throw new Error(`no such model: ${unknown.join(', ')}`);
const models = names.length === 0 ? all : all.filter((model) => names.includes(basename(model, '.yaml')));

const cargo = ['build', '--release', '--locked', '-p', 'taktsim-run', '--example', 'moments'];
const built = execFileSync('cargo', [...cargo, '--message-format', 'json-render-diagnostics'], {
  cwd: root,
  encoding: 'utf8',
  maxBuffer: 1 << 28,
  stdio: ['ignore', 'pipe', 'inherit'],
});
// Cargo says where it put the program, which is its own choice and that of its settings.
const program = built
  .split('\n')
  .filter((line) => line.startsWith('{'))
  .map((line) => JSON.parse(line) as { target?: { name: string }; executable?: string | null })
  .find(({ target, executable }) => target?.name === 'moments' && typeof executable === 'string')?.executable;
if (typeof program !== 'string') throw new Error('cargo did not build the program');
let differences = 0;
for (const model of models) differences += await compareModel(program, model, whole || long.includes(model));
if (differences > 0) {
  console.error('the page does not read what the engine says');
  process.exitCode = 1;
}
