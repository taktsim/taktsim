// The whole check of spec §14's targets for smoothness, for a page that is opened with `?measure=all`: one press, a
// minute with the hands off, and numbers to copy. It uses the page as a person does, by its own buttons and events.
// It moves a station, which changes the file beside the model, so it is for a copy of a model: scripts/measure.ts.
import { spread } from './measure.ts';
import type { Picture } from './quality.ts';

/** What the check can see of the page. */
export interface Page {
  /** The model that is shown. */
  readonly name: string;
  readonly stations: number;
  /** Units that are at a component other than a Source or a Sink. */
  readonly units: number;
  /** The whole run is on the page. */
  readonly whole: boolean;
  /** The last picture showed the moment of the clock, and no step to another one is under way. */
  readonly there: boolean;
  readonly time: number;
  readonly playing: boolean;
  /** Where the view is to stand, and where the last picture had it. */
  readonly goal: string;
  readonly camera: string;
  /** How large the drawing is, and how good. */
  readonly drawing: string;
}

export type Timed = Picture & { readonly script: number };

/** What was found while one thing went on. */
export interface Phase {
  readonly name: string;
  readonly pictures: readonly Timed[];
  /** Milliseconds of each long piece of script, as far as the browser tells. */
  readonly long: readonly number[];
}

export interface Reload {
  /** Milliseconds from writing the file to a picture of the new line, and to one of it at the moment that was watched. */
  readonly shown: number;
  readonly moment: number;
  /** The view stood still, and the clock did not go back. */
  readonly kept: boolean;
}

export interface Found {
  readonly machine: readonly string[];
  readonly phases: readonly Phase[];
  readonly jumps: readonly number[];
  readonly clicks: readonly { readonly name: string; readonly took: number }[];
  /** A drag and a turn of the wheel were in the picture after them. */
  readonly nextPicture: boolean;
  readonly reloads: readonly Reload[];
  /** The page was covered or in the background meanwhile. */
  readonly hidden: boolean;
}

/** Spec §14, in milliseconds. A screen of 60 pictures a second has 16.7 between two, which browsers round up to 17. */
const TARGET = { p95: 17, p99: 25, long: 50, jump: 200, click: 100, reload: 1000 } as const;

/** Where the clock stands while the line plays: the reference load has 5,000 units there, in hour 7.6. */
const FULL = 0.85;

const quantile = (values: readonly number[], part: number): number =>
  values.toSorted((a, b) => a - b)[Math.min(values.length - 1, Math.floor(part * values.length))] ?? Infinity;
const most = (values: readonly number[]): number => values.reduce((a, b) => Math.max(a, b), 0);
const whole = (value: number): string => value.toFixed(0);

/** Lines to read and to copy, with a word on each target. They are for a report, so they are the same in every language. */
export function report(found: Found): string[] {
  const says = (good: boolean): string => (good ? 'ok' : 'MISSED');
  const lines = [...found.machine, '', 'ms: p50 / p95 / p99'];
  for (const { name, pictures, long } of found.phases) {
    const passed = pictures.map((picture) => picture.passed);
    const chips = pictures.flatMap(({ chip }) => (chip === null ? [] : [chip]));
    const good = quantile(passed, 0.95) <= TARGET.p95 && quantile(passed, 0.99) <= TARGET.p99;
    const longest = most(long);
    lines.push(
      `${name.padEnd(11)} ${spread(passed)}, script ${spread(pictures.map((picture) => picture.script))}` +
        `${chips.length === 0 ? '' : `, chip ${spread(chips)}`}: ${says(good)}; longest pause ` +
        `${longest === 0 ? `under ${String(TARGET.long)}` : whole(longest)}: ${says(longest <= TARGET.long)}`,
    );
  }
  const slowest = found.clicks.toSorted((a, b) => b.took - a.took);
  lines.push(
    `${String(found.jumps.length)} jumps, to the right picture: middle ${whole(quantile(found.jumps, 0.5))}, slowest ` +
      `${whole(quantile(found.jumps, 1))} of ${String(TARGET.jump)}: ${says(quantile(found.jumps, 1) <= TARGET.jump)}`,
    `${String(slowest.length)} clicks: middle ${whole(
      quantile(
        slowest.map(({ took }) => took),
        0.5,
      ),
    )}, slowest ${slowest
      .slice(0, 3)
      .map(({ name, took }) => `${name} ${whole(took)}`)
      .join(', ')} of ${String(TARGET.click)}: ${says((slowest[0]?.took ?? Infinity) <= TARGET.click)}`,
    `drag and wheel in the next picture: ${says(found.nextPicture)}`,
    found.reloads.length === 0
      ? 'live reload: nobody changed the file, not measured'
      : `live reload: ${found.reloads.map(({ shown }) => whole(shown)).join(', ')} of ${String(TARGET.reload)}: ` +
          `${says(found.reloads.every(({ shown }) => shown <= TARGET.reload))}; at the same moment after ` +
          `${found.reloads.map(({ moment }) => whole(moment)).join(', ')}; view and clock kept: ` +
          says(found.reloads.every(({ kept }) => kept)),
  );
  if (found.hidden) lines.push('THE WINDOW WAS HIDDEN MEANWHILE: please measure again');
  return lines;
}

const pause = async (milliseconds: number): Promise<void> =>
  new Promise((resolve) => {
    setTimeout(resolve, milliseconds);
  });

/** Until the page has drawn its next picture and has nothing left to do for it. */
const picture = async (): Promise<void> =>
  new Promise((resolve) => {
    requestAnimationFrame(() => {
      const { port1, port2 } = new MessageChannel();
      port1.addEventListener('message', () => {
        port1.close();
        resolve();
      });
      port1.start();
      port2.postMessage(null);
    });
  });

const byId = (id: string): HTMLElement => document.getElementById(id)!;
const press = (key: string, more: KeyboardEventInit = {}): void => {
  document.body.dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true, ...more }));
};
const point = (on: HTMLElement, type: string, x: number, y: number): void => {
  const { left, top } = on.getBoundingClientRect();
  on.dispatchEvent(new PointerEvent(type, { pointerId: 99, clientX: left + x, clientY: top + y, bubbles: true }));
};
const wheel = (on: HTMLElement, deltaY: number): void => {
  const { left, top, width, height } = on.getBoundingClientRect();
  const place = { clientX: left + width / 2, clientY: top + height / 2 };
  on.dispatchEvent(new WheelEvent('wheel', { deltaY, ...place, bubbles: true, cancelable: true }));
};

/** The time of day at which scripts/measure.ts wrote the file, which it puts at the end of the model's name. */
const written = (name: string): number => Number(/\d{13}$/.exec(name)?.[0] ?? NaN);

export class Check {
  readonly #page: Page;
  readonly #stage = byId('stage');
  readonly #slider = byId('time');
  #pictures: Timed[] = [];
  /** Pieces of script that took long: when each began, and its milliseconds. */
  readonly #long: { readonly from: number; readonly took: number }[] = [];
  #hidden = false;

  constructor(page: Page) {
    this.#page = page;
  }

  /** The page has drawn a picture. */
  add(one: Timed): void {
    this.#pictures.push(one);
  }

  /** Everything, one after the other. `says` hears how many parts of how many are done. */
  async run(says: (done: number, of: number) => void): Promise<Found> {
    const page = this.#page;
    const [stage, slider] = [this.#stage, this.#slider];
    // A pointer that no hand holds cannot be captured.
    stage.setPointerCapture = () => undefined;
    slider.setPointerCapture = () => undefined;
    document.addEventListener('visibilitychange', () => (this.#hidden = true));
    this.#hidden = document.hidden;
    const stop = this.#listen();
    while (!page.whole) await picture();

    const at = (part: number): void => {
      const { width, height } = slider.getBoundingClientRect();
      point(slider, 'pointerdown', width * part, height / 2);
      point(slider, 'pointerup', width * part, height / 2);
    };
    const speed = (times: number): void => {
      byId('speeds')
        .querySelector<HTMLButtonElement>(`button[value="${String(times)}"]`)!
        .click();
    };
    const { width, height } = stage.getBoundingClientRect();
    const phases: Phase[] = [];
    const parts = 8;
    let done = 0;
    const next = (): void => {
      says(done++, parts);
    };

    next();
    press('Escape');
    press('f');
    speed(60);
    at(FULL);
    if (!page.playing) byId('play').click();
    await pause(1500);
    const units = page.units;
    phases.push(await this.#phase('play 60x', 5000));

    next();
    // An hour in every second: it needs room before the end.
    at(0.3);
    speed(3600);
    phases.push(await this.#phase('play 3600x', 3000));
    speed(60);
    at(FULL);

    next();
    const turn = (ms: number): number => (ms / 2000) * 2 * Math.PI;
    point(stage, 'pointerdown', width / 2, height / 2);
    phases.push(
      await this.#phase('drag', 4000, (ms) => {
        point(
          stage,
          'pointermove',
          width * (0.5 + 0.2 * Math.sin(turn(ms))),
          height * (0.7 - 0.2 * Math.cos(turn(ms))),
        );
      }),
    );
    point(stage, 'pointerup', width / 2, height / 2);

    next();
    phases.push(
      await this.#phase('zoom', 4000, (ms) => {
        wheel(stage, ms % 2000 < 1000 ? -40 : 40);
      }),
    );
    press('f');

    next();
    const strip = slider.getBoundingClientRect();
    point(slider, 'pointerdown', strip.width / 2, strip.height / 2);
    phases.push(
      await this.#phase('scrub', 4000, (ms) => {
        point(slider, 'pointermove', strip.width * (0.5 - 0.45 * Math.sin(turn(ms))), strip.height / 2);
      }),
    );
    point(slider, 'pointerup', strip.width / 2, strip.height / 2);

    next();
    const jumps: number[] = [];
    // Steps of the golden section reach every part of the run, near and far from the one before.
    for (let i = 1; i <= 24; i++)
      jumps.push(
        await this.#answer(i, () => {
          at((i * 0.618) % 1);
        }),
      );
    at(FULL);

    next();
    const clicks = await this.#clicks();
    let nextPicture = true;
    for (const move of [
      (): void => {
        point(stage, 'pointerdown', 40, 40);
        point(stage, 'pointermove', 60, 50);
      },
      (): void => {
        point(stage, 'pointerup', 60, 50);
        wheel(stage, -100);
      },
    ]) {
      await pause(600);
      const { camera } = page;
      move();
      await picture();
      nextPicture &&= page.camera !== camera;
    }

    next();
    const reloads = await this.#reloads();
    stop();
    Reflect.deleteProperty(stage, 'setPointerCapture');
    Reflect.deleteProperty(slider, 'setPointerCapture');
    const machine = [
      `${new Date().toISOString().slice(0, 16)}Z, ${navigator.userAgent}`,
      `${chipName()}, ${String(navigator.hardwareConcurrency)} threads`,
      `${page.drawing}, ${String(page.stations)} stations, ${String(units)} units`,
    ];
    return { machine, phases, jumps, clicks, nextPicture, reloads, hidden: this.#hidden };
  }

  /** Watches for long pieces of script. Firefox and Safari do not tell them: there, a clock that comes late does. */
  #listen(): () => void {
    if (PerformanceObserver.supportedEntryTypes.includes('longtask')) {
      const observer = new PerformanceObserver((list) => {
        for (const { startTime, duration } of list.getEntries()) this.#long.push({ from: startTime, took: duration });
      });
      observer.observe({ type: 'longtask' });
      return () => {
        observer.disconnect();
      };
    }
    let before = performance.now();
    const timer = setInterval(() => {
      const now = performance.now();
      if (now - before > TARGET.long) this.#long.push({ from: before, took: now - before });
      before = now;
    }, 4);
    return () => {
      clearInterval(timer);
    };
  }

  /** Does something in every picture for so long, and tells what the pictures cost. */
  async #phase(name: string, milliseconds: number, act: (ms: number) => void = () => undefined): Promise<Phase> {
    await pause(400);
    this.#pictures = [];
    const from = performance.now();
    for (let ms = 0; ms < milliseconds; ms = performance.now() - from) {
      act(ms);
      await picture();
    }
    const till = performance.now();
    const pictures = this.#pictures;
    // The browser tells long pieces a little later.
    await pause(200);
    const long = this.#long.filter((one) => one.from >= from && one.from < till).map(({ took }) => took);
    return { name, pictures, long };
  }

  /** The milliseconds from something a person does to the picture that answers it, at any moment between two pictures. */
  async #answer(nth: number, act: () => void): Promise<number> {
    await pause(250 + ((nth * 7) % 17));
    const from = performance.now();
    act();
    do await picture();
    while (!this.#page.there && performance.now() - from < 5000);
    return performance.now() - from;
  }

  async #clicks(): Promise<{ name: string; took: number }[]> {
    const { width, height } = this.#stage.getBoundingClientRect();
    const tap = (x: number, y: number) => (): void => {
      point(this.#stage, 'pointerdown', width * x, height * y);
      point(this.#stage, 'pointerup', width * x, height * y);
    };
    const click =
      (id: string, more: MouseEventInit = {}) =>
      (): void => {
        byId(id).dispatchEvent(new MouseEvent('click', { bubbles: true, ...more }));
      };
    const all: [name: string, act: () => void][] = [
      ...[0.5, 0.45, 0.55, 0.4, 0.6].map((x): [string, () => void] => ['station', tap(x, 0.5)]),
      ['pause', click('play')],
      ['next event', click('on')],
      ['event before', click('back')],
      ['next stop', click('on', { shiftKey: true })],
      ['stop before', click('back', { shiftKey: true })],
      ['play', click('play')],
      // Twice each: they end as they began.
      ['theme', click('theme')],
      ['theme', click('theme')],
      ['language', click('language')],
      ['language', click('language')],
      ['present', click('present')],
      ['leave', click('leave')],
    ];
    const clicks: { name: string; took: number }[] = [];
    for (const [i, [name, act]] of all.entries()) clicks.push({ name, took: await this.#answer(i, act) });
    return clicks;
  }

  /** Moves a station, for which scripts/measure.ts waits, and then sees its edits of the model arrive. */
  async #reloads(): Promise<Reload[]> {
    const { width, height } = this.#stage.getBoundingClientRect();
    if (!this.#page.playing) byId('play').click();
    for (let i = 0; i < 60 && !document.body.classList.contains('selecting'); i++) {
      const [x, y] = [width * (0.3 + ((i * 0.618) % 1) * 0.4), height * (0.4 + i * 0.004)];
      point(this.#stage, 'pointerdown', x, y);
      point(this.#stage, 'pointerup', x, y);
    }
    press('ArrowRight', { ctrlKey: true });
    const found: Reload[] = [];
    const page = this.#page;
    while (found.length < 3) {
      const { name, goal, time } = page;
      const since = performance.now();
      while (page.name === name && performance.now() - since < 12_000) await picture();
      const at = written(page.name);
      if (page.name === name || Number.isNaN(at)) break;
      const shown = Date.now() - at;
      while (!page.there && Date.now() - at < 10_000) await picture();
      found.push({ shown, moment: Date.now() - at, kept: page.goal === goal && page.time >= time });
    }
    return found;
  }
}

/** What draws, as the browser names it. */
function chipName(): string {
  const gl = (byId('drawing') as HTMLCanvasElement).getContext('webgl2');
  const names = gl?.getExtension('WEBGL_debug_renderer_info');
  return names === null || names === undefined
    ? 'graphics chip not named'
    : String(gl!.getParameter(names.UNMASKED_RENDERER_WEBGL));
}
