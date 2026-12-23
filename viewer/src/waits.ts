// Why a component waits, at a moment.
import type { ComponentTrack, Wait } from './run.ts';
import { lastAt } from './tracks.ts';

/** What the component waits for and on which others; `null` while it does not wait. */
export function waitAt({ waits }: ComponentTrack, time: number): Wait | null {
  return waits.wait[lastAt(waits.at, time)] ?? null;
}
