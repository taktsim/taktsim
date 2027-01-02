// What each stop of a day cost: what `taktsim stop-costs --view` shows of its document (ADR-0077 §8). Every value and
// every answer is the document's: the page judges nothing. It knows no page.
import { amount } from './amount.ts';
import type { Mark } from './first.ts';
import { calendarDate } from './format.ts';
import type { Words } from './words.ts';

/** Parts, with the 95 % interval for this day if there is one. */
export interface DayParts {
  readonly value: number;
  readonly lower?: number;
  readonly upper?: number;
}

/** A stop of the day, `stops[]` of `taktsim-stop-costs/1`. */
export interface DayStop {
  /** By time, from 1. */
  readonly number: number;
  readonly station: string;
  readonly reason: string;
  /** When it began, such as `2026-03-17T10:15:00+01:00`. */
  readonly from: string;
  /** In seconds. */
  readonly lasts: number;
  /** Missing where it was not tried. */
  readonly cost?: DayParts;
  readonly if_waiting?: { readonly parts: DayParts; readonly waited: readonly number[] };
}

/** A stop that began in the working time before the day and went on into it. */
export type EarlierStop = Pick<DayStop, 'station' | 'reason' | 'from' | 'lasts'>;

/** What several stops cost together, and the sum of what each costs by itself. */
export interface Together {
  readonly stops: readonly number[];
  readonly parts: DayParts;
  readonly one_by_one?: number;
}

/** What the page reads of `taktsim-stop-costs/1`. */
export interface StopCosts {
  readonly day: string;
  readonly from: string;
  readonly answer: string;
  readonly reason?: string;
  readonly counted: { readonly parts?: number };
  readonly replayed: { readonly seeds: readonly number[]; readonly parts?: number };
  /** What is missing beside the stops; below 0 the line made more. */
  readonly missing?: DayParts;
  /** How many more the model usually makes than the line, in the hours of this day. */
  readonly usual_gap?: { readonly parts: number };
  readonly ordinary_days: { readonly days: readonly unknown[] };
  /** What cost the most first. */
  readonly stops: readonly DayStop[];
  readonly from_before: readonly EarlierStop[];
  readonly all_together?: Together;
  /** Stops without a cost, and why, such as `max_stops`. */
  readonly not_tried: readonly { readonly reason: string; readonly stops: readonly number[] }[];
  readonly still_drawn: readonly { readonly station: string; readonly stops: readonly string[] }[];
  readonly unused_names: readonly { readonly entity: string; readonly signal: string }[];
  readonly warnings: readonly { readonly message: string }[];
}

/** What the program sends of the day (`crates/taktsim-cli/src/view/day.rs`). */
export interface Day {
  readonly document: StopCosts;
  /** When the day begins in the run, in seconds. */
  readonly begins: number;
  /** The stops that are struck out, by their numbers: the run shown does not have them. */
  readonly struck: readonly number[];
  readonly together?: Together;
  /** What the day makes more without them is still being tried. */
  readonly waits: boolean;
}

/** The document says what the stops cost, and so what the day makes without some of them. */
export const hasCosts = ({ document }: Day): boolean => document.answer !== 'cannot_tell_yet';

/** The stops of one station, or of all. */
export const stopsOf = ({ document: { stops } }: Day, only?: string): readonly DayStop[] =>
  only === undefined ? stops : stops.filter(({ station }) => station === only);

/** When a stop began, in seconds of the run. */
export const momentOfStop = ({ begins, document }: Day, { from }: DayStop): number =>
  begins + (Date.parse(from) - Date.parse(document.from)) / 1000;

/** The larger of its two costs, by which the document lists the stops. */
const most = ({ cost, if_waiting }: DayStop): number => Math.max(cost?.value ?? 0, if_waiting?.parts.value ?? 0);

/** A stop's number, lit if no other stop cost more. */
export const markOf = ({ document: { stops } }: Day, stop: DayStop): Mark => ({
  place: stop.number,
  leads: most(stop) > 0 && stops.every((other) => most(other) <= most(stop)),
});

/** At each station the stop that cost the most there, if it cost anything and is not struck out. */
export function marksOfDay(day: Day | null): ReadonlyMap<string, Mark> {
  const marks = new Map<string, Mark>();
  for (const stop of day?.document.stops ?? [])
    if (most(stop) > 0 && !day!.struck.includes(stop.number) && !marks.has(stop.station))
      marks.set(stop.station, markOf(day!, stop));
  return marks;
}

/** A number of parts with its `±`. */
export const partsOf = (words: Words, { value, upper }: DayParts): string =>
  amount(words, 'parts', value, upper === undefined || upper <= value ? null : upper - value);

export const costOf = (words: Words, { cost }: DayStop): string =>
  cost === undefined ? words.stops.notTried : partsOf(words, cost);

/** What a stop was: its reason, when it began and how long it took. */
export const aboutStop = (words: Words, day: Day, { reason, from, lasts }: EarlierStop): string =>
  `${reason}, ${timeIn(words, day, from)}, ${amount(words, 's', lasts, null)}`;

/** A time of the day; one of another date has it, as a day is a shift, which can go on after midnight. */
const timeIn = (words: Words, { document: { day } }: Day, from: string): string =>
  words.stops.at(from.startsWith(day) ? from.slice(11, 16) : `${from.slice(0, 10)} ${from.slice(11, 16)}`);

/** The stops from before the day that go on into it, of one station or of all: they are played, and have no cost. */
export const fromBefore = (words: Words, day: Day, only?: string): string[] =>
  day.document.from_before
    .filter(({ station }) => only === undefined || station === only)
    .map((stop) => words.stops.fromBefore(stop.station, stop.reason, timeIn(words, day, stop.from)));

/** What it cost if others waited for its people. */
export const ifWaiting = (words: Words, { if_waiting }: DayStop): string | null =>
  if_waiting === undefined ? null : words.stops.ifWaiting(partsOf(words, if_waiting.parts), if_waiting.waited);

export function titleOfDay(words: Words, { document: { day } }: Day): string {
  const date = calendarDate(Date.parse(`${day}T00:00:00Z`) / 1000);
  return words.stops.title(words.days(date, date));
}

/** What the line made, and what the model makes with the same stops. */
export function madeOn(words: Words, { document: { counted, replayed } }: Day): string {
  const number = (x: number | undefined): string | null => (x === undefined ? null : amount(words, 'parts', x, null));
  return words.stops.made(number(counted.parts), number(replayed.parts));
}

/** The answer on the day: whether something is missing that no stop explains. */
export function answerOfDay(words: Words, { document }: Day): string {
  const { answer, reason = '', missing, ordinary_days, usual_gap } = document;
  const say = words.stops;
  if (missing === undefined) return say.cannotTell[reason]?.(ordinary_days.days.length) ?? say.noAnswer;
  const turned = { value: Math.abs(missing.value), upper: Math.abs(missing.value) + half(missing) };
  const parts = partsOf(words, turned);
  const said =
    answer === 'missing'
      ? say.missing(parts)
      : answer === 'more_than_explained'
        ? say.more(parts)
        : say.explained(parts, missing.value < 0);
  if (usual_gap === undefined) return said;
  const usual = amount(words, 'parts', Math.abs(usual_gap.parts), null);
  return `${said} ${say.usually(usual, usual_gap.parts < 0)}`;
}

const half = ({ value, upper = value }: DayParts): number => upper - value;

/** What is struck out, and what the day makes more without it. */
export function withoutStruck(words: Words, { struck, together, waits }: Day): string | null {
  const say = words.stops;
  if (struck.length === 0) return null;
  if (waits) return say.trying(struck);
  if (together === undefined) return say.notKnown(struck);
  return `${say.without(struck, partsOf(words, together.parts))}${sumOf(words, together)}`;
}

/** What all stops cost together, where there are several. */
export function allTogether(words: Words, { document: { all_together } }: Day): string | null {
  if (all_together === undefined || all_together.stops.length < 2) return null;
  return `${words.stops.all(partsOf(words, all_together.parts))}${sumOf(words, all_together)}`;
}

/** Why it is not the sum of the costs, if it is not. */
function sumOf(words: Words, { stops, parts, one_by_one }: Together): string {
  if (one_by_one === undefined || stops.length < 2) return '';
  const [sum, all] = [one_by_one, parts.value].map((x) => amount(words, 'parts', x, null)) as [string, string];
  return sum === all ? '' : ` ${one_by_one < parts.value ? words.stops.hid(sum) : words.stops.wonTwice(sum)}`;
}

/** What one has to know of the costs. */
export function dayNotes(words: Words, day: Day): string[] {
  const say = words.stops;
  const { stops, not_tried, still_drawn, unused_names, warnings } = day.document;
  const names = (all: readonly string[]): string => [...new Set(all)].join(', ');
  return [
    ...(unused_names.length > 0 ? [say.unused(names(unused_names.map((one) => `${one.entity}: ${one.signal}`)))] : []),
    ...tooHigh(words, day, stops),
    // Where nothing can be said the answer says why.
    ...(hasCosts(day)
      ? not_tried.flatMap(({ reason, stops: left }) => say.whyNotTried[reason]?.(left.length) ?? [])
      : []),
    ...(still_drawn.length > 0 ? [say.stillDrawn(names(still_drawn.map(({ station }) => station)))] : []),
    ...warnings.map(({ message }) => message),
  ];
}

/** That the costs are too high, and why, where any of these stops has one. */
export const tooHigh = (words: Words, { document: { replayed } }: Day, stops: readonly DayStop[]): string[] =>
  stops.some(({ cost }) => cost !== undefined) ? [words.stops.tooHigh(replayed.seeds.length)] : [];

/** What a person changes: stops to strike out, and stops to bring back. */
export interface Strike {
  readonly out: readonly number[];
  readonly back: readonly number[];
}

/** What a tick asks for: a stop that the day has again, or no longer. */
export const tick = ({ number }: DayStop, has: boolean): Strike =>
  has ? { out: [], back: [number] } : { out: [number], back: [] };

/**
 * Asks the program to play the day so, and tells whether it takes that; the answer comes with the recording. The program knows what is struck out, so that
 * two quick clicks, or two open pages, add up.
 */
export async function strike(change: Strike): Promise<boolean> {
  try {
    const { ok } = await fetch('without', {
      method: 'PUT',
      headers: { 'content-type': 'application/json' },
      body: JSON.stringify(change),
    });
    return ok;
  } catch (error) {
    // The line above the drawing says that the program is gone.
    console.warn('taktsim view:', error);
    return false;
  }
}
