// How long the page's script takes, against another build of the page on the same machine (spec §14, ADR-0062 §6): for a
// picture while a line plays, for a jump, and in long tasks while the run arrives. Nothing is drawn, so that only the
// script counts. The two pages take turns, and the quickest round of each counts: what else the machine does only ever
// makes a round slower.
//
//   node scripts/pace.ts <folder of the other build> [<model>]
//
// Fails if this page is more than a tenth slower.
import { existsSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import type { Browser } from 'playwright';
import { browse, load, view } from './program.ts';

const HERE = fileURLToPath(new URL('../../crates/taktsim-cli/viewer', import.meta.url));
const ROUNDS = 5;
/**
 * Slower than this, as a part and in milliseconds, is slower. Below the second nobody can notice it, and two runs of the
 * same page differ by as much; a picture has 16.7 ms, or 8.3 ms on a quick screen.
 */
const MORE = 0.1;
const LEAST = { picture: 0.1, jump: 1, 'long tasks': 100 } as const;

/** What one round found: of several times those of the same things in each round, of which the quickest counts. */
type Pace = Record<keyof typeof LEAST, number[]>;

/** What the measured page has in place of the browser's pictures. */
interface Pump {
  /** Runs so many tens of pictures of a 60th of a second, and tells the middle time of the script for one picture. */
  tens(count: number): number;
  /** Runs so many pictures, and tells the time of the script for all. */
  pictures(count: number): number;
  /** The time of all long tasks so far. */
  long(): number;
}

/** Runs in the page before anything of its own. */
function prepare(): void {
  let next: FrameRequestCallback[] = [];
  let now = 0;
  const real = performance.now.bind(performance);
  // Until the run is there, the page goes on by itself, by the real time.
  let held = false;
  const turn = (): void => {
    const calls = next;
    next = [];
    for (const call of calls) call(held ? now : real());
  };
  window.requestAnimationFrame = (call) => next.push(call);
  performance.now = () => (held ? now : real());
  const beat = (): void => {
    if (held) return;
    turn();
    setTimeout(beat, 16);
  };
  setTimeout(beat, 16);
  for (const name of ['drawElements', 'drawElementsInstanced', 'clear'] as const)
    WebGL2RenderingContext.prototype[name] = () => undefined;
  let long = 0;
  new PerformanceObserver((list) => {
    for (const { duration } of list.getEntries()) long += duration;
  }).observe({ type: 'longtask', buffered: true });
  const pump: Pump = {
    long: () => long,
    pictures: (count) => {
      if (!held) now = real();
      held = true;
      const from = real();
      for (let i = 0; i < count; i++) {
        now += 1000 / 60;
        turn();
      }
      return real() - from;
    },
    // The browser's clock has steps of 0.1 ms, which is what one picture takes.
    tens: (count) => {
      const times = Array.from({ length: count }, () => pump.pictures(10) / 10);
      return times.sort((a, b) => a - b)[Math.floor(count / 2)]!;
    },
  };
  Object.assign(window, { pump });
}

declare const pump: Pump;

const middle = (times: readonly number[]): number => times.toSorted((a, b) => a - b)[Math.floor(times.length / 2)]!;

/** The page says that it cannot read the recording. */
class Unreadable extends Error {}

async function round(browser: Browser, url: string, page: string): Promise<Pace> {
  const tab = await browser.newPage({ viewport: { width: 1280, height: 800 } });
  try {
    await tab.addInitScript(prepare);
    await tab.route('**/*', async (route) => {
      const path = new URL(route.request().url()).pathname;
      const file = join(page, path === '/' ? 'index.html' : path);
      if (existsSync(file)) await route.fulfill({ path: file });
      else await route.continue();
    });
    await tab.goto(url);
    const state = await tab.waitForFunction(
      () => {
        if (document.querySelector('#rows')!.childElementCount > 0) return 'shown';
        return document.querySelector('#link')!.textContent.includes('cannot read') ? 'unreadable' : null;
      },
      null,
      { timeout: 10_000 },
    );
    if ((await state.jsonValue()) === 'unreadable') throw new Unreadable();
    // The whole run is on the strip when nothing changes there any more.
    let strip = '';
    for (let same = 0; same < 4;) {
      await new Promise((resolve) => setTimeout(resolve, 100));
      const drawn = await tab.evaluate(() => document.querySelector<HTMLCanvasElement>('#time canvas')!.toDataURL());
      same = drawn === strip ? same + 1 : 0;
      strip = drawn;
      if (same === 0) await tab.keyboard.press('Home');
    }
    const long = await tab.evaluate(() => pump.long());
    const picture = await tab.evaluate(() => {
      pump.pictures(120);
      return pump.tens(60);
    });
    const { x, y, width, height } = (await tab.locator('#time').boundingBox())!;
    const jumps: number[] = [];
    for (let i = 1; i < 20; i++) {
      await tab.mouse.click(x + (width * ((i * 7) % 20)) / 20, y + height / 2);
      jumps.push(await tab.evaluate(() => pump.pictures(1)));
      await tab.evaluate(() => pump.pictures(5));
    }
    return { picture: [picture], jump: jumps, 'long tasks': [long] };
  } finally {
    await tab.close();
  }
}

const [, , other, only] = process.argv;
if (other === undefined || !existsSync(join(other, 'index.html'))) {
  console.error('usage: node scripts/pace.ts <folder of the other build of the page>');
  process.exit(2);
}
const names = Object.keys(LEAST) as (keyof Pace)[];
const slower: string[] = [];
const same = ['index.html', 'viewer.js', 'viewer.css'].every((file) =>
  readFileSync(join(other, file)).equals(readFileSync(join(HERE, file))),
);
if (same) {
  console.log('the page is the same');
  process.exit(0);
}
const browser = await browse();
await view('mm1', async (url) => {
  await round(browser, url, HERE);
  try {
    await round(browser, url, other);
  } catch (error) {
    if (!(error instanceof Unreadable)) throw error;
    // The recording has changed, and with it the page. The next change is compared again.
    console.log('::warning::the page before cannot read what this program sends: nothing is compared');
    process.exit(0);
  }
});
for (const [name, model] of [
  ['paced_line', 'paced_line'],
  ['three_level_assembly', 'three_level_assembly'],
  ['reference load', { text: load() }],
] as const)
  if (only === undefined || only === name)
    await view(model, async (url) => {
      const best = [other, HERE].map((): Pace => ({ picture: [], jump: [], 'long tasks': [] }));
      for (let i = 0; i < ROUNDS; i++)
        for (const [which, page] of [other, HERE].entries()) {
          const pace = await round(browser, url, page);
          for (const what of names)
            best[which]![what] = pace[what].map((time, k) => Math.min(time, best[which]![what][k] ?? Infinity));
        }
      for (const what of names) {
        const [before, now] = best.map((pace) => middle(pace[what])) as [number, number];
        const said = `${name}, ${what}: ${before.toFixed(3)} ms before, ${now.toFixed(3)} ms now`;
        const worse = now > before * (1 + MORE) && now - before > LEAST[what];
        if (worse) slower.push(said);
        console.log(`${said}${worse ? '  SLOWER' : ''}`);
      }
    });
await browser.close();
if (slower.length > 0) {
  console.error(`\nMore than ${String(MORE * 100)} % slower:\n  ${slower.join('\n  ')}`);
  process.exitCode = 1;
}
