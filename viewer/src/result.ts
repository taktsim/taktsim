// What the page reads of the result of the run that it shows: the document of `taktsim run --format json`, which comes
// with the end of the recording. A saved page has only the metrics named in `SHOWN` (crates/taktsim-cli/src/view/mod.rs).

export interface Value {
  readonly labels?: Readonly<Record<string, string>>;
  readonly value?: number | null;
  readonly accuracy: readonly { readonly kind: string; readonly units_inside?: number }[];
}

export interface Result {
  readonly metrics: readonly { readonly name: string; readonly unit: string; readonly values: readonly Value[] }[];
}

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
