// The results at the end of the run: the OEE of each station, what each kind of its stops took, the time to each Sink,
// and a row per shift. Every value is the one of the run's result document, and what that does not have is `null`: the
// page calculates none of them. It knows no page.
import { amount } from './amount.ts';
import { day } from './format.ts';
import { localAt, seconds } from './model.ts';
import type { Model, Part } from './model.ts';
import { FACTORS, NO_KIND } from './result.ts';
import type { Factor, Metric, Result, Unreported, Value } from './result.ts';
import type { Words } from './words.ts';

/** What `oee(…)` takes. */
const HAVE_OEE: readonly Part['type'][] = ['Assembly', 'Inspection', 'Machine', 'Split'];

export interface Oee {
  readonly station: string;
  readonly oee: number | null;
  readonly factors: Readonly<Record<Factor, number | null>>;
  /** No ideal time is stated, so the performance is measured against the station's own average. */
  readonly ownAverage: boolean;
  /** How many of its parts no inspection had judged at the end: the quality leaves them out. */
  readonly unjudged: number;
}

/** What one kind of stop of a station took, or one station of a Line that stopped it; `null` as its name: all of them. */
export interface Loss {
  readonly name: string | null;
  /** Of the planned time. */
  readonly share: number | null;
  /** `undefined` where a count is not a matter of the document, as at a Line. */
  readonly count: number | null | undefined;
  /** In seconds. */
  readonly average: number | null | undefined;
  /** It did not come in the whole run, also not in a start that the values leave out. */
  readonly never: boolean;
}

export interface LeadTime {
  readonly sink: string;
  /** The average, in seconds. */
  readonly average: number | null;
  /** How many parts were still inside at the end: the average leaves them out. */
  readonly inside: number;
}

/** What a row per shift says: a metric, and one of its rows. */
export interface Column {
  readonly metric: string;
  readonly unit: string;
  readonly labels: Value['labels'];
}

export interface Cell {
  readonly value: number | null;
  /** Why there is none, where the document says it. */
  readonly reason: string | null;
}

export interface Shift {
  readonly shift: string;
  readonly date: string;
  readonly whole: boolean;
  /** One for each column. */
  readonly cells: readonly Cell[];
}

export interface Results {
  /** What the values are about, in seconds of the run. */
  readonly stretch: { readonly from: number; readonly to: number };
  /** How the start that they leave out was chosen; `null` where nothing is left out. */
  readonly warmUp: 'stated' | 'found' | 'not_found' | null;
  /** The search for it ended where it may not look further. */
  readonly mayBeLonger: boolean;
  /** The model draws no random numbers. */
  readonly exact: boolean;
  /** By the id of the station, as the model lists them. */
  readonly oee: ReadonlyMap<string, Oee>;
  /** By the id of the station or Line, what took the most first. */
  readonly losses: ReadonlyMap<string, readonly Loss[]>;
  /** By the id of the Sink. */
  readonly leadTimes: ReadonlyMap<string, LeadTime>;
  readonly columns: readonly Column[];
  /** The shifts of each calendar, in the order of the document. */
  readonly shifts: ReadonlyMap<string, readonly Shift[]>;
  readonly unreported: readonly Unreported[];
}

type Labels = Readonly<Record<string, string>>;

/** The row with exactly these labels, but for `resource`, which the metric's name says too. */
function rowOf(metric: Metric | undefined, labels: Labels): Value | undefined {
  const wanted = Object.entries(labels);
  return metric?.values.find(({ labels: has = {} }) => {
    const more = Object.keys(has).filter((key) => key !== 'resource');
    return more.length === wanted.length && wanted.every(([key, value]) => has[key] === value);
  });
}

const insideOf = (row: Value | undefined): number =>
  row?.accuracy.find(({ kind }) => kind === 'censored')?.units_inside ?? 0;

/** What a metric is, and what it is of: `lead_time` and `out` of `lead_time(out)`. */
export const wordOf = (metric: string): string => metric.split('(', 1)[0]!;
export const placeOf = (metric: string): string => /\((.*)\)$/.exec(metric)?.[1] ?? '';

/** What the rows per shift say, as `run` chooses it: what the model declares, or how much each Sink got an hour. */
function columnsOf({ metrics }: Result): Column[] {
  // The document has no orders per shift.
  const declared = metrics.filter(({ name, observables = [] }) => observables.length > 0 && !name.startsWith('order_'));
  const shown = declared.length > 0 ? declared : metrics.filter(({ name }) => wordOf(name) === 'throughput');
  return shown.flatMap(({ name, unit, values }) => values.map(({ labels }) => ({ metric: name, unit, labels })));
}

/** Reads the document of a run that went on until `end`, in seconds. */
export function readResults(model: Model, result: Result, end: number): Results {
  const found = result.warm_up?.mser5;
  const from = seconds(result.warm_up?.length ?? '0s');
  const metrics = new Map(result.metrics.map((metric) => [metric.name, metric]));
  const value = (metric: string, labels: Labels = {}): number | null =>
    rowOf(metrics.get(metric), labels)?.value ?? null;

  const oee = new Map<string, Oee>();
  const losses = new Map<string, readonly Loss[]>();
  const leadTimes = new Map<string, LeadTime>();
  for (const { id, type, stops } of model.parts) {
    if (HAVE_OEE.includes(type)) {
      const metric = metrics.get(`oee(${id})`);
      const factor = (name: string): number | null => rowOf(metric, { factor: name })?.value ?? null;
      const [availability, performance, quality] = FACTORS.map(factor) as [number | null, number | null, number | null];
      const performs = rowOf(metric, { factor: 'performance' });
      oee.set(id, {
        station: id,
        oee: factor('oee'),
        factors: { availability, performance, quality },
        ownAverage: performs?.accuracy.some(({ kind }) => kind === 'ideal_time_not_stated') ?? false,
        unjudged: insideOf(rowOf(metric, { factor: 'quality' })),
      });
    }
    const share = `stop_share(${id})`;
    // The kinds come from the model, so that one without any value is named too.
    const names = stops.map(({ stop }) => stop);
    // Only recorded stops have none, and then the document has a row for them.
    if (rowOf(metrics.get(share), { stop: NO_KIND }) !== undefined) names.push(NO_KIND);
    const kinds = names.map((stop): Loss => {
      const [took, count] = [value(share, { stop }), value(`stops(${id})`, { stop })];
      const average = value(`stop_length(${id})`, { stop, statistic: 'mean' });
      return { name: stop, share: took, count, average, never: count === 0 && (took ?? 0) === 0 && from === 0 };
    });
    const stations = (metrics.get(share)?.values ?? []).flatMap(({ labels, value: of = null }): Loss[] =>
      labels?.['station'] === undefined
        ? []
        : [{ name: labels['station'], share: of, count: undefined, average: undefined, never: false }],
    );
    const all = [...kinds, ...stations].sort((a, b) => (b.share ?? -1) - (a.share ?? -1));
    if (all.length > 1)
      all.unshift({
        name: null,
        share: value(share),
        count: kinds.length > 0 ? value(`stops(${id})`) : undefined,
        average: undefined,
        never: false,
      });
    if (all.length > 0) losses.set(id, all);
    if (type === 'Sink') {
      const mean = rowOf(metrics.get(`lead_time(${id})`), { statistic: 'mean' });
      leadTimes.set(id, { sink: id, average: mean?.value ?? null, inside: insideOf(mean) });
    }
  }

  const columns = columnsOf(result);
  const observed = new Map(result.metrics.map(({ name, observables = [] }) => [name, observables]));
  const shifts = new Map<string, Shift[]>();
  for (const { calendar, shift, date, whole, metrics: of, unreported } of result.shifts ?? []) {
    const cells = columns.map(({ metric, labels }): Cell => {
      const { resource: _, ...rest } = labels ?? {};
      const found = rowOf(
        of.find(({ name }) => name === metric),
        rest,
      )?.value;
      const why = unreported.find(({ observable }) => observed.get(metric)?.includes(observable) === true);
      return { value: found ?? null, reason: found === undefined ? (why?.reason ?? null) : null };
    });
    const rows = shifts.get(calendar) ?? [];
    rows.push({ shift, date, whole, cells });
    shifts.set(calendar, rows);
  }

  return {
    stretch: { from, to: end },
    warmUp:
      from === 0 ? null : found === undefined ? 'stated' : found.deleted_batches === undefined ? 'not_found' : 'found',
    mayBeLonger: found?.at_search_limit ?? false,
    exact: result.metrics.some(({ values }) =>
      values.some(({ accuracy }) => accuracy.some(({ reason }) => reason === 'no_random_draws')),
    ),
    oee,
    losses,
    leadTimes,
    columns,
    shifts,
    unreported: result.unreported ?? [],
  };
}

/** A value as the page shows it; one that the run does not have is never a 0. */
export const shown = (words: Words, unit: string, value: number | null): string =>
  value === null ? words.results.noValue : amount(words, unit, value, null);

export const factorsOf = (words: Words, { factors }: Oee): string =>
  FACTORS.map((factor) =>
    `${words.results.factors[factor]} ${shown(words, 'share', factors[factor])}`.replaceAll(' ', '\u00a0'),
  ).join(' · ');

/** The average length of a stop, or why there is none. */
export function averageOf(words: Words, { count, average, never }: Loss): string {
  const { noValue, neverCame, noneEnded } = words.results;
  if (average !== null && average !== undefined) return amount(words, 's', average, null);
  return never ? neverCame : count === null || count === undefined ? noValue : noneEnded;
}

const whyNot = (words: Words, reason: string): string =>
  reason === 'undefined' ? words.results.nothingToMeasure : reason.replaceAll('_', ' ');

export function cellOf(words: Words, { unit }: Column, { value, reason }: Cell): string {
  if (value === null && reason !== null) return words.results.noValueAs(whyNot(words, reason));
  return shown(words, unit, value);
}

/** What a state of a component is called. */
export function stateOf(words: Words, part: Part | undefined, state: string): string {
  const names: Readonly<Record<string, string>> =
    part?.type === 'Line'
      ? words.line
      : part?.type === 'ShiftCalendar'
        ? words.calendar
        : part?.type === 'Operator'
          ? words.peopleShare
          : part?.type === 'Equipment'
            ? words.pieceShare
            : words.station;
  return names[state] ?? state;
}

/** The statistic of a length of time, if it is not the average, which its name says. */
export function statisticOf(words: Words, statistic: string | undefined): string | null {
  if (statistic === undefined || statistic === 'mean') return null;
  const { median, within, longest, shortest } = words.results.statistics;
  const share = /^p(\d+)$/.exec(statistic)?.[1];
  if (share !== undefined) return share === '50' ? median : within(share);
  return statistic === 'max' ? longest : statistic === 'min' ? shortest : statistic;
}

/** What each column is called: in words, or as the document names it where there are none or two would be called alike. */
export function headsOf(words: Words, model: Model, columns: readonly Column[]): string[] {
  const named = ({ metric, labels = {} }: Column): string => {
    const more = Object.entries(labels).flatMap(([key, value]) => (key === 'resource' ? [] : [value]));
    return [metric, ...more].join(' ');
  };
  const heads = columns.map((column) => {
    const { metric, labels = {} } = column;
    const place = placeOf(metric);
    const { resource: _, state, factor, statistic, station, ...rest } = labels;
    const what =
      state !== undefined
        ? stateOf(words, model.byId.get(place), state)
        : factor !== undefined
          ? factor === 'oee'
            ? 'OEE'
            : words.results.factors[factor as Factor]
          : station !== undefined
            ? words.results.stoppedBy(station)
            : words.results.metrics[wordOf(metric)];
    if (what === undefined) return named(column);
    if (wordOf(metric) === 'stop_length' && statistic === 'max')
      return [`${place}: ${words.results.longestStop}`, ...Object.values(rest)].join(', ');
    const names = Object.values(rest).map((name) => (name === NO_KIND ? words.results.noKind : name));
    const more = [statisticOf(words, statistic), ...names].filter((one) => one !== null);
    return [place === '' ? what : `${place}: ${what}`, ...more].join(', ');
  });
  return heads.map((head, i) => (heads.indexOf(head) === heads.lastIndexOf(head) ? head : named(columns[i]!)));
}

/** When a shift was: its date, with the year if it is not that of the start, and whether the run has only a part of it. */
export function dateOf(words: Words, model: Model, { date, whole }: Shift): string {
  const at = Date.parse(`${date}T00:00:00Z`) / 1000;
  const year = (local: number): number => new Date(local * 1000).getUTCFullYear();
  const text = day(at, words, year(at) !== year(localAt(model.local, 0) ?? at));
  return whole ? text : words.results.inPart(text);
}

/** So many stations are named in a note on all of them. */
const NAMED = 5;
export const listed = (words: Words, names: readonly string[]): string =>
  names.length > NAMED + 1
    ? words.results.andOthers(names.slice(0, NAMED).join(', '), names.length - NAMED)
    : names.join(', ');

/** What the numbers are about, and that one run has no error bar. */
export function aboutOf(words: Words, { stretch, warmUp, exact }: Results): string {
  const say = words.results;
  const time = (of: number): string => amount(words, 's', of, null);
  const about =
    warmUp === 'not_found'
      ? say.tooShort
      : warmUp === null
        ? say.wholeRun
        : say.after(time(stretch.from), time(stretch.to), warmUp === 'found' ? say.foundInRun : say.asStated);
  return `${about} ${exact ? say.exact : words.noErrorBar}`;
}

/** What makes a value less certain than it looks, as `run` says it: of one component, or of all. */
export function notesOf(words: Words, results: Results, only?: string): string[] {
  const say = words.results;
  const of = <T>(all: ReadonlyMap<string, T>): T[] =>
    only === undefined ? [...all.values()] : [all.get(only)].filter((one) => one !== undefined);
  const inside = of(results.leadTimes).filter((time) => time.inside > 0);
  const oee = of(results.oee);
  const average = oee.filter(({ ownAverage }) => ownAverage).map(({ station }) => station);
  const unjudged = oee.filter((one) => one.unjudged > 0);
  const count = (x: number): string => amount(words, 'items', x, null);
  const several = results.leadTimes.size > 1;
  return [
    ...(results.mayBeLonger ? [say.mayBeLonger] : []),
    ...inside.map((time) => say.inside(time.inside, several ? say.timeTo(time.sink) : say.time)),
    ...(unjudged.length === 0
      ? []
      : [
          say.unjudged(
            listed(
              words,
              unjudged.map((one) => `${one.station} (${count(one.unjudged)})`),
            ),
          ),
        ]),
    ...(average.length === 0 ? [] : [say.ownAverage(listed(words, average))]),
    ...(only === undefined
      ? results.unreported.map(({ observable, reason }) => say.notReported(observable, whyNot(words, reason)))
      : []),
  ];
}
