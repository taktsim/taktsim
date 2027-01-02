// Pictures of the page, compared with those in pictures/ (spec §14, ADR-0062 §6): every reference model as the real
// program shows it, and the page's other faces. With them, what drawing each one costs, which is the same on every
// machine. The clock is held, so that the same page gives the same picture.
//
//   node scripts/pictures.ts [--update] [--to <folder>] [--work] [<name>...]
//
// `--update` takes what is there now as right. `--to` puts the pictures that differ into a folder.
// `--work` compares only what drawing costs: on Windows the letters look a little different.
import { mkdirSync, readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import type { Browser, Page } from 'playwright';
import { browse, calibrated, load, moment, PICTURES, referenceModels, view } from './program.ts';
import type { Shown } from './program.ts';

interface Picture {
  readonly name: string;
  readonly model: Shown | (() => Shown);
  /** The part of the run at which it is taken; none for a model without a run. */
  readonly at: number | null;
  readonly width?: number;
  readonly height?: number;
  /** Used with a finger, as a phone is. */
  readonly touch?: true;
  /** The page of `taktsim explain --view`. */
  readonly explain?: true;
  /** What the person chose before. */
  readonly settings?: Readonly<Record<string, string>>;
  /** What the person does then, on the page or in the file of the model. */
  readonly does?: (page: Page, file: string) => Promise<void>;
}

const LINE = 'three_level_assembly';
const press = (selector: string) => (page: Page) => page.click(selector);

const example = (file: string): string =>
  readFileSync(new URL(`../../benchmarks/try-it/${file}`, import.meta.url), 'utf8');
/** A line whose stations and units have shapes of their own (ADR-0066). */
const TOASTERS = { text: example('toasters/toaster-line.yaml'), shapes: example('toasters/toaster-line.shapes.yaml') };
/** A press that stops for three reasons. */
const STOPS = { text: example('stops/line.yaml') };
/** Two machines that share one fitter. */
const PEOPLE = { text: example('people/line.yaml') };
/** Four pallets that go round, and a gripper that two stations share. */
const EQUIPMENT = { text: example('equipment/line.yaml') };
/** An order of each state at the end of the run. */
const ORDERS = { text: readFileSync(new URL('../test/four-orders.yaml', import.meta.url), 'utf8') };
/** Shifts, and a kind of stop that never came. */
const RESULTS = { text: readFileSync(new URL('../test/results-by-hand.yaml', import.meta.url), 'utf8') };
/** A line that was fitted to measured days, of which the last ones went worse: made when a picture needs it. */
let fitted: Shown | null = null;
const REJECTED = (): Shown => (fitted ??= calibrated('later'));
/** The day on which nobody counted that the wire ran out: what each stop cost. */
const YESTERDAY = {
  text: example('yesterday/line.yaml'),
  day: {
    date: '2026-03-17',
    data: example('yesterday/march.csv'),
    checks: example('yesterday/wire.checks.yaml'),
  },
};
/** Strikes out one stop and then one with a lower number by the keyboard, and puts both back: each keeps the focus. */
const byKeys = async (page: Page, high: number, low: number): Promise<void> => {
  const press = async (stop: number, out: number): Promise<void> => {
    await page.keyboard.press('Space');
    for (let turn = 0; (await page.locator('.stop.out').count()) !== out; turn++) {
      if (turn > 3000) throw new Error(`stop ${String(stop)}: not ${String(out)} stops are out`);
      await page.clock.runFor(17);
      await sleep(10);
    }
    const focused = await page.evaluate(() => {
      const { activeElement: has } = document;
      return has instanceof HTMLInputElement ? has.dataset['stop'] : has?.textContent;
    });
    if (focused !== String(stop)) throw new Error(`the focus went from stop ${String(stop)} to ${String(focused)}`);
  };
  const go = async (stop: number): Promise<void> => {
    await page.focus(`input[data-stop="${String(stop)}"]`);
  };
  await go(high);
  await press(high, 1);
  await go(low);
  await press(low, 2);
  await press(low, 1);
  await go(high);
  await press(high, 0);
  // The panel followed the focus.
  await page.evaluate(() => {
    document.getElementById('panel')!.scrollTo(0, 0);
  });
};
/** Goes to when a stop of the day began, and plays the day without it. */
const without = (stop: number) => async (page: Page) => {
  await page.click(`.costs .stop:has([data-stop="${String(stop)}"]) .station`);
  await page.click(`[data-stop="${String(stop)}"]`);
  await workedOut(page);
};
/** Until it is worked out what the day makes more: the page is told of that a moment after it is played. */
const workedOut = async (page: Page): Promise<void> => {
  for (let turn = 0; (await page.locator('.struck:has-text("±")').count()) === 0; turn++) {
    if (turn > 3000) throw new Error('what the day makes more does not arrive');
    await page.clock.runFor(17);
    await sleep(10);
  }
};
/** The file as it was before: other shapes, of another size, for fewer stations. */
const BEFORE = `format: "0.1"
shapes:
  box: {size: {width: 1, depth: 3, height: 1}, work: {up: 1}, parts: {box: {box: {width: 1, depth: 3, height: 1}}}}
stations: {press: box, cure: box}
`;
/** The file gets its new words while the page is open, which then looks as if it had been opened after. */
const newShapes = async (page: Page, file: string): Promise<void> => {
  const work = async (): Promise<string | null> => page.locator('#measured').getAttribute('data-work');
  const before = await work();
  writeFileSync(file.replace(/\.yaml$/, '.shapes.yaml'), TOASTERS.shapes);
  for (let turn = 0; (await work()) === before; turn++) {
    if (turn > 1000) throw new Error('the new shapes do not arrive');
    await page.clock.runFor(17);
    await sleep(10);
  }
};
/** Goes near to a point of the drawing. */
const near =
  (x: number, y: number, wheel = -900) =>
  async (page: Page) => {
    await page.mouse.move(x, y);
    await page.mouse.wheel(0, wheel);
  };

/** That page opens at the start, and soon plays: a step to the next event makes it stand, in the middle of the run. */
const stand = async (page: Page): Promise<void> => {
  await page.click('#time');
  await page.click('#on');
};

const ALL: readonly Picture[] = [
  ...referenceModels().map((model) => ({ name: model, model, at: 0.4 })),
  { name: 'reference_load', model: { text: load() }, at: 0.9 },
  { name: 'light', model: LINE, at: 0.4, settings: { theme: 'light' } },
  { name: 'station', model: 'chain_failures', at: 0.24, settings: { language: 'de' }, does: press('.station') },
  { name: 'presentation', model: 'paced_line', at: 0.4, does: press('#present') },
  { name: 'phone', model: 'paced_line', at: 0.4, width: 390, height: 780, touch: true },
  {
    name: 'phone_station',
    model: 'chain_failures',
    at: 0.24,
    width: 390,
    height: 780,
    touch: true,
    does: press('.station'),
  },
  { name: 'keys', model: 'mm1', at: 0.4, does: press('#help') },
  { name: 'shapes', model: TOASTERS, at: 0.092 },
  {
    name: 'shapes_near',
    model: { ...TOASTERS, shapes: BEFORE },
    at: 0.22,
    settings: { theme: 'light' },
    does: async (page, file) => {
      await newShapes(page, file);
      await near(255, 255)(page);
    },
  },
  // Through glass, with bars that grow and light that follows a motion.
  { name: 'shapes_glass', model: TOASTERS, at: 0.434, does: near(432, 352, -1250) },
  // A breakdown and a planned stop of one press, each with its name (ADR-0067).
  { name: 'stops', model: STOPS, at: 0.6583, does: press('.station') },
  {
    name: 'stops_planned',
    model: STOPS,
    at: 0.3086,
    settings: { theme: 'light', language: 'de' },
    does: press('.station'),
  },
  // The fitter clears a jam at one machine while the other waits for them (ADR-0068).
  { name: 'people', model: PEOPLE, at: 0.548, does: press('text=press-b') },
  {
    name: 'people_group',
    model: PEOPLE,
    at: 0.548,
    settings: { theme: 'light', language: 'de' },
    does: press('text=fitters'),
  },
  // A station waits for a pallet: all are with parts or on their way back (ADR-0069).
  { name: 'equipment', model: EQUIPMENT, at: 0.5521, does: press('text=load') },
  {
    name: 'equipment_group',
    model: EQUIPMENT,
    at: 0.5521,
    settings: { theme: 'light', language: 'de' },
    does: press('text=pallets'),
  },
  // The orders at the end of the run, and the moment at which the late one was complete.
  {
    name: 'orders',
    model: ORDERS,
    at: 0.1,
    settings: { theme: 'light', language: 'de' },
    does: async (page) => {
      await page.click('.orders button.entry');
      await page.locator('.orders').evaluate((list) => {
        list.scrollIntoView();
      });
    },
  },
  // The results at the end of a run: of the line with its shifts, and of a station with a stop that never came.
  {
    name: 'results',
    model: RESULTS,
    at: 0.3,
    height: 1000,
    settings: { theme: 'light', language: 'de' },
    does: async (page) => {
      await page.locator('.results').evaluate((list) => {
        list.scrollIntoView();
      });
    },
  },
  {
    name: 'results_station',
    model: RESULTS,
    at: 0.3,
    height: 1000,
    does: async (page) => {
      await page.click('.station');
      await page.locator('.results').evaluate((list) => {
        list.scrollIntoView();
      });
    },
  },
  // What to change first, with its place in the line and beside it; and what the runs show of it (ADR-0071).
  { name: 'first', model: EQUIPMENT, explain: true, at: 0.5, does: stand },
  {
    name: 'first_far',
    model: EQUIPMENT,
    explain: true,
    at: 0.5,
    does: async (page) => {
      await stand(page);
      await near(312, 276, 700)(page);
    },
  },
  {
    name: 'first_evidence',
    model: EQUIPMENT,
    explain: true,
    at: 0.5,
    settings: { theme: 'light', language: 'de' },
    does: async (page) => {
      await stand(page);
      await page.click('.first .station');
    },
  },
  // How well it fits what was measured: of the line with its marks, and of a station (ADR-0078).
  { name: 'fit', model: REJECTED, at: 0.3, height: 800 },
  {
    name: 'fit_station',
    model: REJECTED,
    at: 0.3,
    height: 800,
    settings: { theme: 'light', language: 'de' },
    does: press('.fit button.entry:has-text("weld")'),
  },
  // What each stop of a day cost; and the day without one of them (ADR-0077).
  {
    name: 'day',
    model: YESTERDAY,
    at: 0,
    height: 800,
    does: async (page) => {
      await page.click('.costs .stop:has([data-stop="6"]) .station');
      await page.click('#panel button:has-text("Whole line")');
      // They would be of all the days that were played.
      if ((await page.locator('.results:visible').count()) > 0) throw new Error('the results of the run are shown');
    },
  },
  // The list of stops under a finger: each row and each box in reach.
  {
    name: 'phone_day',
    model: YESTERDAY,
    at: 0,
    width: 390,
    height: 780,
    touch: true,
    does: async (page) => {
      // To the start of a stop: until then it plays.
      await page.tap('.costs .stop:has([data-stop="6"]) .station');
      await page.tap('#panel button:has-text("Whole line")');
      await page
        .locator('.costs .stop')
        .first()
        .evaluate((stop) => {
          stop.scrollIntoView();
        });
    },
  },
  {
    name: 'day_without',
    model: YESTERDAY,
    at: 0,
    height: 800,
    settings: { theme: 'light', language: 'de' },
    does: async (page) => {
      await byKeys(page, 7, 5);
      await without(6)(page);
    },
  },
  {
    name: 'broken',
    model: { text: 'format: "1.0"\nmodel: {name: broken, seed: 1}\ncomponents:\n  - {id: a, type: Machin}\n' },
    at: null,
  },
];

/**
 * What a picture may differ by before it counts as another: a channel of a pixel, and the part of the pixels. That is 29
 * of them; the sign of one station's state has about 55.
 */
const CHANNEL = 32;
const PART = 0.00005;
/** What drawing may cost more, as a part. */
const MORE = 0.1;

interface Taken {
  readonly webp: string;
  readonly work: string;
}

interface Work {
  readonly whole: boolean;
  readonly size: { readonly width: number; readonly height: number };
  readonly calls: number;
  readonly boxes: number;
  readonly bytes: number;
  readonly pixels: readonly number[];
}

const sleep = async (milliseconds: number): Promise<void> => {
  await new Promise((resolve) => setTimeout(resolve, milliseconds));
};

async function take(browser: Browser, picture: Picture): Promise<Taken> {
  const { width = 960, height = 600, touch = false, settings = {} } = picture;
  const { at } = picture;
  const use = async (url: string, file: string): Promise<Taken> => {
    const context = await browser.newContext({
      viewport: { width, height },
      hasTouch: touch,
      isMobile: touch,
      locale: 'en',
      reducedMotion: 'no-preference',
    });
    const page = await context.newPage();
    const wrong: string[] = [];
    page.on('pageerror', (error) => wrong.push(String(error)));
    page.on('console', (message) => {
      if (message.type() === 'error') wrong.push(message.text());
    });
    page.on('request', (request) => {
      if (!request.url().startsWith(url) && !request.url().startsWith('data:')) wrong.push(`asks ${request.url()}`);
    });
    await page.addInitScript((kept) => {
      for (const [name, value] of Object.entries(kept)) localStorage.setItem(`taktsim.${name}`, value);
    }, settings);
    // The clock of the page runs on until it is held, and it cannot be held at a moment that is over: a minute is enough
    // for a machine that is busy, and it is skipped, not waited for.
    await page.clock.install({ time: 0 });
    await page.clock.pauseAt(61_000);
    await page.goto(`${url}?measure`);
    const measured = page.locator('#measured');
    const drawn = async (): Promise<Work | null> => {
      const said = await measured.getAttribute('data-work');
      return said === null ? null : (JSON.parse(said) as Work);
    };
    // Until the whole run is there, or what is wrong with the model.
    let work = await drawn();
    for (let turn = 0; at === null ? await page.locator('#notice').isHidden() : work?.whole !== true; turn++) {
      if (turn > 3000) throw new Error(`${picture.name}: nothing arrives`);
      await page.clock.runFor(17);
      work = await drawn();
      await sleep(10);
    }
    await picture.does?.(page, file);
    // Until it stands still, at its size: the browser tells the page of a new one when it has drawn it, however long that
    // takes, and the view glides there.
    const stage = page.locator('#stage');
    const fits = async (): Promise<boolean> => {
      const [size, box] = [(await drawn())?.size, await stage.boundingBox()];
      if (at === null) return true;
      if (Math.abs(size!.width - box!.width) >= 1 || Math.abs(size!.height - box!.height) >= 1) return false;
      // The strip gets another width when the clock or the names beside it get wider.
      return page
        .locator('#time canvas')
        .evaluate((strip: HTMLCanvasElement) => Math.abs(strip.width - strip.getBoundingClientRect().width) < 1);
    };
    await measured.evaluate((element: HTMLElement) => {
      element.style.visibility = 'hidden';
    });
    let png: Buffer = Buffer.alloc(0);
    for (let turn = 0, still = false; !still; turn++) {
      if (turn > 50) throw new Error(`${picture.name}: the page does not come to rest`);
      await sleep(50);
      await page.clock.runFor(1500);
      const next = await page.screenshot({ caret: 'hide' });
      still = next.equals(png) && (await fits());
      png = next;
    }
    work = await drawn();
    if (wrong.length > 0) throw new Error(`${picture.name}: ${wrong.join('; ')}`);
    await context.close();
    const cost = work === null ? '' : [work.calls, work.boxes, work.bytes, ...work.pixels].join(' ');
    return { webp: await smaller(browser, png), work: cost };
  };
  const model = typeof picture.model === 'function' ? picture.model() : picture.model;
  return at === null ? view(model, use) : view(model, use, moment(model, at), picture.explain);
}

/** The picture as the repository keeps it: a tenth of the size, and the same for the same picture. */
async function smaller(browser: Browser, png: Buffer): Promise<string> {
  return onPage(browser, async (page) =>
    page.evaluate(
      async (url) => {
        const image = await createImageBitmap(await (await fetch(url)).blob());
        const canvas = document.createElement('canvas');
        [canvas.width, canvas.height] = [image.width, image.height];
        canvas.getContext('2d')!.drawImage(image, 0, 0);
        return canvas.toDataURL('image/webp', 0.8);
      },
      `data:image/png;base64,${png.toString('base64')}`,
    ),
  );
}

/** The part of the pixels that differ. */
async function difference(browser: Browser, one: string, other: string): Promise<number> {
  return onPage(browser, async (page) =>
    page.evaluate(
      async ([urls, channel]) => {
        const [a, b] = await Promise.all(
          urls.map(async (url) => {
            const image = await createImageBitmap(await (await fetch(url)).blob());
            const context = new OffscreenCanvas(image.width, image.height).getContext('2d')!;
            context.drawImage(image, 0, 0);
            return context.getImageData(0, 0, image.width, image.height);
          }),
        );
        if (a!.width !== b!.width || a!.height !== b!.height) return 1;
        let differ = 0;
        for (let i = 0; i < a!.data.length; i += 4)
          if ([0, 1, 2].some((c) => Math.abs(a!.data[i + c]! - b!.data[i + c]!) > channel)) differ++;
        return (differ * 4) / a!.data.length;
      },
      [[one, other], CHANNEL] as const,
    ),
  );
}

async function onPage<T>(browser: Browser, use: (page: Page) => Promise<T>): Promise<T> {
  const page = await browser.newPage();
  try {
    return await use(page);
  } finally {
    await page.close();
  }
}

const DATA = 'data:image/webp;base64,';
const COSTS = join(PICTURES, 'work.txt');

function costs(): Map<string, string> {
  try {
    const lines = readFileSync(COSTS, 'utf8').split('\n').slice(1);
    return new Map(
      lines.filter((line) => line !== '').map((line) => [line.split(' ')[0]!, line.replace(/^\S+ */, '')]),
    );
  } catch {
    return new Map();
  }
}

/** What costs more than it may, or is not told, in words. */
function dearer(before: string, now: string): string[] {
  const [a, b] = [before, now].map((one) => (one === '' ? [] : one.split(' ').map(Number))) as [number[], number[]];
  const name = (i: number): string => ['calls', 'boxes', 'bytes'][i] ?? `pixels of pass ${String(i - 2)}`;
  // One that is missing, or none where there were some: the page no longer tells it.
  const wrong = (value: number, known: number): boolean => !(value <= known * (1 + MORE)) || (value === 0 && known > 0);
  return Array.from({ length: Math.max(a.length, b.length) }, (_, i) => i).flatMap((i) => {
    const [known, value] = [a[i] ?? 0, b[i] ?? NaN];
    return wrong(value, known) ? [`${name(i)} ${String(known)} to ${String(value)}`] : [];
  });
}

const words = process.argv.slice(2);
const update = words.includes('--update');
const onlyWork = words.includes('--work');
const to = words.includes('--to') ? words[words.indexOf('--to') + 1]! : null;
const names = words.filter((word, i) => !word.startsWith('--') && words[i - 1] !== '--to');
const chosen = ALL.filter(({ name }) => names.length === 0 || names.includes(name));
const known = costs();
const failures: string[] = [];
const unknown = names.filter((name) => !ALL.some((picture) => picture.name === name));
if (unknown.length > 0) {
  console.error(`no such picture: ${unknown.join(', ')}`);
  process.exit(2);
}
// A picture that nobody takes any more checks nothing.
const kept = [...known.keys(), ...readdirSync(PICTURES).filter((file) => file.endsWith('.webp'))];
const stale = kept.filter((name) => !ALL.some((picture) => picture.name === name.replace(/\.webp$/, '')));
if (!update && stale.length > 0) failures.push(`no longer taken, yet kept: ${stale.join(', ')}`);
/** Takes one picture and compares it, or keeps it. */
async function check(browser: Browser, picture: Picture): Promise<void> {
  const { name } = picture;
  const { webp, work } = await take(browser, picture);
  const file = join(PICTURES, `${name}.webp`);
  const bytes = Buffer.from(webp.slice(DATA.length), 'base64');
  let before: string | null = null;
  try {
    before = DATA + readFileSync(file, 'base64');
  } catch {
    // A new picture.
  }
  const part = onlyWork || before === webp ? 0 : before === null ? 1 : await difference(browser, before, webp);
  const more = dearer(known.get(name) ?? '', work);
  const said = onlyWork
    ? `${name}: only what it costs is compared`
    : `${name}: ${(part * 100).toFixed(3)} % of the pixels differ`;
  if (update) {
    // One that looks the same stays, so that a commit holds only what has changed.
    if (part > PART) writeFileSync(file, bytes);
    known.set(name, work);
  } else if (part > PART || more.length > 0) {
    failures.push(before === null ? `${name}: a new picture` : [said, ...more].join('; '));
    if (to !== null) {
      mkdirSync(to, { recursive: true });
      writeFileSync(join(to, `${name}.webp`), bytes);
    }
  }
  console.log(said);
}

const queue = [...chosen];
const notTaken: string[] = [];
await Promise.all(
  Array.from({ length: 4 }, async () => {
    for (let picture = queue.shift(); picture !== undefined; picture = queue.shift()) {
      // A browser each: all pages of one share what draws for them. While the clock of the 500 stations runs, that has
      // so many pictures to draw without a graphics card that a click on another page waits for half a minute.
      const browser = await browse();
      try {
        await check(browser, picture);
      } catch (error) {
        // The others are still worth taking.
        notTaken.push(`${picture.name}: ${error instanceof Error ? error.message : String(error)}`);
        console.log(notTaken.at(-1));
      } finally {
        await browser.close();
      }
    }
  }),
);

if (update) {
  const lines = ALL.map(({ name }) => `${name} ${known.get(name) ?? ''}`.trimEnd());
  writeFileSync(COSTS, ['# picture, draw calls, boxes, bytes sent, pixels of each pass', ...lines, ''].join('\n'));
} else if (failures.length > 0) {
  console.error(`\nNot as in viewer/pictures:\n  ${failures.join('\n  ')}`);
  console.error('If that is meant: npm run pictures -- --update, look at each picture, and commit them.');
  process.exitCode = 1;
}
if (notTaken.length > 0) {
  console.error(`\nNot taken:\n  ${notTaken.join('\n  ')}`);
  process.exitCode = 1;
}
