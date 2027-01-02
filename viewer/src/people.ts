// Where the people of a group stand and walk in the drawing (ADR-0068). A model says how long they walk, not where: a
// person at a task stands in front of the station, and one without a task with the group.
import type { Crew, PersonTrack } from './run.ts';
import { lastAt } from './tracks.ts';

/** Where something stands and how far it reaches from its middle to each side; the layout says it. */
interface Place {
  readonly x: number;
  readonly z: number;
  readonly left: number;
  readonly right: number;
  readonly back: number;
  readonly front: number;
}

/** So many people of a group have a mark on its floor. More are drawn while they are at a station. */
export const MARKS = 24;
const ACROSS = 6;
/** From one person to the next. */
const APART = 0.72;
const EDGE = 0.3;
/** At a station, from one to the next, and how far in front of it. */
const BESIDE = 0.5;
const BEFORE = 0.4;
/** Walks whose end the recording does not tell yet slow down after so many seconds. */
const OPEN = 60;

/** How much room a group of so many people takes to each side of its middle. */
export function roomFor(people: number): { across: number; deep: number } {
  const drawn = Math.min(people, MARKS);
  const [columns, rows] = [Math.min(ACROSS, drawn), Math.ceil(drawn / ACROSS)];
  return { across: Math.max(0.9, (columns * APART) / 2 + EDGE), deep: Math.max(0.6, (rows * APART) / 2 + EDGE) };
}

type Spot = readonly [x: number, z: number];

/** The mark of a person on the floor of the group. */
export function markOf(place: Place, person: number, people: number): Spot {
  const drawn = Math.min(people, MARKS);
  const rows = Math.ceil(drawn / ACROSS);
  const row = Math.floor(person / ACROSS);
  const columns = Math.min(ACROSS, drawn - row * ACROSS);
  return [place.x + ((person % ACROSS) - (columns - 1) / 2) * APART, place.z + (row - (rows - 1) / 2) * APART];
}

/** Where the person stands who comes to a station as number `slot`: at its front, from the left, in rows as wide as it. */
export function spotAt(place: Place, slot: number): Spot {
  const row = Math.max(3, Math.floor((place.left + place.right - 0.4) / BESIDE) + 1);
  return [
    place.x - place.left + 0.2 + (slot % row) * BESIDE,
    place.z + place.front + BEFORE + Math.floor(slot / row) * BESIDE,
  ];
}

/** The corners of a station that somebody goes around, from its front, to a spot that is not in front of it. */
function around(place: Place, [x, z]: Spot): Spot[] {
  const [front, back] = [place.z + place.front + BEFORE, place.z - place.back - BEFORE];
  const left = place.x - place.left - BEFORE;
  if (z >= front - 1e-6) return [];
  return x > left && z < back
    ? [
        [left, front],
        [left, back],
      ]
    : [[left, front]];
}

/** The spot that is so far, from 0 to 1, on a way along these points. */
function along(points: readonly Spot[], way: number): Spot {
  const steps = points.slice(1).map((to, k) => Math.hypot(to[0] - points[k]![0], to[1] - points[k]![1]));
  let left = way * steps.reduce((sum, step) => sum + step, 0);
  for (const [k, step] of steps.entries()) {
    if (left <= step && step > 0) {
      const [from, to] = [points[k]!, points[k + 1]!];
      return [from[0] + ((to[0] - from[0]) * left) / step, from[1] + ((to[1] - from[1]) * left) / step];
    }
    left -= step;
  }
  return points.at(-1)!;
}

/** Calls `visit` with where each person of a group is to be drawn. `slots` counts who is at which station. */
export function eachPerson(
  crew: Crew,
  home: Place,
  places: readonly Place[],
  { time, glide, calm }: { time: number; glide: number; calm: boolean },
  slots: Map<number, number>,
  visit: (x: number, z: number) => void,
): void {
  crew.people.forEach((track, person) => {
    const i = lastAt(track.at, time);
    if (i < 0) return;
    const { state, at, station } = track;
    const rests = person < MARKS;
    const mark = markOf(home, Math.min(person, MARKS - 1), crew.people.length);
    let slot = 0;
    const target = station[i]!;
    if (target >= 0) {
      slot = slots.get(target) ?? 0;
      slots.set(target, slot + 1);
    }
    const placeOf = (entry: number): Place | undefined => places[station[entry] ?? -1];
    const spot = (entry: number): Spot => {
      const place = placeOf(entry);
      return place === undefined ? mark : spotAt(place, slot);
    };
    const ago = time - at[i]!;
    const go = (way: number): void => {
      // What was read may begin on the walk, after a jump. Then it is not known from where, and it begins at the mark.
      const [from, to] = [i > 0 ? spot(i - 1) : mark, spot(i)];
      const [leaves, comes] = [i > 0 ? placeOf(i - 1) : undefined, placeOf(i)];
      const points = [
        from,
        ...(leaves === undefined || leaves === comes ? [] : around(leaves, to)),
        ...(comes === undefined || leaves === comes ? [] : around(comes, from).reverse()),
        to,
      ];
      visit(...along(points, way));
    };
    if (state[i] === 'walking') {
      go(calm ? 0.5 : walked(track, i, time));
      return;
    }
    const back = calm || i === 0 ? 1 : Math.min(1, ago / glide);
    // Who has gone home or is missing is not there, and whoever has no mark stands nowhere without a task.
    const gone = state[i] === 'off' || state[i] === 'missing';
    if (back >= 1 && (gone || (target < 0 && !rests))) return;
    if (gone && station[i - 1] === -1) return;
    go(back);
  });
}

/** How far somebody is on a walk, from 0 to 1. The recording says when it ends if that has come. */
function walked({ at }: PersonTrack, i: number, time: number): number {
  const ago = time - at[i]!;
  const end = at[i + 1];
  return end === undefined ? 1 - Math.exp(-ago / OPEN) : Math.min(1, ago / Math.max(end - at[i]!, 1e-9));
}
