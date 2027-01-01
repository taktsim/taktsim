// What a component does, and why it waits, in words: "Waiting for parts, for 2 min. queue is empty. weld is broken down."
// (spec §14). The reason comes from the recording; here it only gets its words.
import { duration } from './format.ts';
import type { Sign } from './icons.ts';
import type { Part } from './model.ts';
import { CHANGEOVER, CYCLE, LOAD, PERSON_STATES, PIECE_STATES, REPAIR, UNLOAD } from './run.ts';
import type { Crew, Gear, Tracks, Wait } from './run.ts';
import { countInside, headcount, heldAt, lastAt, peopleAt, pieceCount, stateIndex, stopAt } from './tracks.ts';
import { FOR_ITS_LINE, waitAt } from './waits.ts';
import type { Does } from './waits.ts';
import type { Words } from './words.ts';

/** So many of the others are named: with more, the sentence is a list. */
const NAMED = 4;

export interface Doing {
  readonly sign: Sign;
  readonly words: string;
  /** The same in a few words, where there is little room. */
  readonly brief: string;
  /** The name of its own stop that holds it up, or of the task for which it needs people, or `null`. */
  readonly stop: string | null;
  readonly since: number;
  /** It was so before that already: the recording around the moment does not go back to its start. */
  readonly over: boolean;
  /** Whether it is the usual state, whose time says little. */
  readonly quiet: boolean;
}

/**
 * What a station does. One of a Line can have room or parts beside it and still wait, so that its state alone would say
 * what is not so.
 */
export function doesAt(part: Part, tracks: Tracks, time: number): Does {
  const track = tracks.components[part.index]!;
  const station = track.station!;
  const state = station.state[stateIndex(station, time)]!;
  const reason = waitAt(track, time)?.reason;
  // The last station of a Line that cannot hand on is the one that is stuck; the others wait for the Line.
  if (reason === 'room') return 'blocked';
  return FOR_ITS_LINE.find((one) => one === reason) ?? state;
}

/**
 * Since when a station does what is said of it. On a Line one state can have several reasons, one after the other, and
 * then it is the reason that is said.
 */
function sinceWhen(part: Part, tracks: Tracks, time: number): Pick<Doing, 'since' | 'over'> {
  const { station, waits } = tracks.components[part.index]!;
  const state = station!.since[stateIndex(station!, time)]!;
  let i = lastAt(waits.at, time);
  const reason = waits.wait[i]?.reason;
  if (part.line < 0 || reason === undefined) return { since: state, over: false };
  while (i > 0 && waits.wait[i - 1]?.reason === reason) i--;
  const since = waits.at[i]!;
  // Only for a missing unit or part do the words come from the state.
  if (reason === 'unit' && state >= since) return { since: state, over: false };
  return { since, over: i === 0 && since > 0 && since <= tracks.from };
}

/** How long it has lasted. */
export const lasted = (words: Words, { since, over }: Pick<Doing, 'since' | 'over'>, time: number): string =>
  over ? words.over(duration(time - since)) : duration(time - since);

/**
 * Since when a station has waited for the equipment `gear` without a break. One that needs two kinds has perhaps waited
 * for the other for longer.
 */
function wantsSince(part: Part, gear: Part, tracks: Tracks, time: number): Pick<Doing, 'since' | 'over'> {
  const { station, waits } = tracks.components[part.index]!;
  const wants = (wait: Wait | null | undefined): boolean =>
    wait?.reason === 'equipment' && wait.on.includes(gear.index);
  const state = station!.since[stateIndex(station!, time)]!;
  let i = lastAt(waits.at, time);
  while (i > 0 && wants(waits.wait[i - 1])) i--;
  const since = Math.max(waits.at[i]!, state);
  return { since, over: i === 0 && since > state && since <= tracks.from };
}

/** The stations that wait for a piece of the equipment `gear`, each with how long it has. */
export const whoWants = (
  words: Words,
  parts: readonly Part[],
  gear: Part,
  tracks: Tracks,
  time: number,
): [string, string][] =>
  parts.flatMap((part): [string, string][] => {
    const wait = waitAt(tracks.components[part.index]!, time);
    if (wait?.reason !== 'equipment' || !wait.on.includes(gear.index)) return [];
    return [[part.id, lasted(words, wantsSince(part, gear, tracks, time), time)]];
  });

/** What people do at a station: end one of its own stops, or what else they come for; `null` for nothing. */
export function taskName(words: Words, part: Part, task: number): string | null {
  const name = TASK_NAMES.find(([one]) => one === task)?.[1];
  return name === undefined ? (part.stops[task]?.stop ?? null) : words.tasks[name];
}

const TASK_NAMES: readonly (readonly [number, keyof Words['tasks']])[] = [
  [REPAIR, 'repair'],
  [CHANGEOVER, 'changeover'],
  [LOAD, 'load'],
  [CYCLE, 'cycle'],
  [UNLOAD, 'unload'],
];

/** What the people of a group do: how many of them what. */
function peopleDo(words: Words, crew: Crew, time: number): Doing {
  const count = headcount(crew, time);
  const all = crew.people.length;
  const some = PERSON_STATES.filter((state) => count[state] > 0).map((state) => words.group[state](count[state]));
  const here = all - count.off - count.missing;
  const nobody = here === 0 && all > 0;
  const there = [
    ...(nobody ? [] : [words.freeOf(count.free, all - count.missing)]),
    ...(count.missing > 0 ? [words.group.missing(count.missing)] : []),
  ].join(', ');
  return {
    sign: nobody ? 'off' : 'crew',
    words: some.join(', '),
    brief: nobody && count.missing === 0 ? words.group.off(all) : there,
    stop: null,
    since: 0,
    over: false,
    quiet: true,
  };
}

/** What the pieces of equipment do: how many of them what. */
function piecesDo(words: Words, gear: Gear, time: number): Doing {
  const count = pieceCount(gear, time);
  const some = PIECE_STATES.filter((state) => count[state] > 0).map((state) => words.pieces[state](count[state]));
  return {
    sign: 'gear',
    words: some.join(', '),
    brief: words.freeOf(count.free, gear.pieces.length),
    stop: null,
    since: 0,
    over: false,
    quiet: true,
  };
}

/** What the component does; `null` for one without states. */
export function doingAt(words: Words, part: Part, tracks: Tracks, time: number): Doing | null {
  const { station, line, calendar, crew, gear } = tracks.components[part.index]!;
  if (crew !== null) return peopleDo(words, crew, time);
  if (gear !== null) return piecesDo(words, gear, time);
  if (station !== null) {
    const i = stateIndex(station, time);
    const state = station.state[i]!;
    const does = doesAt(part, tracks, time);
    const stop = taskName(words, part, station.stop[i]!);
    const said = stop === null ? words.station[does] : `${words.station[does]}: ${stop}`;
    const brief = does === 'lineEmpty' || does === 'lineChangeover' ? words.short[does] : said;
    return { sign: state, words: said, brief, stop, ...sinceWhen(part, tracks, time), quiet: state === 'busy' };
  }
  if (line !== null) {
    const i = stateIndex(line, time);
    const state = line.state[i]!;
    return {
      sign: state,
      words: words.line[state],
      brief: words.line[state],
      stop: null,
      since: line.since[i]!,
      over: false,
      quiet: state === 'running',
    };
  }
  if (calendar !== null) {
    const i = stateIndex(calendar, time);
    const state = calendar.state[i]!;
    return {
      sign: state,
      words: words.calendar[state],
      brief: words.calendar[state],
      stop: null,
      since: calendar.since[i]!,
      over: false,
      quiet: false,
    };
  }
  return null;
}

/** How many people of a group are at a station or on their way there. */
const coming = ({ crew }: Tracks['components'][number], station: number, time: number): number =>
  crew === null ? 0 : peopleAt(crew, time).filter((person) => person.station === station).length;

/** What equipment does that a station waits for, and where the units are that have it, most of it first. */
function gearDoes(words: Words, parts: readonly Part[], part: Part, gear: Gear, tracks: Tracks, time: number): string {
  const held = [...heldAt(tracks, gear, time)].sort(([a, m], [b, n]) => n - m || a - b);
  const places = held.slice(0, NAMED).map(([place, count]) => words.piecesAt(count, parts[place]!.id));
  if (held.length > NAMED) places.push('…');
  return words.gearDoes(part.id, pieceCount(gear, time), places.join(', '));
}

/** What one that `waits` waits on does, as a sentence. */
function other(words: Words, parts: readonly Part[], waits: Part, part: Part, tracks: Tracks, time: number): string {
  const track = tracks.components[part.index]!;
  if (track.gear !== null) return gearDoes(words, parts, part, track.gear, tracks, time);
  if (track.crew !== null) {
    const come = coming(track, waits.index, time);
    return come > 0 ? words.comes(part.id, come) : words.groupDoes(part.id, headcount(track.crew, time));
  }
  if (track.station !== null) {
    const does = doesAt(part, tracks, time);
    const stop = part.stops[stopAt(track, time)];
    if (stop !== undefined && does !== 'unattended')
      return words.stationStops[stop.planned === true ? 'planned' : 'breakdown'](part.id, stop.stop);
    return words.stationDoes[does](part.id);
  }
  if (track.line !== null) return words.lineDoes[track.line.state[stateIndex(track.line, time)]!](part.id);
  return words.holds(part.id, countInside(track, time), part.capacity);
}

/** The components that one waits on. Its own Line is said with its state already; what holds the Line up stands there. */
function waitsOn(parts: readonly Part[], part: Part, tracks: Tracks, time: number): readonly number[] {
  const wait = waitAt(tracks.components[part.index]!, time);
  const down = (line: Part): readonly number[] => line.stations.filter((station) => holdsUp(tracks, station, time));
  // A Line that is down has no reason of its own.
  if (wait === null) return down(part);
  if (wait.reason === 'people') {
    // A task gets all its people at once: once some come, those of the other groups do not matter.
    const come = wait.on.filter((on) => coming(tracks.components[on]!, part.index, time) > 0);
    return come.length > 0 ? come : wait.on;
  }
  if (wait.reason !== 'advance') return wait.on.filter((on) => on !== part.line);
  const track = tracks.components[part.line]!;
  const line = track.line!;
  const does = line.state[stateIndex(line, time)]!;
  const held = waitAt(track, time)?.on ?? down(parts[part.line]!);
  // In a planned stop of the calendar all of it stands: there is no station to name.
  if (does === 'off' || (does === 'stopped' && held.length === 0)) return [part.line];
  // One that waits for this one in turn does not hold it up: it is only not time for the next advance yet.
  const inTurn = (on: number): boolean => waitAt(tracks.components[on]!, time)?.on.includes(part.index) === true;
  return held.filter((on) => on !== part.index && !inTurn(on));
}

/**
 * A Line without a unit has one that can enter, and only its takt is missing: its first station waits for the advance.
 * What lies in a Buffer in front says nothing by itself, since a condition may send it another way.
 */
function onlyTakt(part: Part, tracks: Tracks, time: number): boolean {
  const track = tracks.components[part.index]!;
  if (track.line === null || waitAt(track, time)?.reason !== 'unit') return false;
  const first = tracks.components[part.stations[0] ?? -1];
  return first !== undefined && waitAt(first, time)?.reason === 'advance';
}

/** Whether a station is broken down, in a planned stop of its own or waits for people to end one: its Line stands with it. */
function holdsUp(tracks: Tracks, index: number, time: number): boolean {
  const track = tracks.components[index]!;
  const { station } = track;
  return (
    station !== null &&
    (station.state[stateIndex(station, time)] === 'down' || stopAt(track, time) >= 0 || stopAt(track, time) === REPAIR)
  );
}

/** The state with its time, and then what those do that it waits on, the nearest first. */
export function sentence(words: Words, parts: readonly Part[], part: Part, tracks: Tracks, time: number): string {
  const doing = doingAt(words, part, tracks, time);
  if (doing === null) return '';
  const { crew, gear } = tracks.components[part.index]!;
  const isGroup = crew !== null || gear !== null;
  const text = isGroup ? doing.words : words.since(doing.words, lasted(words, doing, time));
  const first = `${text.charAt(0).toUpperCase()}${text.slice(1)}.`;
  if (onlyTakt(part, tracks, time)) return `${first} ${words.nextAdvance}`;
  const others = waitsOn(parts, part, tracks, time);
  return [
    first,
    ...others.slice(0, NAMED).map((on) => other(words, parts, part, parts[on]!, tracks, time)),
    ...(others.length > NAMED ? [words.andMore(others.length - NAMED)] : []),
  ].join(' ');
}
