// Reads the bytes of one block: the full state at its first moment, then the changes (ADR-0061 §3).
// Whole nanoseconds, counted from the start of the block, in variable-length integers.

/** The tables of changes, in the order of the bytes. */
export const STATE = 0;
export const MOVE = 1;
export const ATTRIBUTES = 2;
export const CYCLE_START = 3;
export const CYCLE_END = 4;
export const UNIT_END = 5;
export const ADVANCE = 6;

/** Within one event the changes apply in this order. */
const ORDER = [MOVE, ATTRIBUTES, CYCLE_END, CYCLE_START, STATE, ADVANCE, UNIT_END] as const;
const COLUMNS = [5, 3, 5, 3, 2, 3, 2] as const;
const STATE_COLUMNS = 17;

type Column = Float64Array;

export interface Block {
  readonly index: number;
  /** Seconds from the start of the run. */
  readonly start: number;
  readonly end: number;
  /** The full state, one column per field; `FullState` names them. */
  readonly full: readonly Column[];
  readonly eventTimes: Column;
  readonly tables: readonly (readonly Column[])[];
}

/** The columns of the full state. */
export const FULL = {
  state: 0,
  since: 1,
  working: 2,
  changingTo: 3,
  delivered: 4,
  scrapped: 5,
  advance: 6,
  times: 7,
  units: 8,
  unit: 9,
  arrived: 10,
  from: 11,
  variant: 12,
  material: 13,
  order: 14,
  hasCycle: 15,
  cycle: 16,
} as const;

const PLACES: readonly number[] = [FULL.state, FULL.units, FULL.unit];
const NANO = 1e-9;
const NONE = new Float64Array(0);

/** Index, start and end of a block, without unpacking it. */
export function peek(bytes: Uint8Array): { index: number; start: number; end: number } {
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  return {
    index: view.getUint32(0, true),
    start: view.getFloat64(4, true) * NANO,
    end: view.getFloat64(36 + view.getUint32(32, true), true) * NANO,
  };
}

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
  const start = f64();
  at += 16; // the same start as a whole number, and the number of the first event
  u32(); // units
  u32(); // bytes of the full state
  const full = lengths(STATE_COLUMNS).map((length, i) => column(length, only === undefined || PLACES.includes(i)));
  addUp(unzigzag(full[FULL.unit]!));
  const end = f64();
  u32(); // events
  const timeBytes = u32();
  const numberBytes = u32();
  const eventTimes = addUp(column(timeBytes));
  column(numberBytes, false);
  const tables = COLUMNS.map((columns, table) => {
    u32(); // rows
    const wanted = only === undefined || only.includes(table);
    const read = lengths(columns).map((length) => column(length, wanted));
    addUp(read[0]!);
    // The unit, as a difference; states and advances name a component there.
    if (table !== STATE && table !== ADVANCE) addUp(unzigzag(read[1]!));
    return read;
  });
  return { index, start: start * NANO, end: end * NANO, full, eventTimes, tables };
}

/** Calls `change` for every change in the order it happened; `time` is in seconds from the start of the run. */
export function eachChange(
  block: Block,
  change: (table: number, columns: readonly Column[], row: number, time: number) => void,
): void {
  const next = COLUMNS.map(() => 0);
  for (let event = 0; event < block.eventTimes.length; event++) {
    const time = block.start + block.eventTimes[event]! * NANO;
    for (const table of ORDER) {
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
