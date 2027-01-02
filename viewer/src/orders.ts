// The orders at the end of the run (ADR-0056 §5): which were late and by how much, as the result of the run says it, with
// the due dates of the model. It knows no page.
import { amount } from './amount.ts';
import { day, moment } from './format.ts';
import type { ModelDocument } from './generated/model.ts';
import { localAt } from './model.ts';
import type { Offset } from './model.ts';
import { byLabel, overAll } from './result.ts';
import type { OrderState, Result } from './result.ts';
import type { Words } from './words.ts';

export interface Order {
  readonly id: string;
  /** As the model states it: a local date, or a date and a time. */
  readonly due: string;
  readonly state: OrderState;
  /** Seconds from the due date to when it was complete, or to the end of the run; `null` if it is not due. */
  readonly late: number | null;
  /** When it was complete, in seconds of the run; `null` if it was not. */
  readonly complete: number | null;
  /** How many of its parts are in the line or not yet released, where the result says it: of an open one. */
  readonly left: number | null;
  readonly scrapped: number;
}

/** A share of the orders that were due, and how many it is. */
export interface Share {
  readonly kept: number;
  readonly share: number;
}

export interface Orders {
  /** By their state: the latest first, and those that were not late as the model lists them. */
  readonly by: Readonly<Record<OrderState, readonly Order[]>>;
  /** How many were due by the end of the run. */
  readonly due: number;
  /** `null` if none was due. */
  readonly onTime: Share | null;
  readonly inFull: Share | null;
}

/** The orders of a model with what the result says of each; `null` for a model without any. */
export function readOrders({ orders }: ModelDocument, result: Result): Orders | null {
  // The program sends the list, also where the file of the model names a CSV file.
  if (!Array.isArray(orders)) return null;
  const rows = (metric: string): ReturnType<typeof byLabel> => byLabel(result, metric, 'order');
  const onTime = rows('order_on_time()');
  const inFull = rows('order_on_time_in_full()');
  const lateness = rows('order_lateness()');
  const completion = rows('order_completion()');
  const losses = rows('order_scrapped()');
  const by: Record<OrderState, Order[]> = { late: [], open: [], on_time: [], not_due: [] };
  for (const { id, due } of orders) {
    const kept = onTime.get(id)?.value;
    const complete = completion.get(id)?.value ?? null;
    const state =
      kept === undefined ? 'not_due' : kept === 1 ? 'on_time' : complete === null ? ('open' as const) : 'late';
    const late = lateness.get(id);
    by[state].push({
      id,
      due,
      state,
      late: late?.value ?? null,
      complete,
      left: late?.accuracy.find(({ kind }) => kind === 'censored')?.units_inside ?? null,
      scrapped: losses.get(id)?.value ?? 0,
    });
  }
  for (const state of ['late', 'open'] as const) by[state].sort((a, b) => b.late! - a.late!);
  const share = (metric: string, of: ReadonlyMap<string, { readonly value?: number | null }>): Share | null => {
    const all = overAll(result, metric);
    return all === null ? null : { share: all, kept: [...of.values()].filter(({ value }) => value === 1).length };
  };
  return {
    by,
    due: onTime.size,
    onTime: share('order_on_time()', onTime),
    inFull: share('order_on_time_in_full()', inFull),
  };
}

/** What a sum of fractions of a second leaves: from here on the last part is gone in the recording too. */
const SAME = 1e-7;

/** Where a click on an order leads, in seconds of the run: to when it was complete; `null` if it was not. */
export const momentOf = ({ complete }: Order): number | null => (complete === null ? null : complete + SAME);

/** How late an order was, or how early. */
export function latenessOf(words: Words, { state, late }: Order): string {
  if (late === null) return '';
  if (state === 'on_time' && late === 0) return words.orders.justOnTime;
  const time = amount(words, 's', Math.abs(late), null);
  if (state === 'open') return words.orders.lateSoFar(time);
  return state === 'late' ? words.orders.lateBy(time) : words.orders.earlyBy(time);
}

const yearOf = (local: number): number => new Date(local * 1000).getUTCFullYear();

/** When an order was due and when it was complete, or what is left of it. A year is named if it is not that of the start. */
export function datesOf(words: Words, offsets: readonly Offset[], order: Order): string {
  const say = words.orders;
  const year = yearOf(localAt(offsets, 0) ?? 0);
  const [date = '', time] = order.due.split('T');
  const due = Date.parse(`${date}T00:00:00Z`) / 1000;
  const parts = [say.due(`${day(due, words, yearOf(due) !== year)}${time === undefined ? '' : `, ${time}`}`)];
  const { complete, left, scrapped } = order;
  if (complete !== null) {
    const other = yearOf(localAt(offsets, complete) ?? 0) !== year;
    parts.push(say.complete(moment(complete, offsets, words, other)));
  } else if (left !== null) parts.push(left === 0 ? say.nothingLeft : say.left(left));
  if (scrapped > 0 && left !== 0) parts.push(say.scrapped(scrapped));
  return parts.join(' · ');
}
