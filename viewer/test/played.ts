// Runs of one station, made up from random numbers that are always the same.
import { BeatKeeper } from '../src/recording/beats.ts';
import { STATION_STATES } from '../src/run.ts';
import type { ComponentTrack, Cycles, StateTrack, StationState } from '../src/run.ts';
import { noTime } from '../src/tracks.ts';

export interface Played {
  capacity: number;
  cycle: 'fixed' | 'uniform' | 'exponential' | 'in turn';
  /** Seconds. */
  mean: number;
  /** Seconds that it waits for the next unit on average, after each that is ready; 0 when the next is always there. */
  gap: number;
  /** Seconds between its breakdowns on average. */
  fails?: number;
  seed: number;
}

/** Its track over 200 cycles, and when each unit was ready. */
export function played(run: Played): { track: ComponentTrack; ready: number[]; end: number } {
  const { capacity, cycle, mean, gap, fails = Infinity } = run;
  let seed = run.seed;
  // The generator of Park and Miller.
  const random = (): number => (seed = (seed * 48271) % 2147483647) / 2147483647;
  const about = (middle: number): number => -Math.log(random()) * middle;
  let count = 0;
  const work = (): number => {
    count++;
    if (cycle === 'uniform') return mean * (0.5 + random());
    if (cycle === 'exponential') return about(mean);
    return cycle === 'in turn' && count % 2 === 0 ? mean / 10 : mean;
  };
  const keeper = new BeatKeeper(0, false, 0, 0, { work: [], done: [] });
  const station: StateTrack<StationState> = { at: [0], state: ['starved'], since: [0], stop: [-1], working: [false] };
  const ready: number[] = [];
  const cycles: Cycles = { start: [], work: [], done: [], end: [], unit: [] };
  /** The work that is left of each cycle, and when each free place gets its next unit. */
  const inWork = new Map<number, number>();
  let coming = Array.from({ length: capacity }, () => 0);
  let time = 0;
  let down = false;
  let turns = about(fails);
  while (ready.length < 200) {
    const working = inWork.size > 0 && !down;
    const next = Math.min(...coming, turns, working ? time + Math.min(...inWork.values()) : Infinity);
    if (working) for (const [id, left] of inWork) inWork.set(id, left - (next - time));
    time = next;
    for (const [id, left] of inWork)
      if (left < 1e-9) {
        inWork.delete(id);
        cycles.end[id - 1] = time;
        keeper.finish(time, id);
        ready.push(time);
        coming.push(time + (gap > 0 ? about(gap) : 0));
      }
    if (time === turns) {
      down = !down;
      turns = time + about(down ? fails / 10 : fails);
    }
    for (const at of coming)
      if (at <= time) {
        const takes = work();
        inWork.set(count, takes);
        for (const [list, value] of [
          [cycles.start, time],
          [cycles.work, takes],
          [cycles.done, 0],
          [cycles.end, Infinity],
          [cycles.unit, count],
        ] as const)
          list.push(value);
        keeper.start(time, count, takes);
      }
    coming = coming.filter((at) => at > time);
    const works = inWork.size > 0 && !down;
    keeper.state(time, works);
    const state = down ? 'down' : works ? 'busy' : 'starved';
    if (state === station.state.at(-1)) continue;
    station.at.push(time);
    station.state.push(state);
    station.since.push(time);
    station.stop.push(-1);
    station.working.push(works);
  }
  const track = {
    beats: keeper.beats,
    cycles,
    station,
    before: noTime(),
    crew: null,
    gear: null,
  } as unknown as ComponentTrack;
  return { track, ready, end: time };
}

/** How often a light goes up by a tenth at least in any one second of watching, at so many pictures a second. */
export function mostRises(light: readonly number[], pictures: number): number {
  const rises: number[] = [];
  let low = Infinity;
  let high = -Infinity;
  let up = false;
  light.forEach((now, i) => {
    if (up) {
      high = Math.max(high, now);
      if (now <= high - 0.1) [up, low] = [false, now];
    } else {
      low = Math.min(low, now);
      if (now >= low + 0.1) {
        rises.push(i);
        [up, high] = [true, now];
      }
    }
  });
  return Math.max(0, ...rises.map((first, i) => rises.slice(i).filter((at) => at < first + pictures).length));
}

/** A station that goes from any state to any other, each for so many seconds on average. */
export function wild(mean: number, seed: number): { track: ComponentTrack; end: number } {
  const { track } = played({ capacity: 1, cycle: 'exponential', mean, gap: 0, seed });
  let last = seed;
  const random = (): number => (last = (last * 48271) % 2147483647) / 2147483647;
  const station = { at: [0], state: ['off'] as StationState[], since: [0], stop: [-1], working: [false] };
  let time = 0;
  while (station.at.length < 2000) {
    time -= Math.log(random()) * mean;
    const state = STATION_STATES[Math.floor(random() * STATION_STATES.length)]!;
    if (state === station.state.at(-1)) continue;
    station.at.push(time);
    station.state.push(state);
    station.since.push(time);
    station.stop.push(-1);
    station.working.push(state === 'busy');
  }
  return { track: { ...track, station }, end: time };
}
