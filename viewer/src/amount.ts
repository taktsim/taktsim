// A value of a result with its `±`, rounded as the program prints it (`text/numbers.rs`, ADR-0049 §3): the page and the
// terminal say the same number.
import type { Words } from './words.ts';

const [MINUTE, HOUR] = [60, 3600];

/** The digits after the point that an error leaves: its first digit, and one more if that is a 1. Negative: tens. */
function placesOf(half: number): number {
  const [first = '', exponent = ''] = half.toExponential(1).split('e');
  return (Number(first) < 2 ? 1 : 0) - Number(exponent);
}

/** Rounded to so many digits after the point; never a zero with a minus. */
function fixed(words: Words, x: number, places: number): string {
  const text = words.number(roundTo(x, places), Math.max(0, places));
  return /^-[0.,]*$/.test(text) ? text.slice(1) : text;
}

const roundTo = (x: number, places: number): number =>
  places >= 0 ? Number(x.toFixed(Math.min(places, 20))) : Math.round(x * 10 ** places) / 10 ** places;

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

/** A length of time that is rounded already, such as `3 min 32.4 s`. */
function compound(words: Words, seconds: number, places: number): string {
  const unit = (value: number, name: string, digits = 0): string => `${words.number(value, digits)}\u00a0${name}`;
  const digits = Math.max(0, places);
  const [hours, minutes] = [Math.floor(seconds / HOUR), Math.floor((seconds % HOUR) / MINUTE)];
  const rest = roundTo(seconds % MINUTE, digits);
  const parts = [
    ...(hours > 0 ? [unit(hours, 'h')] : []),
    ...(minutes > 0 || (hours > 0 && rest > 0) ? [unit(minutes, 'min')] : []),
    ...(rest > 0 || seconds < MINUTE ? [unit(rest, 's', digits)] : []),
  ];
  return parts.join(' ');
}

function time(words: Words, seconds: number, half: number | null): string {
  if (half === null) {
    if (seconds === 0) return '0\u00a0s';
    if (seconds >= HOUR) return compound(words, Math.round(seconds / MINUTE) * MINUTE, 0);
    const places = seconds >= 10 ? 0 : seconds >= 1 ? 1 : 1 - Math.floor(Math.log10(seconds));
    return compound(words, roundTo(seconds, places), places);
  }
  const places = placesOf(half);
  // Of hours only whole minutes are left where the error is as large.
  const whole = (x: number): number => {
    const rounded = roundTo(x, places);
    return rounded >= HOUR && 10 ** -places >= MINUTE ? Math.round(rounded / MINUTE) * MINUTE : rounded;
  };
  return `${compound(words, whole(seconds), places)} ± ${compound(words, whole(half), places)}`;
}

/** Only a share close to nothing, or to everything, says so without an error. */
const wholePercent = (percent: number): string =>
  percent > 0 && percent < 1 ? '<1' : percent > 99 && percent < 100 ? '>99' : String(Math.round(percent));

/** A value in the unit people use, with half the width of its interval if one is known. */
export function amount(words: Words, unit: string, value: number, half: number | null): string {
  if (unit.endsWith('/s')) return number(words, value * HOUR, half === null ? null : half * HOUR);
  if (unit !== 's' && unit !== 'share') return number(words, value, half);
  const size = Math.abs(value);
  const percent = half === null ? wholePercent(size * 100) : number(words, size * 100, half * 100);
  const text = unit === 's' ? time(words, size, half) : `${percent}\u00a0%`;
  // No minus before what is rounded to nothing.
  return value < 0 && /[1-9]/.test(text.split(' ± ')[0]!) ? `-${text}` : text;
}
