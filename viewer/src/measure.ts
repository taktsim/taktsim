// What drawing costs on this machine, for a page that is opened with `?measure`: the numbers that spec §14 has targets for.
import type { Work } from './draw.ts';
import type { Picture, Step } from './quality.ts';

/** So many of the last pictures are looked at, ten seconds or less. */
const LAST = 600;

const parts = [0.5, 0.95, 0.99];

/** The middle one, the one that 95 of 100 stay below, and the one that 99 do. */
export function spread(values: readonly number[]): string {
  const sorted = [...values].sort((a, b) => a - b);
  const last = sorted.length - 1;
  return parts.map((part) => (sorted[Math.min(last, Math.floor(part * sorted.length))] ?? 0).toFixed(1)).join(' / ');
}

export class Measure {
  readonly #pictures: (Picture & { readonly script: number })[] = [];
  /** Longer than half a second between two: the window was covered, the machine slept, or something was very slow. */
  #gaps = 0;
  /** The longest of them, and how long the script worked on the picture it began with. */
  #longest = { passed: 0, script: 0 };
  #script = 0;

  add(picture: Picture & { readonly script: number }): void {
    const script = this.#script;
    this.#script = picture.script;
    if (picture.passed > 500) {
      this.#gaps++;
      if (picture.passed > this.#longest.passed) this.#longest = { passed: picture.passed, script };
      return;
    }
    this.#pictures.push(picture);
    if (this.#pictures.length > LAST) this.#pictures.shift();
  }

  /** Lines to read and to copy. They are for a report, so they are the same in every language. */
  lines(work: Work, step: Step, size: { readonly width: number; readonly height: number }): string[] {
    const { passed: longest, script } = this.#longest;
    const chips = this.#pictures.flatMap(({ chip }) => (chip === null ? [] : [chip]));
    const passed = this.#pictures.map((picture) => picture.passed);
    const total = passed.reduce((sum, one) => sum + one, 0);
    const share = ((chips.reduce((sum, one) => sum + one, 0) / chips.length / total) * passed.length * 100).toFixed(0);
    return [
      `${String(passed.length)} pictures, ms: p50 / p95 / p99`,
      ...(this.#gaps > 0
        ? [`${String(this.#gaps)} gaps over 500 ms, longest ${longest.toFixed(0)}, script ${script.toFixed(1)}`]
        : []),
      `between pictures  ${spread(passed)}`,
      `script            ${spread(this.#pictures.map((picture) => picture.script))}`,
      chips.length === 0
        ? 'graphics chip     not told by this browser'
        : `graphics chip     ${spread(chips)}, busy ${share} %`,
      `${String(Math.round(size.width))} x ${String(Math.round(size.height))} points at ${step.ratio.toFixed(2)}, halo ${step.halo ? 'on' : 'off'}`,
      `${String(work.calls)} calls, ${String(work.boxes)} boxes, ${(work.bytes / 1024).toFixed(0)} KiB, ${(work.pixels.reduce((sum, one) => sum + one, 0) / 1e6).toFixed(1)} M pixels`,
    ];
  }
}
