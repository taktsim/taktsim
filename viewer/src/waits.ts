// Why a component waits, at a moment, and what a station does then.
import type { ComponentTrack, StationState, Wait } from './run.ts';
import { lastAt } from './tracks.ts';

/** What the component waits for and on which others; `null` while it does not wait. */
export function waitAt({ waits }: ComponentTrack, time: number): Wait | null {
  return waits.wait[lastAt(waits.at, time)] ?? null;
}

/** What a station of a Line waits for that its Line does as one. */
export const FOR_ITS_LINE = ['advance', 'lineEmpty', 'lineChangeover'] as const;
/** The state of a station; or what it waits for where that is one of `FOR_ITS_LINE`. */
export type Does = StationState | (typeof FOR_ITS_LINE)[number];
