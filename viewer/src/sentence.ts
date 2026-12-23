// What a component does, and why it waits, in words: "Waiting for parts, for 2 min. queue is empty. weld is broken down."
// (spec §14). The reason comes from the recording; here it only gets its words.
import { duration } from './format.ts';
import type { Sign } from './icons.ts';
import { isBuffer } from './layout.ts';
import type { Part } from './model.ts';
import type { StationState, Tracks } from './run.ts';
import { countInside, lastAt, stateIndex } from './tracks.ts';
import { waitAt } from './waits.ts';
import type { Words } from './words.ts';

/** So many of the others are named: with more, the sentence is a list. */
const NAMED = 4;

export interface Doing {
  readonly sign: Sign;
  readonly words: string;
  /** The same in a few words, where there is little room. */
  readonly brief: string;
  readonly since: number;
  /** It was so before that already: the recording around the moment does not go back to its start. */
  readonly over: boolean;
  /** Whether it is the usual state, whose time says little. */
  readonly quiet: boolean;
}

/** The state of a station; or what it waits for where that is something its Line does as one. */
export type Does = StationState | (typeof FOR_ITS_LINE)[number];
export const FOR_ITS_LINE = ['advance', 'lineEmpty', 'lineChangeover'] as const;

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
export const lasted = (words: Words, { since, over }: Doing, time: number): string =>
  over ? words.over(duration(time - since)) : duration(time - since);

/** What the component does; `null` for one without states. */
export function doingAt(words: Words, part: Part, tracks: Tracks, time: number): Doing | null {
  const { station, line, calendar } = tracks.components[part.index]!;
  if (station !== null) {
    const i = stateIndex(station, time);
    const state = station.state[i]!;
    const does = doesAt(part, tracks, time);
    const said = words.station[does];
    const brief = does === 'lineEmpty' || does === 'lineChangeover' ? words.short[does] : said;
    return { sign: state, words: said, brief, ...sinceWhen(part, tracks, time), quiet: state === 'busy' };
  }
  if (line !== null) {
    const i = stateIndex(line, time);
    const state = line.state[i]!;
    return {
      sign: state,
      words: words.line[state],
      brief: words.line[state],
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
      since: calendar.since[i]!,
      over: false,
      quiet: false,
    };
  }
  return null;
}

/** What one that others wait on does, as a sentence. */
function other(words: Words, part: Part, tracks: Tracks, time: number): string {
  const track = tracks.components[part.index]!;
  if (track.station !== null) return words.stationDoes[doesAt(part, tracks, time)](part.id);
  if (track.line !== null) return words.lineDoes[track.line.state[stateIndex(track.line, time)]!](part.id);
  return words.holds(part.id, countInside(track, time), part.capacity);
}

/** The components that one waits on. Its own Line is said with its state already; what holds the Line up stands there. */
function waitsOn(parts: readonly Part[], part: Part, tracks: Tracks, time: number): readonly number[] {
  const wait = waitAt(tracks.components[part.index]!, time);
  const down = (line: Part): readonly number[] => line.stations.filter((station) => isDown(tracks, station, time));
  // A Line that is down has no reason of its own.
  if (wait === null) return down(part);
  if (wait.reason !== 'advance') return wait.on.filter((on) => on !== part.line);
  const track = tracks.components[part.line]!;
  const line = track.line!;
  const does = line.state[stateIndex(line, time)]!;
  // In a planned stop all of it stands: there is no station to name.
  if (does === 'stopped' || does === 'off') return [part.line];
  const held = waitAt(track, time)?.on ?? down(parts[part.line]!);
  // One that waits for this one in turn does not hold it up: it is only not time for the next advance yet.
  const inTurn = (on: number): boolean => waitAt(tracks.components[on]!, time)?.on.includes(part.index) === true;
  return held.filter((on) => on !== part.index && !inTurn(on));
}

/** A Line without a unit has one waiting in front of it, and only its takt is missing. */
function onlyTakt(parts: readonly Part[], part: Part, tracks: Tracks, time: number): boolean {
  const track = tracks.components[part.index]!;
  const wait = waitAt(track, time);
  if (track.line === null || wait?.reason !== 'unit') return false;
  const first = parts[part.stations[0] ?? -1];
  return wait.on.some((on) => {
    // What lies in a Buffer in front can enter, but an Assembly may need more of it, or something else.
    if (isBuffer(parts[on]!)) return first?.type !== 'Assembly' && countInside(tracks.components[on]!, time) > 0;
    const waitsFor = waitAt(tracks.components[on]!, time)?.on ?? [];
    return waitsFor.some((other) => other === part.index || part.stations.includes(other));
  });
}

function isDown(tracks: Tracks, index: number, time: number): boolean {
  const { station } = tracks.components[index]!;
  return station !== null && station.state[stateIndex(station, time)] === 'down';
}

/** The state with its time, and then what those do that it waits on, the nearest first. */
export function sentence(words: Words, parts: readonly Part[], part: Part, tracks: Tracks, time: number): string {
  const doing = doingAt(words, part, tracks, time);
  if (doing === null) return '';
  const text = words.since(doing.words, lasted(words, doing, time));
  const first = `${text.charAt(0).toUpperCase()}${text.slice(1)}.`;
  if (onlyTakt(parts, part, tracks, time)) return `${first} ${words.nextAdvance}`;
  const others = waitsOn(parts, part, tracks, time);
  return [
    first,
    ...others.slice(0, NAMED).map((on) => other(words, parts[on]!, tracks, time)),
    ...(others.length > NAMED ? [words.andMore(others.length - NAMED)] : []),
  ].join(' ');
}
