// How much the graphics chip is asked to draw: less before pictures are dropped, and more again once there is room
// (spec §14, adaptive quality).
// It knows no page and no clock, so that a slow machine is tested without one.

/** One way to draw: pixels per point of the screen, and whether what is lit has a halo. */
export interface Step {
  readonly ratio: number;
  readonly halo: boolean;
}

/** One picture, in milliseconds. */
export interface Picture {
  /** Since the picture before. */
  readonly passed: number;
  /** What the graphics chip worked on one, if the browser tells. */
  readonly chip: number | null;
  /** What the script did before it, other than drawing: a picture that is late for that comes no sooner if less is drawn. */
  readonly work?: number;
}

/** Pixels per point, best first. A screen with fewer starts further down. */
const RATIOS = [2, 1.5, 1.25, 1];
/** The time of a picture at 60 a second. What the screen really does is found out. */
const SIXTY = 1000 / 60;
/** So many pictures are judged together, about a second; on a very slow machine those of a second and a half. */
const TOGETHER = 60;
const FEWEST = 8;
const LONGEST = 1500;
/** A longer gap says nothing by itself: the page rested, or the machine slept. So many in a row are a slow machine. */
const GAP = 500;
const GAPS = 3;
/** A picture is late when it takes this many times the usual. */
const LATE = 1.5;
/** So many late ones in a hundred are too many. */
const MANY = 0.1;
/** The part of the time between two pictures that the chip may work: with more, the next small thing drops one. */
const BUSY = 0.7;
/** With less than this expected, there is room for a better step. */
const ROOM = 0.5;
/**
 * How long all has to be well before a better step is tried, and how long the best one is kept after less has not
 * helped, in milliseconds. Each time it was in vain the wait grows, up to the longest.
 */
const WAIT = 20_000;
const LONGER = 4;
const LONGEST_WAIT = 180_000;
/** What the halo costs, beside the rest, at the most. */
const HALO = 1.7;
/** Pictures come steadily if nine in ten are within this part of the usual time. */
const STEADY = 0.1;
const SLOWEST = 35;
/** Drawing less has helped if pictures come in this part of the time or less. */
const HELPED = 0.9;

const middle = (values: readonly number[]): number =>
  [...values].sort((a, b) => a - b)[Math.floor(values.length / 2)] ?? 0;

/** What there is to choose from on a screen, best first. Only a dark page has a halo. */
export function steps(screen: number, dark: boolean): Step[] {
  const ratios = [Math.min(screen, RATIOS[0]!), ...RATIOS.filter((ratio) => ratio < Math.min(screen, RATIOS[0]!))];
  const all = ratios.map((ratio) => ({ ratio, halo: false }));
  return dark ? [{ ratio: ratios[0]!, halo: true }, ...all] : all;
}

export class Quality {
  #steps: readonly Step[];
  #at = 0;
  #pictures: Picture[] = [];
  #since = 0;
  /** Gaps in a row. */
  #gaps = 0;
  /** The time between pictures that the screen can do, as far as it is known. */
  #screen = SIXTY;
  /** The usual time between pictures when the best step was left. */
  #best = 0;
  #calm = 0;
  /** How long to wait for the next try of a better step. */
  #patience = WAIT;
  #tried = false;
  /**
   * Drawing less has not helped: something else is slow, and the picture need not look worse for it. That can change, so
   * it holds for so many more milliseconds.
   */
  #useless = 0;
  /** How long it holds the next time. */
  #uselessFor = WAIT;

  constructor(all: readonly Step[]) {
    this.#steps = all;
  }

  get step(): Step {
    return this.#steps[this.#at]!;
  }

  /** What the screen and the theme can do. */
  get best(): Step {
    return this.#steps[0]!;
  }

  /** Another screen, or another theme: it begins again. */
  offer(all: readonly Step[]): void {
    if (JSON.stringify(all) === JSON.stringify(this.#steps)) return;
    this.#steps = all;
    this.#at = 0;
    this.#patience = WAIT;
    this.#useless = 0;
    this.#uselessFor = WAIT;
    this.#tried = false;
    this.rest();
  }

  /** Nothing is drawn for a while: what comes after says nothing about what came before. */
  rest(): void {
    this.#pictures = [];
    this.#since = 0;
    this.#calm = 0;
  }

  /** One more picture; `true` if the next ones are to be drawn at another step. */
  drawn(picture: Picture): boolean {
    this.#gaps = picture.passed > GAP ? this.#gaps + 1 : 0;
    if (this.#gaps > 0 && this.#gaps < GAPS) return false;
    this.#pictures.push(picture);
    this.#since += picture.passed;
    const enough = this.#since < LONGEST ? TOGETHER : FEWEST;
    if (this.#pictures.length < enough) return false;
    const pictures = this.#pictures;
    const took = this.#since;
    this.#pictures = [];
    this.#since = 0;
    const times = pictures.map(({ passed }) => passed);
    const usual = middle(times);
    this.#screen = Math.min(this.#screen, usual);
    this.#useless = Math.max(0, this.#useless - took);
    const late = pictures.filter((picture) => this.#late(picture)).length / times.length > MANY;
    const chips = pictures.flatMap(({ chip }) => (chip === null ? [] : [chip]));
    const busy = middle(chips) / this.#screen;
    // A chip that tells its time is believed: if it has little to do, it is not what is late.
    if (chips.length > 0 ? busy > BUSY : late) return this.#less(times, usual);
    if (late) {
      this.#calm = 0;
      this.#slower(times, usual);
      return false;
    }
    this.#calm += took;
    return this.#more(busy);
  }

  /** Script and chip work at the same time: the script alone makes a picture late only if it fills the time of one. */
  #late({ passed, work = 0 }: Picture): boolean {
    const longest = this.#screen * LATE;
    return passed > longest && (work < this.#screen || passed - work > longest);
  }

  /** Pictures that all take the same longer time are what the screen shows now, such as on battery; 30 a second at least. */
  #slower(times: readonly number[], usual: number): void {
    const near = times.filter((passed) => Math.abs(passed - usual) < usual * STEADY).length;
    if (near > times.length * 0.9 && usual < SLOWEST) this.#screen = usual;
  }

  #less(times: readonly number[], usual: number): boolean {
    this.#calm = 0;
    if (this.#useless > 0) return false;
    if (this.#tried) this.#patience = Math.min(LONGEST_WAIT, this.#patience * LONGER);
    this.#tried = false;
    if (this.#at === 0) this.#best = usual;
    if (this.#at < this.#steps.length - 1) {
      this.#at++;
      return true;
    }
    if (usual <= this.#screen * LATE || usual < this.#best * HELPED) return false;
    this.#useless = this.#uselessFor;
    this.#uselessFor = Math.min(LONGEST_WAIT, this.#uselessFor * LONGER);
    this.#slower(times, usual);
    if (this.#at === 0) return false;
    this.#at = 0;
    return true;
  }

  #more(busy: number): boolean {
    if (this.#calm < this.#patience) return false;
    // The last try has held.
    this.#tried = false;
    if (this.#at === 0) return false;
    const [here, better] = [this.step, this.#steps[this.#at - 1]!];
    const dearer = (better.ratio / here.ratio) ** 2 * (better.halo && !here.halo ? HALO : 1);
    if (busy * dearer > ROOM) return false;
    this.#calm = 0;
    this.#at--;
    this.#tried = true;
    return true;
  }
}
