// A value of a result with its `±`, rounded as the program prints it (`text/numbers.rs`, ADR-0049 §3): the page and the
// terminal say the same number.
import type { Words } from './words.ts';

const [SECOND, MINUTE, HOUR] = [1e9, 60e9, 3600e9];
const PER_HOUR = 3600;
const MAX_DECIMALS = 12;

/** The digits after the point that an error leaves: its first digit, and one more if that is a 1. Negative: tens. */
function placesOf(half: number): number {
  const [first = '', exponent = ''] = half.toExponential(1).split('e');
  const places = (Number(first) < 2 ? 1 : 0) - Number(exponent);
  return Math.max(-MAX_DECIMALS, Math.min(MAX_DECIMALS, places));
}

/** Rounded to so many digits after the point; never a zero with a minus. */
function fixed(words: Words, x: number, places: number): string {
  const text = words.number(roundTo(x, places), Math.max(0, places));
  return /^-[0.,]*$/.test(text) ? text.slice(1) : text;
}

/** To the nearest; what lies just in the middle goes to the even digit after the point, and away from zero before it. */
function roundTo(x: number, places: number): number {
  const size = Math.abs(x);
  const step = 10 ** Math.abs(places);
  if (places < 0) return Math.sign(x) * Math.round(size / step) * step;
  // Only an odd number of these parts, which are powers of two, is just in the middle.
  if ((size * 2 ** (places + 1)) % 2 !== 1) return Number(x.toFixed(places));
  const below = Math.floor(size * step);
  return (Math.sign(x) * (below + (below % 2))) / step;
}

/** A number without an error: about three digits. */
function plain(words: Words, x: number): string {
  const size = Math.abs(x);
  if (size === 0) return '0';
  const places = size >= 100 ? 0 : size >= 1 ? 1 : Math.max(0, placesOf(size));
  return fixed(words, x, places).replace(/[.,]0$/, '');
}

function number(words: Words, x: number, half: number | null): string {
  if (half === null) return plain(words, x);
  const places = placesOf(half);
  return `${fixed(words, x, places)} ± ${fixed(words, half, places)}`;
}

/** A length of time in nanoseconds that is rounded already, such as `3 min 32.4 s`. */
function compound(words: Words, time: number, digits: number): string {
  const unit = (value: number, name: string, places = 0): string => `${words.number(value, places)}\u00a0${name}`;
  const [hours, minutes, rest] = [Math.floor(time / HOUR), Math.floor((time % HOUR) / MINUTE), time % MINUTE];
  const parts = [
    ...(hours > 0 ? [unit(hours, 'h')] : []),
    ...(minutes > 0 || (hours > 0 && rest > 0) ? [unit(minutes, 'min')] : []),
    ...(rest > 0 || time < MINUTE ? [unit(rest / SECOND, 's', digits)] : []),
  ];
  return parts.join(' ');
}

function duration(words: Words, seconds: number, error: number | null): string {
  const time = Math.round(seconds * SECOND);
  const half = Math.round((error ?? 0) * SECOND);
  const to = (x: number, step: number): number => Math.round(x / step) * step;
  // An error below a nanosecond is that of computing.
  if (half === 0) {
    if (time === 0) return '0\u00a0s';
    if (time >= HOUR) return compound(words, to(time, MINUTE), 0);
    const places = time >= 10 * SECOND ? 0 : time >= SECOND ? 1 : 11 - String(time).length;
    return compound(words, to(time, 10 ** (9 - Math.min(places, 9))), Math.min(places, 9));
  }
  const places = Math.max(-9, Math.min(9, placesOf(half / SECOND)));
  const step = 10 ** (9 - places);
  const rounded = (x: number): string => {
    const near = to(x, step);
    // Of hours only whole minutes are left where the error is as large.
    return compound(words, near >= HOUR && step >= MINUTE ? to(near, MINUTE) : near, Math.max(0, places));
  };
  return `${rounded(time)} ± ${rounded(half)}`;
}

/** Only a share close to nothing, or to everything, says so without an error. */
const wholePercent = (percent: number): string =>
  percent > 0 && percent < 1 ? '<1' : percent > 99 && percent < 100 ? '>99' : String(roundTo(percent, 0));

/** What `amount` says, without the error. */
const alone = (text: string): string => text.replace(/ ± .*?(\u00a0%)?$/, '$1');

/**
 * A value alone, with the digits that an error as large as `half` leaves, such as how large a gap may be that is known
 * that well. It keeps one digit at least.
 */
export function near(words: Words, unit: string, value: number, half: number | null): string {
  const size = Math.min(half ?? 0, Math.abs(value));
  return alone(amount(words, unit, value, size > 0 ? size : null));
}

/** A value that somebody wrote, with its own digits: up to three after the point. */
export function stated(words: Words, unit: string, value: number): string {
  const scale = unit.endsWith('/s') ? PER_HOUR : unit === 'share' ? 100 : 1;
  const size = value * scale;
  const places = [0, 1, 2].find((digits) => Math.abs(size - Number(size.toFixed(digits))) < 1e-9) ?? 3;
  return alone(amount(words, unit, value, 5 / 10 ** places / scale));
}

/** A value in the unit people use, with half the width of its interval if one is known. */
export function amount(words: Words, unit: string, value: number, half: number | null): string {
  if (unit.endsWith('/s')) return number(words, value * PER_HOUR, half === null ? null : half * PER_HOUR);
  if (unit !== 's' && unit !== 'share') return number(words, value, half);
  const size = Math.abs(value);
  const percent = half === null ? wholePercent(size * 100) : number(words, size * 100, half * 100);
  const text = unit === 's' ? duration(words, size, half) : `${percent}\u00a0%`;
  if (value < 0 && /^[<>]/.test(text)) return `${text.startsWith('<') ? '>' : '<'}-${text.slice(1)}`;
  // No minus before what is rounded to nothing.
  return value < 0 && /[1-9]/.test(text.split(' ± ')[0]!) ? `-${text}` : text;
}
