// What the page reads of the result of the run that it shows: the document of `taktsim run --format json`, which comes
// with the end of the recording. A saved page has only the part that `shown_part` keeps (crates/taktsim-cli/src/view/mod.rs).

export interface Value {
  readonly labels?: Readonly<Record<string, string>>;
  readonly value?: number | null;
  readonly accuracy: readonly { readonly kind: string; readonly reason?: string; readonly units_inside?: number }[];
}

export interface Metric {
  readonly name: string;
  readonly unit: string;
  /** What it covers: a stretch of the run, as durations since its start, or one moment. */
  readonly over?: { readonly from?: string; readonly to?: string };
  /** What the model declares in `observe` or `experiment.precision` that it answers. */
  readonly observables?: readonly string[];
  readonly values: readonly Value[];
}

/** What the model declares and the run has no value for, and why. */
export interface Unreported {
  readonly observable: string;
  readonly reason: string;
}

export interface ShiftResult {
  readonly calendar: string;
  readonly shift: string;
  /** The local date it starts on, such as `2026-03-02`. */
  readonly date: string;
  /** Whether the run has all of it. */
  readonly whole: boolean;
  readonly metrics: readonly Metric[];
  readonly unreported: readonly Unreported[];
}

export interface Result {
  readonly metrics: readonly Metric[];
  readonly shifts?: readonly ShiftResult[];
  readonly unreported?: readonly Unreported[];
  /** What a steady state leaves out at the start; `deleted_batches` is missing where the run is too short to find it. */
  readonly warm_up?: {
    readonly length: string;
    readonly mser5?: { readonly deleted_batches?: number; readonly at_search_limit?: boolean };
  };
}

/** What the label `stop` calls a stop that has none of the kinds of its station (ADR-0077 §7). */
export const NO_KIND = '(none)';

/** The rows of a metric; none if the result does not have it. */
export const valuesOf = (result: Result, metric: string): readonly Value[] =>
  result.metrics.find(({ name }) => name === metric)?.values ?? [];

/** The rows that a label tells apart, by that label. */
export function byLabel(result: Result, metric: string, label: string): ReadonlyMap<string, Value> {
  const rows = new Map<string, Value>();
  for (const value of valuesOf(result, metric)) {
    const name = value.labels?.[label];
    if (name !== undefined) rows.set(name, value);
  }
  return rows;
}

/** The value over all that a metric covers: the row without a label. */
export const overAll = (result: Result, metric: string): number | null =>
  valuesOf(result, metric).find(({ labels }) => labels === undefined)?.value ?? null;

/** What can be said of an order, what went wrong first, in the words of the label `status` of `order_status()`. */
export const ORDER_STATES = ['late', 'open', 'on_time', 'not_due'] as const;
/** `open`: due by the end of the run and not complete; `not_due`: due later, complete or not. */
export type OrderState = (typeof ORDER_STATES)[number];

/** The factors of the OEE, in the words of the label `factor` of `oee(…)`. */
export const FACTORS = ['availability', 'performance', 'quality'] as const;
export type Factor = (typeof FACTORS)[number];

/** What a comparison with measured data says of a value, what needs work first, as the program prints them. */
export const VERDICTS = ['differs', 'not_judged', 'cannot_tell_yet', 'agrees'] as const;
export type Verdict = (typeof VERDICTS)[number];
/** Which periods were compared: those kept back from a fit, those it was made from, or all without a fit. */
export type Compared = 'held_out' | 'fitted' | 'compared';
