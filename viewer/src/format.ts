// Numbers and times as people read them, the same in every language of the page.
import type { By } from './generated/model.ts';
import { localAt } from './model.ts';
import type { Offset } from './model.ts';
import type { CalendarDate, Words } from './words.ts';

const two = (x: number): string => String(x).padStart(2, '0');

/** A time since the start of the run, such as `07:30:05`, from the second day on `2d 07:30:05`. */
export function clock(seconds: number): string {
  const s = Math.max(0, Math.floor(seconds));
  const days = Math.floor(s / 86400);
  const text = `${two(Math.floor(s / 3600) % 24)}:${two(Math.floor(s / 60) % 60)}:${two(s % 60)}`;
  return days > 0 ? `${String(days)}d ${text}` : text;
}

/** The date of a local time. It asks for no time zone: the browser's is not the model's. */
export function calendarDate(local: number): CalendarDate {
  const date = new Date(Math.floor(local) * 1000);
  return { weekday: date.getUTCDay(), day: date.getUTCDate(), month: date.getUTCMonth(), year: date.getUTCFullYear() };
}

/** The day of a local time, such as `Mon 30 Mar 2026`. */
export function day(local: number, words: Words, year = false): string {
  const date = calendarDate(local);
  return words.date(date.weekday, date.day, date.month, year ? date.year : null);
}

export const timeOfDay = (local: number): string => clock(((local % 86400) + 86400) % 86400);

/** A moment of the run: its local date and time, or in a model without a start the time since the start. */
export function moment(time: number, offsets: readonly Offset[], words: Words, year = true): string {
  const local = localAt(offsets, time);
  return local === null ? clock(time) : `${day(local, words, year)}, ${timeOfDay(local)}`;
}

/** A moment as `--at` takes it. It is not before the moment, so that what begins there has begun. */
export const asArgument = (time: number): string => `${String(Math.ceil(time * 1000 - 0.001) / 1000)}s`;

/** A length of time, such as `45 s`, `3 min 20 s` or `2 h 5 min`. */
export function duration(seconds: number): string {
  const s = Math.max(0, Math.round(seconds));
  if (s < 60) return `${String(s)}\u00a0s`;
  const minutes = Math.floor(s / 60);
  if (minutes < 10) return `${String(minutes)}\u00a0min ${String(s % 60)}\u00a0s`;
  if (minutes < 60) return `${String(minutes)}\u00a0min`;
  const hours = Math.floor(minutes / 60);
  const and = (rest: number, unit: string): string => (rest === 0 ? '' : ` ${String(rest)}\u00a0${unit}`);
  if (hours < 48) return `${String(hours)}\u00a0h${and(minutes % 60, 'min')}`;
  return `${String(Math.floor(hours / 24))}\u00a0d${and(hours % 24, 'h')}`;
}

const TICKS = [1, 5, 10, 30, 60, 300, 600, 900, 1800, 3600, 7200, 14400, 21600, 43200, 86400, 172800, 604800];

/** The least round length of time, in seconds, that is at least this long: the distance of two marks on a clock. */
export const tick = (least: number): number =>
  TICKS.find((step) => step >= least) ?? Math.ceil(least / 604800) * 604800;

export interface Mark {
  /** Seconds since the start of the run. */
  readonly time: number;
  readonly text: string;
}

/** The end of a run has its mark, whatever a sum of fractions leaves. */
const SLACK = 1 + 1e-9;
const short = (text: string): string => text.replace(/:\d\d$/, '');

/**
 * The marks below the strip of a run, at least so many seconds apart: round times since its start, or round local times
 * with the date at midnight, weeks from Monday on. Of a run of days at least two dates have room.
 */
export function marks(horizon: number, least: number, offsets: readonly Offset[], words: Words): Mark[] {
  const step = tick(least);
  if (offsets.length === 0) {
    const found: Mark[] = [];
    for (let time = 0; time <= horizon * SLACK; time += step)
      found.push({ time, text: step >= 86400 ? `${String(Math.round(time / 86400))}d` : short(clock(time)) });
    return found;
  }
  const round = localMarks(horizon, step, offsets, words);
  // On a narrow strip a run may have a single Monday, or one just before its end, where no text has room.
  if (step <= 86400 || round.filter(({ time }) => time < horizon - 0.3 * least).length > 1) return round;
  return localMarks(horizon, Math.ceil(least / 86400) * 86400, offsets, words);
}

function localMarks(horizon: number, step: number, offsets: readonly Offset[], words: Words): Mark[] {
  const found: Mark[] = [];
  // Counted from a Monday, as 1970 began on a Thursday; or from the first midnight.
  const origin = step % 604800 === 0 ? 4 * 86400 : Math.ceil(offsets[0]!.zero / 86400) * 86400;
  offsets.forEach(({ from, zero }, i) => {
    const till = offsets[i + 1]?.from ?? Infinity;
    for (let local = Math.ceil((zero + from - origin) / step) * step + origin; ; local += step) {
      const time = local - zero;
      if (time >= till || time > horizon * SLACK) return;
      // An hour that comes twice, or a day that is an hour shorter, can bring two marks close together.
      if (time - (found.at(-1)?.time ?? -Infinity) < step * 0.6) continue;
      found.push({ time, text: local % 86400 === 0 ? day(local, words) : short(timeOfDay(local)) });
    }
  });
  return found;
}

export const percent = (share: number): string =>
  `${share > 0 && share < 0.005 ? '<1' : String(Math.round(share * 100))} %`;

/** A parameter of the model in short, such as `42s` or `5h on average`. */
export function parameter(value: unknown, words: Words): string {
  if (typeof value !== 'object' || value === null) return String(value);
  const v = value as Record<string, unknown>;
  const text = (key: string): string => String(v[key]);
  const time = v['per_variant'] ?? v['time'];
  if (time !== undefined) {
    const lasts = parameter(time, words);
    return v['by'] === undefined ? lasts : `${lasts}, ${words.by(who(v['by'] as By, words))}`;
  }
  if (v['share'] !== undefined && v['shifts'] !== undefined) return `${text('share')}, ${words.inARow(text('shifts'))}`;
  switch (v['dist']) {
    case 'triangular':
      return words.rangeMostly(text('min'), text('max'), text('mode'));
    case 'uniform':
      return words.range(text('min'), text('max'));
    case 'normal':
      return `${text('mean')} ± ${text('sd')}`;
    case 'weibull':
      return words.weibull(text('scale'), text('shape'));
    case undefined:
      return '…';
    default:
      return 'mean' in v ? words.average(text('mean')) : text('dist');
  }
}

/** A name and its value; `part` if it belongs to the row above, such as one variant. */
export type Row = readonly [name: string, value: string, part?: 'part'];

/**
 * The parameters of a component that have a name for people, but for some keys: each with its name and its value, and
 * below it the variants that have a value of their own.
 */
export function parameters(component: object, words: Words, without: readonly string[] = []): Row[] {
  const values = component as Readonly<Record<string, unknown>>;
  return Object.entries(words.parameters).flatMap(([key, name]): Row[] => {
    if (without.includes(key)) return [];
    const value = values[key];
    const variants = Object.entries(values[`${key}_by_variant`] ?? {}).map(([variant, own]): Row => [
      words.variant(variant),
      parameter(own, words),
      'part',
    ]);
    if (value === undefined) return variants.length === 0 ? [] : [[name, words.perVariant], ...variants];
    return [[name, key.endsWith('_by') ? who(value as By, words) : parameter(value, words)], ...variants];
  });
}

/** Who does a task, such as `fitter or setter` or `2 of fitters`. */
export function who(by: By, words: Words): string {
  if (typeof by === 'string') return by;
  return 'of' in by ? words.byNumber(by.people, who(by.of, words)) : by.join(words.or);
}
