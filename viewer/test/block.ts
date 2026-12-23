// Writes blocks for the tests, byte for byte as the recorder in Rust does.

export interface Unit {
  id: number;
  arrived: number;
  from: number;
  variant?: number;
  material?: number;
  order?: number;
  cycle?: [start: number, work: number, done: number];
}

export interface Component {
  state?: number;
  since?: number;
  working?: boolean;
  delivered?: number;
  scrapped?: number;
  /** Seconds in each state so far, one for each state it can have. */
  times?: number[];
  units?: Unit[];
}

/** A change: the time, the table, and the columns after the event, with units not yet as differences. */
export type Change = [time: number, table: number, ...columns: number[]];

const NANO = 1e9;
const COLUMNS = [5, 3, 5, 3, 2, 3, 2];
const zigzag = (v: number): number => (v < 0 ? -v * 2 - 1 : v * 2);

class Bytes {
  readonly bytes: number[] = [];
  varint(value: number): void {
    let v = Math.round(value);
    while (v >= 128) {
      this.bytes.push((v % 128) + 128);
      v = Math.floor(v / 128);
    }
    this.bytes.push(v);
  }
  u32(value: number): void {
    this.bytes.push(value & 255, (value >> 8) & 255, (value >> 16) & 255, (value >> 24) & 255);
  }
  f64(value: number): void {
    this.bytes.push(...new Uint8Array(new Float64Array([value]).buffer));
  }
  columns(columns: Bytes[]): void {
    for (const column of columns) this.u32(column.bytes.length);
    for (const column of columns) this.bytes.push(...column.bytes);
  }
}
const make = (count: number): Bytes[] => Array.from({ length: count }, () => new Bytes());

export function block(
  index: number,
  start: number,
  end: number,
  components: Component[],
  changes: Change[],
): Uint8Array {
  const back = (time: number): number => (start - time) * NANO;
  const full = make(17);
  let last = 0;
  let units = 0;
  for (const c of components) {
    const row = [c.state ?? 0, back(c.since ?? 0), c.working === true ? 1 : 0, 0, c.delivered ?? 0, c.scrapped ?? 0, 0];
    row.forEach((value, i) => {
      full[i]!.varint(value);
    });
    for (const time of c.times ?? []) full[7]!.varint(time * NANO);
    full[8]!.varint(c.units?.length ?? 0);
    for (const u of c.units ?? []) {
      units++;
      full[9]!.varint(zigzag(u.id - last));
      last = u.id;
      const fields = [
        back(u.arrived),
        u.from + 1,
        u.variant ?? 0,
        u.material ?? 0,
        u.order ?? 0,
        u.cycle === undefined ? 0 : 1,
      ];
      fields.forEach((value, i) => {
        full[10 + i]!.varint(value);
      });
      if (u.cycle !== undefined)
        for (const v of [back(u.cycle[0]), u.cycle[1] * NANO, u.cycle[2] * NANO]) full[16]!.varint(v);
    }
  }
  const state = new Bytes();
  state.columns(full);

  const times = new Bytes();
  const numbers = new Bytes();
  const tables = COLUMNS.map((count) => ({ rows: 0, event: 0, unit: 0, columns: make(count) }));
  let event = -1;
  let before = start;
  for (const [time, table, ...values] of changes) {
    if (event < 0 || time !== before) {
      times.varint((time - before) * NANO);
      numbers.varint(1);
      before = time;
      event++;
    }
    const to = tables[table]!;
    to.columns[0]!.varint(event - to.event);
    to.event = event;
    to.rows++;
    values.forEach((value, i) => {
      const unit = i === 0 && table !== 0 && table !== 6;
      to.columns[i + 1]!.varint(unit ? zigzag(value - to.unit) : value);
      if (unit) to.unit = value;
    });
  }

  const out = new Bytes();
  out.u32(index);
  out.f64(start * NANO);
  out.bytes.push(...new Uint8Array(new BigUint64Array([BigInt(start * NANO), 0n]).buffer));
  out.u32(units);
  out.u32(state.bytes.length);
  out.bytes.push(...state.bytes);
  out.f64(end * NANO);
  out.u32(event + 1);
  out.u32(times.bytes.length);
  out.u32(numbers.bytes.length);
  out.bytes.push(...times.bytes, ...numbers.bytes);
  for (const table of tables) {
    out.u32(table.rows);
    out.columns(table.columns);
  }
  return new Uint8Array(out.bytes);
}
