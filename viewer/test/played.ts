// Runs of one station, made up from random numbers that are always the same.
import { BeatKeeper } from '../src/recording/beats.ts';
import type { ComponentTrack, StateTrack, StationState } from '../src/run.ts';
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
  const station: StateTrack<StationState> = { at: [0], state: ['starved'], since: [0], working: [false] };
  const ready: number[] = [];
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
    station.working.push(works);
  }
  const track = { beats: keeper.beats, station, before: noTime() } as unknown as ComponentTrack;
  return { track, ready, end: time };
}
