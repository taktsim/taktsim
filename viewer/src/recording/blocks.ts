// Reads the bytes of one block: the full state at its first moment, then the changes (ADR-0061 §3).
// Whole nanoseconds, counted from the start of the block, in variable-length integers.
import { CHANGEOVER, CYCLE, LOAD, REPAIR, UNLOAD } from '../run.ts';

/** The tables of changes, in the order of the bytes. */
export const STATE = 0;
export const MOVE = 1;
export const ATTRIBUTES = 2;
export const CYCLE_START = 3;
export const CYCLE_END = 4;
export const UNIT_END = 5;
export const ADVANCE = 6;
/** The shift of a calendar, which the page does not draw. */
const SHIFT = 7;
/** One more order of a unit made of parts of several. */
export const FURTHER_ORDER = 8;
/** Why a component waits. Its last column holds the lists of all rows; the one before says where each ends. */
export const WAIT = 9;
/** What a person of a group does, and where; or a piece of equipment, and which unit has it. */
export const PERSON = 10;

/** Within one event the changes apply in this order. */
const ORDER = [
  MOVE,
  ATTRIBUTES,
  FURTHER_ORDER,
  CYCLE_END,
  CYCLE_START,
  STATE,
  ADVANCE,
  PERSON,
  UNIT_END,
  WAIT,
] as const;
/** The columns of each table, the first of which is the event. Before the last four stands what holds at the start. */
const COLUMNS = [5, 3, 5, 3, 2, 3, 2, 3, 3, 5, 6] as const;
/** The tables whose second column is a unit, as a difference; the others name a component there. */
const OF_UNITS: readonly number[] = [MOVE, ATTRIBUTES, CYCLE_START, CYCLE_END, UNIT_END, FURTHER_ORDER];
const STATE_COLUMNS = 19;

type Column = Float64Array;

export interface Block {
  readonly index: number;
  /** The start in whole nanoseconds: `moment` adds to it. */
  readonly origin: bigint;
  /** Seconds from the start of the run. */
  readonly start: number;
  readonly end: number;
  /** The full state, one column per field; `FullState` names them. */
  readonly full: readonly Column[];
  /** Each further order of a unit at the start: the unit's number and the order, in turn. */
  readonly orders: Column;
  /** Per component why it waits at the start: the reason, how many others it waits on, and those. */
  readonly waits: Column;
  /** Per person of each group at the start: what they do, for how long, the station, and what they do there. */
  /** Of a piece of equipment the unit in place of the station. */
  readonly people: Column;
  readonly eventTimes: Column;
  readonly tables: readonly (readonly Column[])[];
}

/** The columns of the full state. */
export const FULL = {
  state: 0,
  since: 1,
  working: 2,
  /** What the state is about, from 1 (`ownStop`). */
  about: 3,
  delivered: 4,
  scrapped: 5,
  advance: 6,
  times: 7,
  units: 8,
  far: 9,
  lasts: 10,
  unit: 11,
  arrived: 12,
  from: 13,
  variant: 14,
  material: 15,
  order: 16,
  hasCycle: 17,
  cycle: 18,
} as const;

const PLACES: readonly number[] = [FULL.state, FULL.about, FULL.units, FULL.unit];
const SECOND = 1e9;
const NONE = new Float64Array(0);

/**
 * Reads times as seconds from the start of the run, given as whole nanoseconds after `origin`. A moment always comes out
 * as the same number, whichever block it is counted from and in whichever direction: a jump to it lands on it.
 */
export function moments(origin: bigint): (nanoseconds: number) => number {
  const seconds = Number(origin / 1_000_000_000n);
  const rest = Number(origin % 1_000_000_000n);
  return (nanoseconds) => {
    const all = rest + nanoseconds;
    const whole = Math.floor(all / SECOND);
    return seconds + whole + (all - whole * SECOND) / SECOND;
  };
}

/** Index, start and end of a block, without unpacking it. */
export function peek(bytes: Uint8Array): { index: number; start: number; end: number } {
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  return {
    index: view.getUint32(0, true),
    start: moments(view.getBigUint64(12, true))(0),
    end: moments(BigInt(view.getFloat64(36 + view.getUint32(32, true), true)))(0),
  };
}

/** What people do at a station, from its number in a block: the place in the model of the stop they clear, or what else. */
export const taskOf = (number: number): number => TASKS[number] ?? number - TASKS.length;

/** The tasks before those of the kinds of stop, by their number. */
const TASKS: readonly number[] = [-1, REPAIR, CHANGEOVER, LOAD, CYCLE, UNLOAD];

/**
 * The place in the model of the station's own stop that a state is about, or -1; for one that waits for people what they
 * are to do. Of other states the same number says which variant the station changes over to.
 */
export const ownStop = (state: string | undefined, about: number): number =>
  state === 'down' || state === 'stopped' ? about - 1 : state === 'unattended' ? taskOf(about) : -1;

/** Unpacks a block; with `only`, just these tables and, of the full state, what says where things are and in which state. */
export function decode(bytes: Uint8Array, only?: readonly number[]): Block {
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  let at = 0;
  const u32 = (): number => {
    at += 4;
    return view.getUint32(at - 4, true);
  };
  const f64 = (): number => {
    at += 8;
    return view.getFloat64(at - 8, true);
  };
  const lengths = (count: number): number[] => Array.from({ length: count }, u32);
  const column = (length: number, wanted = true): Column => {
    const values = wanted ? varints(bytes, at, at + length) : NONE;
    at += length;
    return values;
  };

  const index = u32();
  at += 8; // the start as a floating-point number
  const origin = view.getBigUint64(at, true);
  at += 16; // the start, and the number of the first event
  u32(); // units
  u32(); // bytes of the full state
  const full = lengths(STATE_COLUMNS).map((length, i) => column(length, only === undefined || PLACES.includes(i)));
  addUp(unzigzag(full[FULL.unit]!));
  const end = moments(BigInt(f64()))(0);
  u32(); // events
  const timeBytes = u32();
  const numberBytes = u32();
  const eventTimes = addUp(column(timeBytes));
  column(numberBytes, false);
  const atStart: [shifts: Column, orders: Column, waits: Column, people: Column] = [NONE, NONE, NONE, NONE];
  const tables = COLUMNS.map((columns, table) => {
    if (table >= SHIFT) atStart[table - SHIFT] = column(u32(), only === undefined && table !== SHIFT);
    u32(); // rows
    const wanted = only === undefined ? table !== SHIFT : only.includes(table);
    const read = lengths(columns).map((length) => column(length, wanted));
    addUp(read[0]!);
    if (OF_UNITS.includes(table)) addUp(unzigzag(read[1]!));
    if (table === WAIT) addUp(read[3]!);
    return read;
  });
  const [, orders, waits, people] = atStart;
  return { index, origin, start: moments(origin)(0), end, full, orders, waits, people, eventTimes, tables };
}

type Change = (table: number, columns: readonly Column[], row: number, time: number) => void;

/** Calls `change` for every change in the order it happened; `time` is in seconds from the start of the run. */
export function eachChange(block: Block, change: Change): void {
  for (const steps = inPieces(block, change); steps.next().done !== true;);
}

/** So many events are one piece of work, well below a millisecond. */
const PIECE = 64;

/** The same, with a pause after each piece. */
export function* inPieces(block: Block, change: Change): Generator<undefined, void> {
  const next = COLUMNS.map(() => 0);
  const used = ORDER.filter((table) => block.tables[table]![0]!.length > 0);
  const moment = moments(block.origin);
  for (let event = 0; event < block.eventTimes.length; event++) {
    if (event % PIECE === PIECE - 1) yield;
    const time = moment(block.eventTimes[event]!);
    for (const table of used) {
      const columns = block.tables[table]!;
      const events = columns[0]!;
      while (next[table]! < events.length && events[next[table]!] === event)
        change(table, columns, next[table]!++, time);
    }
  }
}

function varints(bytes: Uint8Array, from: number, to: number): Column {
  let count = 0;
  for (let i = from; i < to; i++) if (bytes[i]! < 128) count++;
  const values = new Float64Array(count);
  let n = 0;
  let value = 0;
  let scale = 1;
  for (let i = from; i < to; i++) {
    const byte = bytes[i]!;
    if (byte < 128) {
      values[n++] = value + byte * scale;
      value = 0;
      scale = 1;
    } else {
      value += (byte & 127) * scale;
      scale *= 128;
    }
  }
  return values;
}

function unzigzag(values: Column): Column {
  for (let i = 0; i < values.length; i++) {
    const v = values[i]!;
    values[i] = v % 2 === 1 ? -(v + 1) / 2 : v / 2;
  }
  return values;
}

function addUp(values: Column): Column {
  for (let i = 1; i < values.length; i++) values[i]! += values[i - 1]!;
  return values;
}
