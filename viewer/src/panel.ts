// The panel beside the drawing: the line in words, or the station or Buffer that is selected.
import { amount } from './amount.ts';
import { lastStops } from './events.ts';
import type { Happening } from './events.ts';
import { badge, changeOf, evidenceOf, firstChanges, gainOf, goalOf, marksOf, sentenceOf } from './first.ts';
import type { Explained } from './first.ts';
import {
  allowedOf,
  answerOf,
  checksOf,
  fitNotes,
  gapOf,
  measuredOf,
  saidOf,
  signOf,
  simulatedOf,
  titleOf,
  whatOf,
} from './fit.ts';
import type { Check, Fit, FitPart } from './fit.ts';
import { clock, day, duration, parameter, parameters, percent, timeOfDay, who } from './format.ts';
import type { Row } from './format.ts';
import { makeSign, setSign, withDrawn } from './icons.ts';
import { isBuffer, isStation } from './layout.ts';
import { localAt } from './model.ts';
import type { Part } from './model.ts';
import { datesOf, latenessOf, momentOf } from './orders.ts';
import type { Order, Orders } from './orders.ts';
import { FACTORS, NO_KIND, ORDER_STATES } from './result.ts';
import {
  aboutOf,
  averageOf,
  cellOf,
  dateOf,
  factorsOf,
  headsOf,
  notesOf,
  placeOf,
  shown as shownAs,
} from './results.ts';
import type { Results } from './results.ts';
import { hourly, isMissed, PERSON_STATES, PIECE_STATES, STATION_STATES } from './run.ts';
import type { ComponentTrack, Recording, Tracks } from './run.ts';
import {
  aboutStop,
  allTogether,
  answerOfDay,
  costOf,
  dayNotes,
  hasCosts,
  fromBefore,
  ifWaiting,
  madeOn,
  markOf,
  momentOfStop,
  stopsOf,
  tick,
  titleOfDay,
  tooHigh,
  withoutStruck,
} from './stops.ts';
import type { Day, DayStop, Strike } from './stops.ts';
import { doingAt, lasted, sentence, taskName, whoWants } from './sentence.ts';
import {
  countInside,
  cycleProgress,
  delivered,
  eachInside,
  openCycle,
  peopleAt,
  peopleSoFar,
  piecesAt,
  piecesSoFar,
  scrapped,
  sharesSoFar,
  stateIndex,
  whereAre,
} from './tracks.ts';
import { waitAt } from './waits.ts';
import type { Words } from './words.ts';

export interface PanelActions {
  select(part: number): void;
  goTo(part: number): void;
  seek(time: number): void;
  wholeLine(): void;
  /** Whether a hand can move the component; whether one has, or with -1 any. */
  canMove(part: number): boolean;
  moved(part: number): boolean;
  /** Back to where the layout puts it by itself; with -1 everything. */
  putBack(part: number): void;
  /** Plays the day without some of its stops, or with them again; `false` if that is refused. */
  strike(change: Strike): Promise<boolean>;
}

/** What was found of the run beside it, each null if nobody asked for it. */
export interface Found {
  readonly explained: Explained | null;
  readonly fit: Fit | null;
  readonly day: Day | null;
}

type Child = Node | string;

/** What a stop can count towards the next one. */
const COUNTS = ['calendar_time', 'running_time', 'cycles'] as const;

/** So many people of a group, or pieces of equipment, are listed one by one. */
const LISTED = 24;
/** So many rows of a long list, such as the orders, are shown at first, and with each click on the button below them. */
const FIRST_ROWS = 10;
const MORE_ROWS = 100;
/** More than a high screen shows. */
const ROWS_AT_ONCE = 32;
/** Rows out of view that are brought up to date together, and the milliseconds to the next ones. */
const ROWS_AFTER = 8;
const AFTER = 20;

function element<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  name: string,
  ...children: Child[]
): HTMLElementTagNameMap[K] {
  const made = document.createElement(tag);
  if (name !== '') made.className = name;
  made.append(...children);
  return made;
}

/** Sets a text only when it changed, so that a selection or the focus in it stays. */
function put(node: HTMLElement, text: string): void {
  if (node.textContent !== text) node.textContent = text;
}

/** A list of names and values that keeps its rows while they stay the same in number. */
class Rows {
  readonly node = element('div', 'rows');
  readonly #title: HTMLElement;
  readonly #body = element('div', '');
  readonly #empty: string;

  constructor(title: string, empty = '') {
    this.#title = element('h2', '', title);
    this.#empty = empty;
    this.node.append(this.#title, this.#body);
  }

  set(rows: readonly Row[]): void {
    const shown: readonly Row[] = rows.length === 0 && this.#empty !== '' ? [[this.#empty, '']] : rows;
    this.node.hidden = shown.length === 0;
    while (this.#body.childElementCount > shown.length) this.#body.lastElementChild!.remove();
    while (this.#body.childElementCount < shown.length)
      this.#body.append(element('div', 'row', element('span', ''), element('span', '')));
    shown.forEach(([name, value, part], i) => {
      const row = this.#body.children[i]!;
      row.classList.toggle('part', part !== undefined);
      put(row.children[0] as HTMLElement, name);
      put(row.children[1] as HTMLElement, value);
    });
  }
}

interface View {
  readonly node: HTMLElement;
  update(tracks: Tracks | null, time: number): void;
  /** Shows the results, once the run has ended. */
  tell(results: Results): void;
}

/** Which lists a person has unfolded, and how many rows each shows, by its name. */
export type Folds = Map<string, { open: boolean; rows: number }>;

export class Panel {
  readonly #host: HTMLElement;
  readonly #recording: Recording;
  readonly #words: Words;
  readonly #actions: PanelActions;
  readonly #explained: Explained | null;
  readonly #fit: Fit | null;
  readonly #day: Day | null;
  readonly #line: View;
  /** In the whole line: empty until the run has ended. */
  readonly #orders = element('div', 'lists orders');
  #results: Results | null = null;
  readonly folds: Folds;
  #view: View;

  constructor(
    host: HTMLElement,
    recording: Recording,
    words: Words,
    actions: PanelActions,
    { explained, fit, day }: Found,
    folds: Folds = new Map(),
  ) {
    this.folds = folds;
    this.#explained = explained;
    this.#fit = fit;
    this.#day = day;
    this.#host = host;
    this.#recording = recording;
    this.#words = words;
    this.#actions = actions;
    this.#line = this.#whole();
    this.#view = this.#line;
    this.#put();
  }

  /** Shows one component, or with -1 the whole line. */
  show(part: number): void {
    const chosen = this.#recording.model.parts[part];
    // The whole line is made once: it can have hundreds of rows.
    this.#view = chosen === undefined ? this.#line : this.#one(chosen);
    if (this.#view !== this.#line && this.#results !== null) this.#view.tell(this.#results);
    this.#put();
  }

  /** Puts the view on the page. The mark of a stop that has the focus keeps it: the day is played anew with each of them. */
  #put(): void {
    const had = document.activeElement;
    const stop = had instanceof HTMLElement ? had.dataset['stop'] : undefined;
    this.#host.replaceChildren(this.#view.node);
    if (had === null || stop === undefined) return;
    // The button that puts all back names the first of them, for when it is gone: until then each keeps its own.
    const marked = (tag: string): HTMLElement | null => this.#host.querySelector(`${tag}[data-stop='${stop}']`);
    (marked(had.tagName) ?? marked('input'))?.focus();
  }

  update(tracks: Tracks | null, time: number): void {
    this.#view.update(tracks, time);
  }

  #whole(): View {
    const words = this.#words;
    const { parts } = this.#recording.model;
    const place = this.#place(-1);
    const total = element('b', '');
    const rate = element('small', '');
    const inside = element('b', '');
    const down = element('b', '');
    this.#orders.hidden = true;
    const list = element('ul', '');
    const crews = element('ul', '');
    const groups = parts.filter((part) => part.people > 0);
    const gears = element('ul', '');
    const equipment = parts.filter((part) => part.pieces > 0);
    const stations = [...parts.filter(isStation), ...groups, ...equipment];
    const sinks = parts.filter((part) => part.type === 'Sink');
    let last: { tracks: Tracks; time: number } | null = null;
    /** What brings a row up to date, by its element. */
    const rows = new Map<Element, () => void>();
    const add = (part: Part): void => {
      const sign = makeSign();
      const share = element('span', 'share');
      const state = element('em', '');
      const button = element('button', 'station', sign, element('b', '', part.id), share, state);
      button.addEventListener('click', () => {
        this.#actions.select(part.index);
      });
      button.addEventListener('dblclick', () => {
        this.#actions.goTo(part.index);
      });
      const row = element('li', '', button);
      rows.set(row, () => {
        if (last === null) return;
        const { tracks, time } = last;
        const track = tracks.components[part.index]!;
        const now = doingAt(words, part, tracks, time);
        if (now === null) return;
        setSign(sign, now.sign);
        button.classList.toggle('down', now.sign === 'down');
        put(state, now.quiet ? now.words : words.since(now.words, lasted(words, now, time)));
        if (track.station !== null) put(share, words.working(percent(sharesSoFar(tracks, track, time).busy)));
      });
      (part.people > 0 ? crews : part.pieces > 0 ? gears : list).append(row);
      observer.observe(row);
    };
    // The rows in view, and those near it, are always up to date. The others follow a few at a time, for a search in the
    // page or a screen reader.
    const inView = new Set<Element>();
    const observer = new IntersectionObserver(
      (changes) => {
        for (const { target, isIntersecting } of changes)
          if (isIntersecting) {
            inView.add(target);
            rows.get(target)!();
          } else inView.delete(target);
      },
      { root: this.#host, rootMargin: '400px' },
    );
    // A line of hundreds of stations gets its rows bit by bit: the page answers meanwhile.
    const fill = (): void => {
      for (const part of stations.slice(rows.size, rows.size + ROWS_AT_ONCE)) add(part);
      if (rows.size < stations.length) setTimeout(fill);
      else followAll();
    };
    let next = 0;
    let left = 0;
    const follow = (): void => {
      const all = [...rows.values()];
      for (let i = 0; i < ROWS_AFTER && left > 0; i++, left--) all[next++ % all.length]!();
      if (left > 0) setTimeout(follow, AFTER);
    };
    const followAll = (): void => {
      if (left === 0) setTimeout(follow, AFTER);
      left = stations.length;
    };
    fill();
    const results = element('div', 'lists results');
    results.hidden = true;
    const note = element('p', 'note', words.noErrorBar);
    note.hidden = this.#day !== null;
    const since = element('small', '', this.#day === null ? words.delivered : words.stops.delivered);
    const big = element('div', 'big', total, since, rate);
    const two = element(
      'div',
      'two',
      element('div', '', inside, words.onTheLine),
      element('div', '', down, words.brokenDown),
    );
    const node = element(
      'div',
      'view',
      ...this.#first(),
      ...this.#fitted(null),
      ...this.#stopsOfDay(),
      big,
      two,
      this.#orders,
      results,
      element('div', '', element('h2', '', words.stations), list),
      ...(groups.length > 0 ? [element('div', '', element('h2', '', words.people), crews)] : []),
      ...(equipment.length > 0 ? [element('div', '', element('h2', '', words.equipment), gears)] : []),
      place.node,
      note,
    );
    const tell = (told: Results): void => {
      results.replaceChildren(...this.#ofLine(told));
      results.hidden = false;
      // The results say it beside them.
      note.hidden = true;
    };
    const update = (tracks: Tracks | null, time: number): void => {
      place.update();
      big.hidden = two.hidden = isMissed(this.#recording);
      if (tracks === null) return;
      const count = sinks.reduce((sum, part) => sum + delivered(tracks.components[part.index]!, time), 0);
      put(total, String(count));
      const perHour = hourly(count, this.#recording, time);
      put(rate, perHour === null ? '' : words.perHour(words.number(perHour, 1)));
      let units = 0;
      let broken = 0;
      for (const part of parts) {
        const track = tracks.components[part.index]!;
        if (part.type !== 'Sink' && part.type !== 'Source') units += countInside(track, time);
        if (track.station !== null && track.station.state[stateIndex(track.station, time)] === 'down') broken++;
      }
      put(inside, String(units));
      put(down, String(broken));
      last = { tracks, time };
      for (const row of inView) rows.get(row)!();
      followAll();
    };
    return { node, update, tell };
  }

  /** The run has ended: shows its results, in the whole line and in what is selected. */
  tellResults(results: Results): void {
    this.#results = results;
    this.#line.tell(results);
    if (this.#view !== this.#line) this.#view.tell(results);
  }

  /** The run has ended: shows its orders, each complete one a click from that moment. */
  tellOrders({ by, due, onTime, inFull }: Orders): void {
    const say = this.#words.orders;
    const shares = new Rows(say.title);
    const rows = [
      [say.onTime, onTime],
      [say.inFull, inFull],
    ] as const;
    shares.set(
      rows.flatMap(([name, kept]) =>
        kept === null ? [] : [[name, say.ofDue(kept.kept, due, amount(this.#words, 'share', kept.share, null))]],
      ),
    );
    shares.node.hidden = false;
    this.#orders.replaceChildren(
      shares.node,
      ...(due === 0 ? [element('p', '', say.noneDue)] : []),
      ...ORDER_STATES.filter((state) => by[state].length > 0).map((state) => {
        const title = say.states[state](by[state].length);
        return this.#fold(state, title, state === 'late' || state === 'open', by[state], (order) => this.#order(order));
      }),
      element('p', 'note', say.wholeRun),
    );
    this.#orders.hidden = false;
  }

  #order(order: Order): HTMLElement {
    const time = momentOf(order);
    const row = element(
      time === null ? 'div' : 'button',
      'entry',
      element('b', '', order.id),
      element('span', '', latenessOf(this.#words, order)),
      element('em', '', datesOf(this.#words, this.#recording.model.local, order)),
    );
    if (time !== null)
      row.addEventListener('click', () => {
        this.#actions.seek(time);
      });
    return row;
  }

  /** What the run says of the whole line: the time to each Sink, the OEE of each station, and a row per shift. */
  #ofLine(results: Results): HTMLElement[] {
    const words = this.#words;
    const say = words.results;
    const { model } = this.#recording;
    const times = new Rows(say.title);
    const sinks = [...results.leadTimes.values()];
    times.set(
      sinks.map(({ sink, average }) => [sinks.length > 1 ? say.timeTo(sink) : say.time, shownAs(words, 's', average)]),
    );
    times.node.hidden = false;
    const stations = this.#fold('oee', say.stations, true, [...results.oee.values()], (oee) => {
      const row = element(
        'button',
        'entry',
        element('b', '', oee.station),
        element('span', '', shownAs(words, 'share', oee.oee)),
        element('em', '', factorsOf(words, oee)),
      );
      row.addEventListener('click', () => {
        this.#actions.select(model.byId.get(oee.station)!.index);
      });
      return row;
    });
    const heads = headsOf(words, model, results.columns);
    const calendars = [...results.shifts].map(([calendar, shifts]) =>
      this.#fold(`shifts of ${calendar}`, say.shifts(calendar), true, shifts, (shift) => {
        const row = element(
          'div',
          'entry',
          element('b', '', shift.shift),
          element('span', '', dateOf(words, model, shift)),
        );
        row.append(
          ...heads.map((head, i) =>
            element(
              'div',
              'row',
              element('span', '', head),
              element('span', '', cellOf(words, results.columns[i]!, shift.cells[i]!)),
            ),
          ),
        );
        return row;
      }),
    );
    return [times.node, ...(results.oee.size > 0 ? [stations] : []), ...calendars, ...this.#notes(results)];
  }

  #notes(results: Results, only?: string): HTMLElement[] {
    const notes = [aboutOf(this.#words, results), ...notesOf(this.#words, results, only)];
    return notes.map((text) => element('p', 'note', text));
  }

  /** What the run says of one component; nothing of one that it has no such results of. */
  #ofOne(part: Part, results: Results): HTMLElement[] {
    const words = this.#words;
    const say = words.results;
    const found: HTMLElement[] = [];
    const oee = results.oee.get(part.id);
    const losses = results.losses.get(part.id);
    const time = results.leadTimes.get(part.id);
    if (oee !== undefined || time !== undefined) {
      const rows = new Rows(say.title);
      if (time !== undefined) rows.set([[say.time, shownAs(words, 's', time.average)]]);
      if (oee !== undefined)
        rows.set([
          ['OEE', shownAs(words, 'share', oee.oee)],
          ...FACTORS.map((factor): Row => [say.factors[factor], shownAs(words, 'share', oee.factors[factor]), 'part']),
        ]);
      found.push(rows.node);
    }
    if (losses !== undefined) {
      const rows = new Rows(part.type === 'Line' ? say.lineStops : say.stops);
      rows.set(
        losses.flatMap((loss): Row[] => [
          [loss.name === NO_KIND ? say.noKind : (loss.name ?? say.all), shownAs(words, 'share', loss.share)],
          ...(loss.count === undefined ? [] : [[say.count, shownAs(words, 'stops', loss.count), 'part'] as const]),
          ...(loss.average === undefined ? [] : [[say.average, averageOf(words, loss), 'part'] as const]),
        ]),
      );
      found.push(rows.node);
    }
    return found.length === 0 ? [] : [...found, ...this.#notes(results, part.id)];
  }

  /** A list that can be folded up, with a button for more of its rows: there can be 65,535 orders. */
  #fold<T>(
    name: string,
    title: string,
    open: boolean,
    all: readonly T[],
    rowOf: (one: T) => HTMLElement,
  ): HTMLDetailsElement {
    const kept = this.folds.get(name) ?? { open, rows: FIRST_ROWS };
    this.folds.set(name, kept);
    const list = element('ul', '');
    const more = element('button', '');
    const fill = (): void => {
      for (const one of all.slice(list.childElementCount, kept.rows)) list.append(element('li', '', rowOf(one)));
      const rest = all.length - list.childElementCount;
      more.hidden = rest === 0;
      more.textContent = this.#words.more(Math.min(rest, MORE_ROWS));
    };
    more.addEventListener('click', () => {
      const from = list.childElementCount;
      kept.rows = from + MORE_ROWS;
      fill();
      if (!more.hidden) return;
      // The button goes with the last of them, and the focus to the first of the new ones, also if it is no button.
      const first = list.children[from]!.firstElementChild as HTMLElement;
      if (first.localName !== 'button') first.tabIndex = -1;
      first.focus();
    });
    fill();
    const group = element('details', '', element('summary', '', title), list, more);
    group.open = kept.open;
    group.addEventListener('toggle', () => {
      kept.open = group.open;
    });
    return group;
  }

  /** What to change first in the line: each a click from its station and from what the run shows of it. */
  #first(): HTMLElement[] {
    const explained = this.#explained;
    if (explained === null) return [];
    const words = this.#words;
    const { model } = this.#recording;
    const rows = firstChanges(explained).map(({ place, change }) => {
      const button = element(
        'button',
        'station',
        badge(words, { place, leads: change.standing === 'leading' }),
        element('b', '', change.component),
        element('span', 'share', gainOf(words, explained, change)),
        element('em', '', changeOf(words, model, change)),
      );
      button.addEventListener('click', () => {
        const part = model.byId.get(change.component)!.index;
        this.#actions.select(part);
        this.#actions.goTo(part);
      });
      return element('li', '', button);
    });
    return [
      element(
        'div',
        'first',
        element('h2', '', words.first.title),
        element('p', 'note', goalOf(words, explained)),
        element('ul', '', ...rows),
        element('p', '', sentenceOf(words, explained)),
        element('p', 'note', words.first.step(explained.replications)),
      ),
    ];
  }

  /** What was tried at a component, what that gains, and what the runs show of it. */
  #tried(part: Part): HTMLElement[] {
    const explained = this.#explained;
    const changes = explained?.changes.filter(({ component }) => component === part.id) ?? [];
    if (explained === null || changes.length === 0) return [];
    const words = this.#words;
    const { model } = this.#recording;
    const tried = new Rows(words.first.triedHere);
    tried.set(changes.map((change) => [changeOf(words, model, change), gainOf(words, explained, change)]));
    const mark = marksOf(explained).get(part.id);
    if (mark !== undefined) tried.node.querySelector('h2')!.prepend(badge(words, mark));
    tried.node.append(element('p', 'note', goalOf(words, explained)));
    const shows = new Rows(words.first.shows(explained.replications));
    shows.set(evidenceOf(words, model, changes));
    return [tried.node, shows.node];
  }

  /** How well the line, or one component, fits what was measured: each value with its gap and what is said of it. */
  #fitted(part: Part | null): HTMLElement[] {
    const fit = this.#fit;
    if (fit === null) return [];
    const words = this.#words;
    const say = words.fit;
    const title = element('h2', '', say.title);
    const note = (text: string): HTMLElement => element('p', 'note', ...withDrawn(text, say.verdicts.differs));
    if (fit.other_line === true) return [element('div', 'lists fit', title, element('p', '', say.otherLine))];
    const parts = (fit.parts ?? []).map((one) => ({ one, checks: checksOf(one, part?.id) }));
    const any = parts.some(({ checks }) => checks.length > 0);
    const answer = part === null ? answerOf(words, fit) : any ? null : say.nothingHere(part.id);
    const lists = parts
      .filter(({ checks }) => checks.length > 0)
      .map(({ one, checks }) => {
        // What a fit was made from proves little: that list is folded up at first.
        const name = `fit ${one.which}${part === null ? '' : ' of one'}`;
        return this.#fold(name, titleOf(words, one, checks), one.which !== 'fitted', checks, (check) =>
          part === null && this.#recording.model.byId.has(placeOf(check.metric))
            ? this.#checkOfLine(one, check)
            : this.#check(one, check),
        );
      });
    return [
      element(
        'div',
        'lists fit',
        title,
        ...(answer === null ? [] : [element('p', '', answer)]),
        ...lists,
        ...fitNotes(words, fit, part?.id).map(note),
      ),
    ];
  }

  /** A value of the component beside it, in full. */
  #check(part: FitPart, check: Check): HTMLElement {
    const words = this.#words;
    const say = words.fit;
    const rows = [
      [say.simulated, simulatedOf(words, check)],
      [say.measured, measuredOf(words, check)],
      [say.gap, gapOf(words, check)],
      [say.allowed, allowedOf(words, check)],
    ] as const;
    return element(
      'div',
      'entry',
      element('b', '', whatOf(words, this.#recording.model, part, check)),
      badge(words, signOf(check)),
      element('em', '', saidOf(words, check)),
      ...rows.map(([name, value]) => element('div', 'row', element('span', '', name), element('span', '', value))),
    );
  }

  /** A value in the list of the line, a click from its component. */
  #checkOfLine(part: FitPart, check: Check): HTMLElement {
    const words = this.#words;
    const { model } = this.#recording;
    const id = placeOf(check.metric);
    const button = element(
      'button',
      'entry',
      element('b', '', `${id}: ${whatOf(words, model, part, check)}`),
      badge(words, signOf(check)),
      element('em', '', words.fit.both(simulatedOf(words, check), measuredOf(words, check))),
      element('em', '', saidOf(words, check)),
    );
    button.addEventListener('click', () => {
      const { index } = model.byId.get(id)!;
      this.#actions.select(index);
      this.#actions.goTo(index);
    });
    return button;
  }

  /** What each stop of the day cost, each with a way to strike it out. */
  #stopsOfDay(): HTMLElement[] {
    const day = this.#day;
    if (day === null) return [];
    const words = this.#words;
    const say = words.stops;
    const all = allTogether(words, day);
    const earlier = fromBefore(words, day);
    const refused = this.#refused();
    const back = element('button', '', say.putAllBack);
    // It goes once all are back: then the focus is on the first of them.
    back.dataset['stop'] = String(day.struck[0]);
    back.addEventListener('click', () => {
      this.#strike({ out: [], back: day.struck }, refused);
    });
    const stops = stopsOf(day);
    return [
      element(
        'div',
        'lists costs',
        element('h2', '', titleOfDay(words, day)),
        element('p', '', madeOn(words, day)),
        element('p', '', answerOfDay(words, day)),
        ...(stops.length + earlier.length === 0 ? [element('p', '', say.none)] : []),
        ...earlier.map((text) => element('p', '', text)),
        ...(hasCosts(day) && stops.length > 0 ? [element('p', 'note', say.howTo)] : []),
        ...this.#struck(day),
        refused,
        ...(day.struck.length > 1 ? [back] : []),
        ...(stops.length === 0
          ? []
          : [
              this.#fold('stops of the day', say.list(stops.length, hasCosts(day)), true, stops, (stop) =>
                this.#stop(day, stop, refused),
              ),
            ]),
        ...(all === null ? [] : [element('p', '', all)]),
        ...dayNotes(words, day).map((text) => element('p', 'note', text)),
      ),
    ];
  }

  /** The stops of the day at one station. */
  #stopsHere(part: Part): HTMLElement[] {
    const day = this.#day;
    if (day === null) return [];
    const words = this.#words;
    const stops = stopsOf(day, part.id);
    const earlier = fromBefore(words, day, part.id);
    if (stops.length + earlier.length === 0) return [];
    const refused = this.#refused();
    return [
      element(
        'div',
        'lists costs',
        element('h2', '', titleOfDay(words, day)),
        ...earlier.map((text) => element('p', '', text)),
        ...this.#struck(day),
        refused,
        element('ul', '', ...stops.map((stop) => element('li', '', this.#stop(day, stop, refused)))),
        ...tooHigh(words, day, stops).map((text) => element('p', 'note', text)),
      ),
    ];
  }

  /** What the day makes without the stops that are struck out. */
  #struck(day: Day): HTMLElement[] {
    const text = withoutStruck(this.#words, day);
    return text === null ? [] : [element('p', 'struck', text)];
  }

  /** Where it is said that the program does not take a change. */
  #refused(): HTMLElement {
    const line = element('p', 'struck');
    line.setAttribute('role', 'alert');
    line.hidden = true;
    return line;
  }

  /** Asks for the day so; `back` is done where the program refuses it. */
  #strike(change: Strike, refused: HTMLElement, back?: () => void): void {
    refused.hidden = true;
    void this.#actions.strike(change).then((taken) => {
      if (taken) return;
      back?.();
      refused.hidden = false;
      refused.textContent = this.#words.stops.refused;
    });
  }

  /** A stop, a click from its station at the moment it began, and its mark that the day has it. */
  #stop(day: Day, stop: DayStop, refused: HTMLElement): HTMLElement {
    const words = this.#words;
    const part = this.#recording.model.byId.get(stop.station);
    const waiting = ifWaiting(words, stop);
    const row = element(
      'button',
      'station',
      badge(words, markOf(day, stop)),
      element('b', '', stop.station),
      ...(hasCosts(day) ? [element('span', 'share', costOf(words, stop))] : []),
      element('em', '', aboutStop(words, day, stop)),
      ...(waiting === null ? [] : [element('em', '', waiting)]),
    );
    row.addEventListener('click', () => {
      if (part !== undefined) {
        this.#actions.select(part.index);
        this.#actions.goTo(part.index);
      }
      this.#actions.seek(momentOfStop(day, stop));
    });
    const isOut = day.struck.includes(stop.number);
    const both = element('div', isOut ? 'stop out' : 'stop', row);
    if (hasCosts(day)) {
      const has = element('input', '');
      has.type = 'checkbox';
      has.checked = !isOut;
      has.dataset['stop'] = String(stop.number);
      has.setAttribute('aria-label', words.stops.has(stop.number));
      has.addEventListener('change', () => {
        this.#strike(tick(stop, has.checked), refused, () => {
          has.checked = !isOut;
        });
      });
      both.prepend(element('label', '', has));
    }
    return both;
  }

  #one(part: Part): View {
    const words = this.#words;
    const { model } = this.#recording;
    const sign = makeSign();
    const why = element('p', 'why');
    const big = element('div', 'big');
    const inside = new Rows(part.leaves === null ? words.byArrival : words.nextToLeave, words.nothingInside);
    const priority = part.document.type === 'Buffer' && part.document.discipline === 'priority';
    if (priority) inside.node.append(element('p', 'note', words.byPriority));
    const makes = part.type === 'Assembly' && part.makes >= 0 ? model.materials[part.makes]! : '';
    const trays = new Rows(words.needs(makes));
    const front = new Rows(words.waitingInFront);
    const shares = element('div', 'shares');
    const names = part.line < 0 ? words.station : { ...words.station, ...words.onLine };
    const isGroup = part.people > 0;
    const isGear = part.pieces > 0;
    const bars = new Map<string, { row: HTMLElement; bar: HTMLElement; value: HTMLElement }>();
    const addBar = (state: string, name: string): void => {
      const bar = element('i', `bar ${state}`);
      const value = element('span', '');
      const row = element('div', 'row', element('span', '', name), bar, value);
      shares.append(row);
      bars.set(state, { row, bar, value });
    };
    if (isGroup) for (const state of PERSON_STATES) addBar(state, words.peopleShare[state]);
    else if (isGear) for (const state of PIECE_STATES) addBar(state, words.pieceShare[state]);
    else for (const state of STATION_STATES) addBar(state, names[state]);
    const people = new Rows(isGroup ? words.people : words.peopleHere);
    const crews = model.parts.filter((other) => other.people > 0);
    const pieces = new Rows(isGear ? words.equipment : words.equipmentHere);
    const gears = isGear ? [part] : model.parts.filter((other) => other.pieces > 0);
    const wanting = new Rows(words.wantIt);
    const given = new Rows(words.fromTheModel);
    given.set(this.#parameters(part));
    const kinds = new Rows(words.kindsOfStop);
    kinds.node.classList.add('told');
    kinds.set(this.#stops(part));
    const back = element('button', '', words.wholeLine);
    back.addEventListener('click', () => {
      this.#actions.wholeLine();
    });
    const spent = isGroup ? words.peopleShares : isGear ? words.pieceShares : words.timeSoFar;
    const time = element('div', '', element('h2', '', spent), shares);
    const lately = element('div', '');
    let told = '';
    const results = element('div', 'lists results');
    results.hidden = true;
    const note = element('p', 'note', words.noErrorBar);
    note.hidden = this.#day !== null;
    const place = this.#place(part.index);
    const head = element('div', 'head', element('b', '', sign, part.id), back);
    const node = element(
      'div',
      'view',
      head,
      big,
      why,
      ...this.#tried(part),
      ...this.#fitted(part),
      ...this.#stopsHere(part),
      people.node,
      pieces.node,
      wanting.node,
      trays.node,
      front.node,
      inside.node,
      given.node,
      kinds.node,
      time,
      results,
      lately,
      place.node,
      note,
    );
    const before = model.flows
      .filter((flow) => flow.to === part.index && !flow.rework && isBuffer(model.parts[flow.from]!))
      .map((flow) => model.parts[flow.from]!);

    const update = (tracks: Tracks | null, at: number): void => {
      place.update();
      if (isMissed(this.#recording))
        for (const moment of [people, pieces, wanting, trays, front, inside, { node: time }]) moment.node.hidden = true;
      if (tracks === null) return;
      const track = tracks.components[part.index]!;
      const now = doingAt(words, part, tracks, at);
      setSign(sign, now?.sign ?? null);
      head.classList.toggle('down', now?.sign === 'down');
      big.hidden = !isBuffer(part) && part.type !== 'Sink' && part.type !== 'Inspection';
      if (isBuffer(part)) put(big, words.unitsOf(countInside(track, at), part.capacity));
      else if (part.type === 'Sink') put(big, `${String(delivered(track, at))} ${words.delivered}`);
      else if (part.type === 'Inspection') put(big, `${String(scrapped(track, at))} ${words.scrapped}`);
      put(why, this.#sentence(part, tracks, track, at));
      why.hidden = why.textContent === '';
      if (isBuffer(part)) {
        const visits: number[] = [];
        eachInside(track, at, (i) => visits.push(i));
        if (part.leaves === 'last') visits.reverse();
        inside.set(
          visits
            .slice(0, 20)
            .map((i) => [this.#unit(tracks, track.visits.unit[i]!), duration(at - track.visits.arrived[i]!)]),
        );
      } else inside.set([]);
      inside.node.hidden = !isBuffer(part);
      trays.set(makes === '' ? [] : this.#trays(tracks, track, part, at));
      front.set(
        before.map((buffer) => [
          buffer.id,
          words.unitsOf(countInside(tracks.components[buffer.index]!, at), buffer.capacity),
        ]),
      );
      people.set(isGroup ? this.#crew(part, tracks, at) : this.#here(part, crews, tracks, at));
      pieces.set(this.#pieces(part, gears, tracks, at));
      wanting.set(isGear ? this.#some(whoWants(words, model.parts, part, tracks, at)) : []);
      const happened = part.type === 'Source' ? [] : lastStops(track, at, 8, this.#recording.from);
      const key = happened.map((one) => String(one.time)).join();
      if (key !== told) {
        told = key;
        this.#tell(lately, part, tracks, happened);
      }
      time.hidden = (track.station === null && !isGroup && !isGear) || part.type === 'Source';
      if (!time.hidden) {
        const so: Readonly<Record<string, number>> =
          track.crew !== null
            ? peopleSoFar(tracks, track.crew, at)
            : track.gear !== null
              ? piecesSoFar(tracks, track.gear, at)
              : sharesSoFar(tracks, track, at);
        for (const [state, { row, bar, value }] of bars) {
          const share = so[state] ?? 0;
          row.hidden = share <= 0;
          bar.style.setProperty('--share', String(share));
          put(value, percent(share));
        }
      }
    };
    const tell = (told: Results): void => {
      const rows = this.#ofOne(part, told);
      results.replaceChildren(...rows);
      results.hidden = rows.length === 0;
      // The results say it beside them.
      note.hidden = rows.length > 0;
    };
    return { node, update, tell };
  }

  /** How to move a component, and the way back. */
  #place(part: number): { node: HTMLElement; update: () => void } {
    const button = element('button', '', part < 0 ? this.#words.putAllBack : this.#words.putBack);
    button.addEventListener('click', () => {
      this.#actions.putBack(part);
    });
    const hint = element('p', 'note', this.#words.howToMove);
    const update = (): void => {
      button.hidden = !this.#actions.moved(part);
      hint.hidden = !this.#actions.canMove(part);
    };
    update();
    return { node: element('div', 'place', hint, button), update };
  }

  /** The last stops and waits, each a click away. The one that has the focus keeps it. */
  #tell(host: HTMLElement, part: Part, tracks: Tracks, happened: readonly Happening[]): void {
    const focused = document.activeElement instanceof HTMLElement ? document.activeElement.dataset['time'] : undefined;
    host.replaceChildren();
    // On a Line the reason can have changed since. What began before the tracks do, and then waited for something that
    // cannot be read here, is left out rather than called by the wrong name.
    const reasonKnown = ({ time }: Happening): boolean =>
      part.line < 0 || time >= tracks.from || waitAt(tracks.components[part.index]!, tracks.from) === null;
    const known = happened.filter(reasonKnown);
    if (known.length === 0) return;
    host.append(element('h2', '', this.#words.stopsAndWaits));
    let before = '';
    for (const { time } of known) {
      const local = localAt(this.#recording.model.local, time);
      const today = local === null ? '' : day(local, this.#words);
      if (today !== before) host.append(element('p', 'day', today));
      before = today;
      // What began before the tracks do is told as they begin.
      const then = doingAt(this.#words, part, tracks, Math.max(time, tracks.from));
      const button = element(
        'button',
        'happened',
        element('time', '', local === null ? clock(time) : timeOfDay(local)),
        then?.brief ?? '',
      );
      button.dataset['time'] = String(time);
      button.addEventListener('click', () => {
        this.#actions.seek(time);
      });
      host.append(button);
      if (button.dataset['time'] === focused) button.focus();
    }
  }

  /** What the station does in words, and why it waits. */
  #sentence(part: Part, tracks: Tracks, track: ComponentTrack, time: number): string {
    const { parts } = this.#recording.model;
    const cycle = doingAt(this.#words, part, tracks, time)?.sign === 'busy' ? openCycle(track, time) : -1;
    if (cycle < 0) return sentence(this.#words, parts, part, tracks, time);
    return this.#words.workingOn(
      this.#unit(tracks, track.cycles.unit[cycle]!),
      percent(cycleProgress(tracks, track, cycle, time)),
    );
  }

  /** What a unit is called: its material, variant and order, as far as it has them. */
  #unit(tracks: Tracks, unit: number): string {
    const { names } = this.#recording;
    const { material, variant, orders } = tracks.units;
    const parts = [
      names.material[material[unit]! - 1] ?? this.#words.unit,
      this.#recording.model.variants && variant[unit]! > 0
        ? this.#words.variant(names.variant[variant[unit]! - 1] ?? String(variant[unit]!))
        : '',
      orders[unit]!.length > 0
        ? this.#words.order(orders[unit]!.map((order) => names.order[order - 1] ?? String(order)).join(', '))
        : '',
    ];
    return parts.filter((text) => text !== '').join(', ');
  }

  #trays(tracks: Tracks, track: ComponentTrack, part: Part, time: number): [string, string][] {
    const { materials, needs } = this.#recording.model;
    const have = new Map<number, number>();
    eachInside(track, time, (i) => {
      const material = tracks.units.material[track.visits.unit[i]!]! - 1;
      have.set(material, (have.get(material) ?? 0) + 1);
    });
    return (needs[part.makes] ?? []).map((need) => [
      materials[need.material] ?? '',
      this.#words.has(have.get(need.material) ?? 0, need.quantity),
    ]);
  }

  /** What each person of a group does. */
  #crew(part: Part, tracks: Tracks, time: number): [string, string][] {
    const { parts } = this.#recording.model;
    const { crew } = tracks.components[part.index]!;
    if (crew === null) return [];
    const people = peopleAt(crew, time).slice(0, LISTED);
    const rows = people.map(({ state, station, task, since }, i): [string, string] => {
      const at = parts[station];
      const does = this.#words.personDoes[state](at?.id ?? '', this.#task(at, task));
      return [String(i + 1), this.#words.since(does, duration(time - since))];
    });
    const more = crew.people.length - LISTED;
    return more > 0 ? [...rows, ['', this.#words.andMore(more)]] : rows;
  }

  /** Who is at a station or on the way there. */
  #here(part: Part, crews: readonly Part[], tracks: Tracks, time: number): [string, string][] {
    const rows = crews.flatMap((group) =>
      peopleAt(tracks.components[group.index]!.crew!, time).flatMap(({ state, station, task, since }, i) => {
        if (station !== part.index || (state !== 'busy' && state !== 'walking')) return [];
        const does = this.#words.here[state](this.#task(part, task));
        const row: [string, string] = [`${group.id} ${String(i + 1)}`, this.#words.since(does, duration(time - since))];
        return [row];
      }),
    );
    return this.#some(rows);
  }

  /** What each piece of equipment does; of others than `part` itself those that the units here have. */
  #pieces(part: Part, gears: readonly Part[], tracks: Tracks, time: number): [string, string][] {
    const { parts } = this.#recording.model;
    const now = gears.map((gear) => ({ gear, pieces: piecesAt(tracks.components[gear.index]!.gear!, time) }));
    const units = new Set(now.flatMap(({ pieces }) => pieces.flatMap(({ unit }) => (unit < 0 ? [] : [unit]))));
    const where = whereAre(tracks, units, time);
    const rows = now.flatMap(({ gear, pieces }) =>
      pieces.flatMap(({ state, unit, since }, i): [string, string][] => {
        const lasts = duration(time - since);
        const place = where.get(unit);
        if (gear === part) {
          const at = place === undefined ? '…' : parts[place]!.id;
          return [[String(i + 1), this.#words.pieceDoes[state](at, lasts)]];
        }
        return place === part.index ? [[`${gear.id} ${String(i + 1)}`, this.#words.pieceHere(lasts)]] : [];
      }),
    );
    return this.#some(rows);
  }

  /** The first rows, and how many more there are. */
  #some(rows: [string, string][]): [string, string][] {
    const more = rows.length - LISTED;
    return more > 0 ? [...rows.slice(0, LISTED), ['', this.#words.andMore(more)]] : rows;
  }

  #task(part: Part | undefined, task: number): string {
    return part === undefined ? '' : (taskName(this.#words, part, task) ?? '');
  }

  /** The kinds of stop of a station, each with what it counts and how long it takes. */
  #stops(part: Part): [string, string][] {
    const words = this.#words;
    return part.stops.map(({ stop, every, duration: lasts, planned = false, by }) => {
      const counts = COUNTS.find((one) => one in every) ?? 'cycles';
      const after = words.stopAfter[counts](parameter(every[counts], words));
      const told = words.kindOfStop(planned, after, parameter(lasts, words));
      if (by === undefined) return [stop, told];
      return [stop, `${told}, ${(planned ? words.by : words.clearedBy)(who(by, words))}`];
    });
  }

  #parameters(part: Part): Row[] {
    const rows = parameters(part.document, this.#words, isBuffer(part) ? ['capacity'] : []);
    if (part.takt > 0) rows.unshift([this.#words.takt, duration(part.takt)]);
    return rows;
  }
}
