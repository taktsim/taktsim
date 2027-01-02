// How well the line fits measured data: what `taktsim view --fit` shows of the document of `calibrate` or `compare`
// (ADR-0078). Every value, gap and verdict is the document's: the page judges nothing. It knows no page.
import { amount, near, stated } from './amount.ts';
import { calendarDate } from './format.ts';
import { halfOf } from './first.ts';
import type { Accuracy, Mark } from './first.ts';
import type { Model } from './model.ts';
import { VERDICTS } from './result.ts';
import type { Compared, Factor, Verdict } from './result.ts';
import { listed, placeOf, stateOf, statisticOf, wordOf } from './results.ts';
import type { Words } from './words.ts';

interface Side {
  /** Missing where it has none. */
  readonly value?: number;
  readonly accuracy: readonly (Accuracy & { readonly kind: string })[];
}

/** A value of the document, `checks[]` of `taktsim-comparison/2`. */
export interface Check {
  readonly metric: string;
  readonly row: {
    readonly statistic?: string;
    readonly factor?: string;
    /** One class, such as `stop=jam` or `order=W10-1`. */
    readonly label?: string;
    readonly states?: readonly string[];
  };
  readonly unit: string;
  readonly data: { readonly entity: string; readonly signal: string };
  readonly simulated: Side;
  readonly measured: Side;
  /** Simulated less measured. */
  readonly gap?: { readonly value: number; readonly half_width?: number };
  /** `relative` is a share of the measured value, without which there is no `value`. */
  readonly threshold: { readonly relative?: number; readonly value?: number };
  readonly verdict: string;
  readonly reason?: string;
  readonly next_step?: { readonly needs: readonly string[] };
  readonly gap_beyond_threshold?: boolean;
}

/** The comparison with some periods. */
export interface FitPart {
  readonly which: Compared;
  readonly periods: number;
  /** When the first period starts, as the document has it, such as `2026-03-02T06:00:00+01:00`. */
  readonly first?: string;
  /** When the last one starts and ends. */
  readonly last?: readonly string[];
  /** The periods are shifts of a calendar. */
  readonly shifts: boolean;
  readonly runs: number;
  readonly checks: readonly Check[];
  /** What the program warns of, in English as all its messages, and the metric that it is about. */
  readonly notes: readonly { readonly message: string; readonly metric?: string }[];
}

/** What the program sends of the document (`crates/taktsim-cli/src/view/fit.rs`). */
export interface Fit {
  /** An edit has made the line another one than that of the document: then nothing else is here. */
  readonly other_line?: true;
  readonly parts?: readonly FitPart[];
  /** Of a calibration. */
  readonly verdict?: string;
  readonly reason?: string;
  /** Where the fitted values of a rejected model stand that went as far as they may. */
  readonly at_limit?: readonly string[];
  /** How much in the data may be wrong, which only the plant can say. */
  readonly doubts?: number;
  /** The version of taktsim that judged it, if it is another one. */
  readonly made_with?: string;
}

/** A verdict that the page does not know counts as the document counts it. */
export const verdictOf = ({ verdict }: Check): Verdict => VERDICTS.find((known) => known === verdict) ?? 'not_judged';

/** The checks of one component, or of all; what needs work first. */
export function checksOf({ checks }: FitPart, only?: string): Check[] {
  const some = only === undefined ? checks : checks.filter(({ metric }) => placeOf(metric) === only);
  return VERDICTS.flatMap((verdict) => some.filter((check) => verdictOf(check) === verdict));
}

const SIGNS: Readonly<Record<Verdict, string>> = { differs: '≠', not_judged: '–', cannot_tell_yet: '?', agrees: '=' };
/** The sign of a verdict, lit where the value does not match. */
export const signOf = (check: Check): Mark => {
  const verdict = verdictOf(check);
  return { place: SIGNS[verdict], leads: verdict === 'differs' };
};

/** The components with a value that does not match. */
export function missesOf(fit: Fit | null): ReadonlyMap<string, Mark> {
  const misses = (fit?.parts ?? []).flatMap(({ checks }) => checks.filter((check) => verdictOf(check) === 'differs'));
  return new Map(misses.map((check) => [placeOf(check.metric), signOf(check)]));
}

/** What a value is, such as `working`, without its place. */
export function whatOf(words: Words, model: Model, { checks }: FitPart, check: Check): string {
  const { metric, row, data } = check;
  const { factor, states, statistic, label } = row;
  const kind = wordOf(metric);
  const [key = '', name = ''] = label?.split(/=(.*)/s) ?? [];
  const longest = kind === 'stop_length' && statistic === 'max';
  const what =
    states !== undefined
      ? states.map((state) => stateOf(words, model.byId.get(placeOf(metric)), state)).join(words.fit.or)
      : factor !== undefined
        ? factor === 'oee'
          ? 'OEE'
          : words.results.factors[factor as Factor]
        : kind === 'order_completion'
          ? words.fit.finished(name)
          : longest
            ? words.results.longestStop
            : (words.results.metrics[kind] ?? metric);
  // The data of another check of the same value tell the two apart.
  const same = checks.filter((one) => one.metric === metric && JSON.stringify(one.row) === JSON.stringify(row));
  const more = [
    longest ? null : statisticOf(words, statistic),
    key === 'order' || name === '' ? null : name,
    same.length > 1 ? words.fit.data(data.entity, data.signal) : null,
  ].filter((one) => one !== null);
  return [what, ...more].join(', ');
}

/** What the document says of a value, in words, and why no more can be said. */
export function saidOf(words: Words, check: Check): string {
  const say = words.fit;
  const verdict = verdictOf(check);
  const said = say.verdicts[verdict];
  if (verdict === 'differs' || verdict === 'agrees') return said;
  const { reason = '', next_step, gap_beyond_threshold } = check;
  if (reason === 'not_shown_within') return gap_beyond_threshold === true ? `${said}: ${say.gapTooLarge}` : said;
  // What does not fit between the data and the check says more than the reason.
  const why = [...(next_step?.needs ?? []), reason].map((one) => say.reasons[one]).find((one) => one !== undefined);
  return `${said}: ${why ?? reason.replaceAll('_', ' ')}`;
}

const sideOf = (words: Words, unit: string, { value, accuracy }: Side): string =>
  value === undefined ? words.results.noValue : amount(words, unit, value, halfOf(accuracy));

export const simulatedOf = (words: Words, { unit, simulated }: Check): string => sideOf(words, unit, simulated);
export const measuredOf = (words: Words, { unit, measured }: Check): string => sideOf(words, unit, measured);

/** The gap with its sign: above 0 the model is higher than the data. */
export function gapOf(words: Words, { unit, gap }: Check): string {
  if (gap === undefined) return words.results.noValue;
  const text = amount(words, unit, gap.value, gap.half_width === 0 ? null : (gap.half_width ?? null));
  return gap.value > 0 && /[1-9]/.test(text.split(' ± ')[0]!) ? `+${text}` : text;
}

/** How large the gap may be: as the checks file has it, and a share of the measured value also in the unit of the gap. */
export function allowedOf(words: Words, { unit, gap, threshold: { relative, value } }: Check): string {
  if (relative === undefined) return value === undefined ? words.results.noValue : stated(words, unit, value);
  const share = stated(words, 'share', relative);
  return value === undefined
    ? words.fit.ofMeasured(share)
    : `${near(words, unit, value, gap?.half_width ?? null)} (${share})`;
}

const DAY = 86400;
/** The local time that is written in an instant, in seconds, whatever its offset is. */
const localOf = (instant = ''): number => Date.parse(`${instant.slice(0, 19)}Z`) / 1000;

/**
 * The first and the last day of the periods. A period belongs to the day on which it starts, as a shift does that ends
 * in the morning. One of more than 24 hours has the days up to its end, and an end before noon is that of the day before:
 * a week from Monday ends on Sunday, whether it starts at midnight or with the early shift.
 */
function daysOf(words: Words, { first, last = [] }: FitPart): string | null {
  const [from, start, end] = [first, ...last].map(localOf);
  if (from === undefined || start === undefined || end === undefined || !Number.isFinite(from + start + end))
    return null;
  return words.days(calendarDate(from), calendarDate(end - start > DAY ? end - DAY / 2 : start));
}

/** What a list of values is about: which periods, how many, and when they were. */
export function titleOf(words: Words, part: FitPart, checks: readonly Check[]): string {
  const misses = checks.filter((check) => verdictOf(check) === 'differs').length;
  const days = daysOf(words, part);
  const title = `${words.fit.parts[part.which](part.periods, part.shifts)}${days === null ? '' : ` (${days})`}`;
  return misses === 0 ? title : `${title}: ${words.fit.misses(misses, checks.length)}`;
}

/** The answer of the document on the whole line, in a few sentences. */
export function answerOf(words: Words, fit: Fit): string {
  const { at_limit = [] } = fit;
  const answer = verdictAnswer(words, fit);
  return at_limit.length === 0 ? answer : `${answer} ${words.fit.atLimit(listed(words, at_limit), at_limit.length)}`;
}

function verdictAnswer(words: Words, { verdict, reason, parts = [] }: Fit): string {
  const say = words.fit;
  if (verdict !== undefined) {
    const differs = (one: FitPart): boolean => one.checks.some((check) => verdictOf(check) === 'differs');
    if (verdict === 'rejected' && !parts.some((part) => part.which === 'fitted' && differs(part)))
      return say.rejectedLater;
    if (verdict === 'partially_calibrated' && reason === 'reaches_limit') return say.reachesLimit;
    return say.calibration[verdict] ?? verdict.replaceAll('_', ' ');
  }
  const checks = parts.flatMap((part) => part.checks);
  const all = checks.length;
  const number = (is: (check: Check) => boolean): number => checks.filter(is).length;
  const differ = number((check) => verdictOf(check) === 'differs');
  const untold = number((check) => check.reason === 'not_shown_within');
  // Too few data to judge a value at all fail the comparison, as what could not be judged does.
  const unchecked = number((check) => ['not_judged', 'cannot_tell_yet'].includes(verdictOf(check))) - untold;
  if (differ > 0)
    return [say.differ(differ, all), ...(unchecked === 0 ? [] : [say.unchecked(unchecked, all)])].join(' ');
  if (unchecked > 0) return say.unchecked(unchecked, all);
  return untold > 0 ? say.untold(untold, all) : say.match(all);
}

/** What one has to know of the values: of one component, or of all. */
export function fitNotes(words: Words, fit: Fit, only?: string): string[] {
  const say = words.fit;
  const { parts = [], doubts = 0, made_with } = fit;
  const about = (metric: string | undefined): boolean =>
    only === undefined || (metric !== undefined && placeOf(metric) === only);
  const values = parts.flatMap((part) => part.checks).filter(({ metric }) => about(metric));
  const own = values.filter(({ simulated }) => simulated.accuracy.some(({ kind }) => kind === 'ideal_time_not_stated'));
  const stations = [...new Set(own.map(({ metric }) => placeOf(metric)))];
  const warned = parts.flatMap(({ notes }) =>
    notes.filter(({ metric }) => about(metric)).map(({ message }) => message),
  );
  const runs = parts[0]?.runs ?? 0;
  return [
    ...(values.length > 0 ? [say.about(runs)] : []),
    ...(only === undefined && missesOf(fit).size > 0 ? [say.marked] : []),
    ...(only === undefined && doubts > 0 ? [say.doubts(doubts)] : []),
    ...(made_with === undefined ? [] : [say.madeWith(made_with)]),
    ...(stations.length > 0 ? [words.results.ownAverage(listed(words, stations))] : []),
    ...new Set(warned),
  ];
}
