// What to change first: the answer of `taktsim explain`, about the run on the page (ADR-0071 §7).
import { amount } from './amount.ts';
import { withDrawn } from './icons.ts';
import type { Model, Part } from './model.ts';
import type { Words } from './words.ts';

/** How many of the changes are marked in the line and listed beside it: more only if more are leading. */
const MARKED = 3;
const MOST = 10;

type Labels = Readonly<Record<string, string>>;

export interface Accuracy {
  readonly interval?: { readonly half_width: number };
}

/** A value of the run that was explained. */
interface Evidence {
  readonly metric: string;
  readonly labels: Labels;
  readonly unit: string;
  readonly value?: number;
  readonly accuracy: readonly Accuracy[];
}

export interface Change {
  readonly component: string;
  readonly what: string;
  /** Which kind of stop. */
  readonly of?: string;
  readonly values: readonly { readonly from: string; readonly to: string }[];
  readonly gain?: { readonly value?: number; readonly accuracy: readonly Accuracy[]; readonly verdict: string };
  readonly standing: string;
  readonly evidence: readonly Evidence[];
}

/** What the page reads of `taktsim-explain/1`. */
export interface Explained {
  readonly metric: string;
  readonly labels: Labels;
  readonly unit: string;
  readonly better: string;
  readonly replications: number;
  readonly answer: string;
  readonly changes: readonly Change[];
}

/** What was found of each run: what to change first, as `taktsim explain` showed it, how well it fits measured data, or what each stop of a day cost. */
export class Answers<T extends object> {
  readonly #known = new WeakMap<object, T>();

  /** Keeps what was found of a run, null if nothing was; false if that changes nothing. */
  tell(run: object, answer: T | null): boolean {
    if (answer === null) return this.#known.delete(run);
    this.#known.set(run, answer);
    return true;
  }

  of(run: object): T | null {
    return this.#known.get(run) ?? null;
  }
}

/** A change with its place among all that were tried, which is its number in the printed answer. */
export interface Placed {
  readonly place: number;
  readonly change: Change;
}

/** The changes to show: those that may be the best, then others that are shown to gain; none if nothing helps. */
export function firstChanges({ answer, better, changes, replications }: Explained): readonly Placed[] {
  const placed = changes.map((change, i) => ({ place: i + 1, change }));
  if (answer === 'not_judged' && replications > 1) {
    // They gain the same in every run: nothing says how sure that is, yet nothing else is known to help.
    const good = (value = 0): boolean => (better === 'lower' ? value < 0 : value > 0);
    const gains = placed.filter(({ change: { gain } }) => gain?.verdict === 'not_judged' && good(gain.value));
    return gains.slice(0, MARKED);
  }
  if (answer !== 'one' && answer !== 'several') return [];
  const leading = placed.filter(({ change }) => change.standing === 'leading');
  const others = placed.filter(({ change }) => change.standing !== 'leading' && change.gain?.verdict === 'better');
  return [...leading.slice(0, MOST), ...others.slice(0, Math.max(0, MARKED - leading.length))];
}

/**
 * A mark at a component: the place of its first change as a number, `leads` if no change is better than that; or the
 * sign of a verdict, lit if a value does not match.
 */
export interface Mark {
  readonly place: number | string;
  readonly leads: boolean;
}

export function marksOf(explained: Explained | null): ReadonlyMap<string, Mark> {
  const marks = new Map<string, Mark>();
  if (explained === null) return marks;
  for (const { place, change } of firstChanges(explained))
    if (!marks.has(change.component)) marks.set(change.component, { place, leads: change.standing === 'leading' });
  return marks;
}

/** The mark as the page shows it: a step with a number or a sign, lit if it leads. */
export function badge(words: Words, { place, leads }: Mark): HTMLElement {
  const made = document.createElement('i');
  made.className = leads ? 'rank leads' : 'rank';
  made.append(...withDrawn(String(place), words.fit.verdicts.differs));
  return made;
}

/** What the answer says in one sentence. */
export function sentenceOf(words: Words, explained: Explained): string {
  const { answer, changes, replications } = explained;
  const say = words.first;
  if (answer === 'one') return say.one;
  if (answer === 'several') return say.several(changes.filter(({ standing }) => standing === 'leading').length);
  if (answer === 'none') return say.none;
  if (replications === 1) return say.oneRun;
  return firstChanges(explained).length > 0 ? say.sameGain : say.notJudged;
}

/** The half-width of an interval that was found, if any. */
export const halfOf = (accuracy: readonly Accuracy[]): number | null =>
  accuracy.map(({ interval }) => interval?.half_width ?? 0).find((half) => half > 0) ?? null;

/** What a change gains, with its sign and what is to be known of it. */
export function gainOf(words: Words, { unit }: Explained, { gain, standing }: Change): string {
  if (standing === 'failed') return words.first.failed;
  if (gain?.value === undefined) return words.first.noValue;
  if (gain.verdict === 'no_significant_difference' && gain.value === 0) return words.first.noDifference;
  const text = `${gain.value > 0 ? '+' : ''}${amount(words, unit, gain.value, halfOf(gain.accuracy))}`;
  if (gain.verdict === 'better') return text;
  if (gain.verdict === 'worse') return words.first.worse(text);
  return gain.verdict === 'not_judged' ? words.first.unjudged(text) : words.first.mayBeChance(text);
}

/** A value that is one number, without the unit of parts. */
const plain = (value: string): string | null => (/^[[{]/.test(value) ? null : value.replace(/ parts$/, ''));

/** What is changed, such as `Cycle time: from 55s to 49.5s`, or a tenth less of times that vary. */
export function changeOf(words: Words, model: Model, { component, what, of, values }: Change): string {
  const say = words.first;
  // Of a station `capacity` is how many units it works on at once.
  const isPlaces = what === 'capacity' && model.byId.get(component)?.type === 'Buffer';
  const own: Readonly<Record<string, string>> = { stops: say.stops, takt: words.takt };
  const name = isPlaces ? say.places : (own[what] ?? words.parameters[what] ?? what);
  const [value] = values;
  const [from, to] = [plain(value?.from ?? '{'), plain(value?.to ?? '{')];
  const step = values.length === 1 && from !== null && to !== null ? say.fromTo(from, to) : say.tenthLess;
  return `${name}${of === undefined ? '' : ` (${of})`}: ${step}`;
}

const nameOf = (metric: string): readonly [kind: string, place: string] => {
  const open = metric.indexOf('(');
  return open < 0 ? [metric, ''] : [metric.slice(0, open), metric.slice(open + 1, -1)];
};

/** The value that is to get better, such as `For more parts per hour (done)`. */
export function goalOf(words: Words, { metric, labels, better }: Explained): string {
  const [kind, place] = nameOf(metric);
  const name = words.first.metrics[kind];
  const rest = Object.entries(labels)
    .filter(([key, value]) => key !== 'resource' && value !== 'mean')
    .map(([, value]) => value);
  const of = [...(name === undefined ? [] : [place]), ...rest].filter((one) => one !== '').join(', ');
  return words.first.goal(better === 'higher', `${name ?? metric}${of === '' ? '' : ` (${of})`}`);
}

/** What a component does in a state, in the words of its panel. */
function stateOf(words: Words, part: Part | undefined, state: string): string {
  const names: Readonly<Record<string, string>> =
    part === undefined || part.type === 'Line'
      ? words.line
      : part.people > 0
        ? words.peopleShare
        : part.pieces > 0
          ? words.pieceShare
          : words.station;
  return names[state] ?? state;
}

/** What the run shows of a component, over all its runs: each value once, with what it is. */
export function evidenceOf(words: Words, model: Model, changes: readonly Change[]): [string, string][] {
  const rows = new Map<string, [string, string]>();
  for (const { component, evidence } of changes)
    for (const { metric, labels, unit, value, accuracy } of evidence) {
      if (value === undefined) continue;
      const [kind, place] = nameOf(metric);
      const label = labels['state'] ?? labels['outcome'] ?? '';
      const said = words.first.evidence;
      const what =
        kind === 'state_shares' ? stateOf(words, model.byId.get(place), label) : (said[kind] ?? said[label] ?? metric);
      const stop = labels['stop'] ?? '';
      const name = `${place === component ? '' : `${place}: `}${what}${stop === '' ? '' : ` (${stop})`}`;
      rows.set(JSON.stringify([metric, labels]), [name, amount(words, unit, value, halfOf(accuracy))]);
    }
  return [...rows.values()];
}
