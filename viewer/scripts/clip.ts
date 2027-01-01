// The moving picture of the toaster line at the top of the README, recorded from a real screen: whole line, a winder
// breaks down and is repaired, the robot, the toast, whole line again.
//
//   node scripts/clip.ts preview <folder>   stills of the scene without a screen, to check the way of the camera
//   node scripts/clip.ts record <video>     plays the scene full screen for a minute and records the screen
//   node scripts/clip.ts encode <video>     writes docs/assets/toaster-line.avif, .webp and -still.webp
//
// TAKTSIM is the program, best the last release. To record it needs gpu-screen-recorder; SCREEN is the screen's name
// there, if there are several. The screen has to be 16:10: the pictures have that shape, and nothing is cut off.
// CHROMIUM is a browser of the system in place of Playwright's. All that is on the screen gets into the video: switch
// notifications off, and look at the whole of it before you commit what is made of it. To encode it needs ffmpeg with
// libsvtav1 and libwebp.
import { execFileSync, spawn } from 'node:child_process';
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium } from 'playwright';
import type { BrowserContext, Page } from 'playwright';
import { view } from './program.ts';

const path = (relative: string): string => fileURLToPath(new URL(relative, import.meta.url));
const example = (file: string): string =>
  readFileSync(path(`../../benchmarks/try-it/toasters/toaster-line${file}`), 'utf8');

/**
 * In seconds of the run: the winder breaks down at 8104, the fitter is there at 8142, and it runs again at 8153. A change
 * of the model moves this: `taktsim trace query` finds it again, with the filter `component == 'wind' and message ==
 * 'failure'`, and the stills of the preview show whether it fits.
 */
const START = 8036;
const SPEED = 10;

/**
 * Where the camera is: when, in seconds of the clip, and what is in the middle. The size is how much of the picture's
 * width the line's own, from press to pack, would take; right and up move the picture by parts of its width.
 */
type Place = readonly [at: number, name: string, size: number, right: number, up: number];
const ALL = ['all', 0, 0, 0] as const;
const WINDER = ['wind', 7.2, 0.02, -0.19] as const;
const ROBOT = ['assemble', 7.2, 0.08, 0.255] as const;
const TOAST = ['heat_run', 7.2, 0.06, 0.02] as const;
const WAY: readonly Place[] = [
  [0, ...ALL],
  [1.6, ...ALL],
  [4.6, ...WINDER],
  [12.4, ...WINDER],
  [14.4, ...ROBOT],
  [17.2, ...ROBOT],
  [19.2, ...TOAST],
  [22.6, ...TOAST],
  [25.2, ...ALL],
  [26.5, ...ALL],
];
const LASTS = WAY.at(-1)![0];
/** The stations that the way is measured by. */
const STATIONS = ['press', 'pack', 'wind', 'assemble', 'heat_run'];

const system = process.env['CHROMIUM'];
const BROWSER = system === undefined ? {} : { executablePath: system };

/** In the video: the line plays just before this second, after the recorder and the first view have settled. */
const FROM = 4;
/** In the clip: the second of the still picture, for those who asked for less movement. */
const STILL = 10.9;

/** What the page has for this script while the camera moves. */
interface Moving {
  finished?: boolean;
  drawn?: number[];
}

/** Lets so much time pass: really, or on the held clock of the preview. */
type Pass = (ms: number) => Promise<void>;
type Spot = readonly [x: number, y: number];

/** The presentation view at the speed of the clip, without a pointer. */
async function present(page: Page, url: string, pass: Pass): Promise<void> {
  await page.addInitScript(() => {
    localStorage.setItem('taktsim.theme', 'dark');
    localStorage.setItem('taktsim.language', 'en');
  });
  await page.goto(url);
  await pass(3000);
  await page.evaluate((speed) => {
    document.querySelector<HTMLElement>(`#speeds button[value="${String(speed)}"]`)!.click();
    document.querySelector<HTMLElement>('#present')!.click();
    // The page allows no style element.
    const quiet = new CSSStyleSheet();
    quiet.replaceSync('* { cursor: none !important } #hands #leave { visibility: hidden }');
    document.adoptedStyleSheets = [quiet];
  }, SPEED);
  await pass(1500);
}

/** Where the stations are in the picture of the whole line. Names show only from nearer, so it looks around first. */
async function find(page: Page, pass: Pass): Promise<Record<string, Spot>> {
  const NEAR = 3;
  const { width, height } = (await page.locator('#stage').boundingBox())!;
  const look = async (x: number, y: number): Promise<Map<string, Spot>> => {
    await page.evaluate(
      ([x, y, near]) => {
        const stage = document.querySelector('#stage')!;
        const { left, top } = stage.getBoundingClientRect();
        const turn = { clientX: left + x, clientY: top + y, deltaY: -Math.log(near) / 0.0016 };
        stage.dispatchEvent(new WheelEvent('wheel', { ...turn, bubbles: true, cancelable: true }));
      },
      [x, y, NEAR] as const,
    );
    await pass(1000);
    const seen = await page.evaluate(() => {
      const stage = document.querySelector('#stage')!.getBoundingClientRect();
      return [...document.querySelectorAll<HTMLElement>('.label')]
        .filter((label) => !label.hidden && label.style.visibility !== 'hidden')
        .map((label) => {
          const box = label.getBoundingClientRect();
          const name = label.querySelector('b')!.textContent;
          return [name, box.x + box.width / 2 - stage.x, box.y - stage.y] as const;
        });
    });
    await page.keyboard.press('f');
    await pass(700);
    return new Map(seen.map(([name, sx, sy]) => [name, [x + (sx - x) / NEAR, y + (sy - y) / NEAR]]));
  };
  const spots = new Map<string, Spot>();
  // These places together show the whole picture, edges included.
  for (const px of [0.5, 0.98, 0.02])
    for (const py of [0.5, 0.02, 0.98]) {
      if (STATIONS.every((name) => spots.has(name))) continue;
      for (const [name, spot] of await look(Math.round(width * px), Math.round(height * py)))
        if (!spots.has(name)) spots.set(name, spot);
    }
  // At an edge the page moves a name to keep it in the picture, so look again with each in the middle.
  for (const name of STATIONS) {
    const spot = spots.get(name);
    if (spot === undefined) throw new Error(`${name} was not found among ${[...spots.keys()].join(', ')}`);
    const middle = (size: number, at: number): number => Math.round((NEAR * at - size / 2) / (NEAR - 1));
    const again = (await look(middle(width, spot[0]), middle(height, spot[1]))).get(name);
    if (again !== undefined) spots.set(name, again);
  }
  return Object.fromEntries(spots);
}

/** Starts the line and the way of the camera, in the page, so that each of its pictures has a step of its own. */
async function move(page: Page, spots: Record<string, Spot>): Promise<void> {
  await page.evaluate(
    async ([way, spots]) => {
      interface View {
        readonly x: number;
        readonly y: number;
        readonly s: number;
      }
      const stage = document.querySelector('#stage')!;
      const { left, top, width: w, height: h } = stage.getBoundingClientRect();
      const spot = (name: string): Spot => spots[name]!;
      const unit = Math.hypot(spot('pack')[0] - spot('press')[0], spot('pack')[1] - spot('press')[1]);
      const places = way.map(([t, name, size, right, up]) => {
        if (name === 'all') {
          // The line alone, without the people's place above it.
          const ends = ['press', 'wind', 'pack', 'assemble'].map(spot);
          const [xs, ys] = [ends.map(([x]) => x), ends.map(([, y]) => y)];
          const [west, east, low, high] = [Math.min(...xs), Math.max(...xs), Math.min(...ys), Math.max(...ys)];
          const s = Math.min((w * 0.84) / (east - west), (h * 0.74) / (high - low));
          return { t, s, x: (west + east) / 2, y: (low + high) / 2 - (0.02 * h) / s };
        }
        const s = (size * w) / unit;
        return { t, s, x: spot(name)[0] + (right * w) / s, y: spot(name)[1] - (up * w) / s };
      });
      // The way from one view to another that looks steadiest: far enough out to see where it goes (van Wijk, Nuij 2003).
      const between = (a: View, b: View, part: number): View => {
        const rho = 1.25;
        const [wa, wb] = [w / a.s, w / b.s];
        const far = Math.hypot(b.x - a.x, b.y - a.y);
        const turn = (from: number, sign: number): number => {
          const v = (wb * wb - wa * wa + sign * rho ** 4 * far * far) / (2 * from * rho * rho * far);
          return Math.log(Math.sqrt(v * v + 1) - v);
        };
        const [r0, r1] = [turn(wa, 1), turn(wb, -1)];
        const at = part * (r1 - r0);
        const along = (wa * (Math.cosh(r0) * Math.tanh(at + r0) - Math.sinh(r0))) / (rho * rho) / far;
        const s = (a.s * Math.cosh(at + r0)) / Math.cosh(r0);
        return { x: a.x + (b.x - a.x) * along, y: a.y + (b.y - a.y) * along, s };
      };
      const ease = (p: number): number => p * p * p * (p * (6 * p - 15) + 10);
      const zoom = (x: number, y: number, factor: number): void => {
        const turn = { clientX: left + x, clientY: top + y, deltaY: -Math.log(factor) / 0.0016 };
        stage.dispatchEvent(new WheelEvent('wheel', { ...turn, bubbles: true, cancelable: true }));
      };
      let now: View = { x: w / 2, y: h / 2, s: 1 };
      // A step as two turns of the wheel: one in the middle, and one back around the point that brings the right place
      // there.
      const MORE = 1.05;
      const go = (to: View): void => {
        zoom(Math.round(w / 2), Math.round(h / 2), (to.s / now.s) * MORE);
        const s = to.s * MORE;
        const x = Math.round(w / 2 + ((to.x - now.x) * s) / (1 - MORE));
        const y = Math.round(h / 2 + ((to.y - now.y) * s) / (1 - MORE));
        zoom(x, y, 1 / MORE);
        // Whole pixels only: the next step makes up for what this one missed.
        now = { s: to.s, x: now.x + ((x - w / 2) * (1 - MORE)) / s, y: now.y + ((y - h / 2) * (1 - MORE)) / s };
      };
      go(places[0]!);
      await new Promise((resolve) => setTimeout(resolve, 1500));
      document.querySelector<HTMLElement>('#play')!.click();
      const began = performance.now();
      const drawn: number[] = [];
      Object.assign(window, { drawn });
      let rested = 0;
      const step = (): void => {
        drawn.push(performance.now());
        const t = (performance.now() - began) / 1000;
        const i = places.findLastIndex((place) => place.t <= t);
        const [a, b] = [places[i]!, places[i + 1]];
        if (b === undefined) {
          Object.assign(window, { finished: true });
          return;
        }
        // Once there the camera rests: corrections of less than a pixel would make the picture tremble.
        if (a.x !== b.x || a.y !== b.y || a.s !== b.s) go(between(a, b, ease((t - a.t) / (b.t - a.t))));
        else if (rested !== i) {
          rested = i;
          go(a);
        }
        requestAnimationFrame(step);
      };
      requestAnimationFrame(step);
    },
    [WAY, spots] as const,
  );
}

async function preview(url: string, folder: string): Promise<void> {
  mkdirSync(folder, { recursive: true });
  const browser = await chromium.launch(BROWSER);
  try {
    const page = await browser.newPage({ viewport: { width: 960, height: 600 } });
    // The clock is held, so that the stills are a second apart however slowly the machine draws.
    await page.clock.install({ time: 0 });
    await page.clock.pauseAt(1000);
    const pass = async (ms: number): Promise<void> => {
      for (let done = 0; done < ms; done += 50) {
        await page.clock.runFor(50);
        // The run comes from the server, in real time.
        await new Promise((resolve) => setTimeout(resolve, 5));
      }
    };
    await present(page, url, pass);
    const moving = move(page, await find(page, pass));
    await pass(1500);
    await moving;
    for (let t = 0; t < LASTS; t++) {
      await page.screenshot({ path: join(folder, `${String(t).padStart(2, '0')}.png`) });
      await pass(1000);
    }
  } finally {
    await browser.close();
  }
}

/** A browser of its own over the whole screen, the page at 150 %: names stay readable in the README. */
async function fullScreen(profile: string): Promise<BrowserContext> {
  mkdirSync(join(profile, 'Default'));
  const zoom = { partition: { default_zoom_level: { x: Math.log(1.5) / Math.log(1.2) } } };
  writeFileSync(join(profile, 'Default', 'Preferences'), JSON.stringify(zoom));
  const wayland = process.env['WAYLAND_DISPLAY'] !== undefined;
  const context = await chromium.launchPersistentContext(profile, {
    headless: false,
    viewport: null,
    ...BROWSER,
    // Without the sandbox, or under the switch for automation, the browser shows a bar above the page.
    chromiumSandbox: true,
    ignoreDefaultArgs: ['--enable-automation'],
    // Through X11 a screen with a scale would be drawn small and made larger.
    args: ['--hide-crash-restore-bubble', ...(wayland ? ['--ozone-platform=wayland'] : [])],
  });
  const page = context.pages()[0]!;
  const wire = await context.newCDPSession(page);
  const { windowId } = await wire.send('Browser.getWindowForTarget');
  await wire.send('Browser.setWindowBounds', { windowId, bounds: { windowState: 'fullscreen' } });
  return context;
}

async function record(url: string, video: string): Promise<void> {
  const profile = mkdtempSync(join(tmpdir(), 'taktsim-clip-'));
  try {
    const context = await fullScreen(profile);
    try {
      const page = context.pages()[0]!;
      const pass = async (ms: number): Promise<void> => page.waitForTimeout(ms);
      await pass(1500);
      await present(page, url, pass);
      const spots = await find(page, pass);
      const screen = ['-w', process.env['SCREEN'] ?? 'screen', '-cursor', 'no', '-o', video];
      const quality = ['-f', '90', '-fm', 'cfr', '-k', 'hevc', '-q', 'ultra', '-cr', 'full'];
      const recorder = spawn('gpu-screen-recorder', [...screen, ...quality], { stdio: 'inherit' });
      const ended = new Promise((resolve, reject) => {
        recorder.on('exit', resolve);
        recorder.on('error', reject);
      });
      // Also heard where it is awaited below, but it may fail before.
      ended.catch(() => undefined);
      await pass(2500);
      if (recorder.exitCode !== null || recorder.pid === undefined) throw new Error('the screen recorder has ended');
      try {
        await move(page, spots);
        await page.waitForFunction(() => (window as Moving).finished, undefined, { timeout: 60_000 });
        await pass(700);
      } finally {
        recorder.kill('SIGINT');
        await ended;
      }
      const drawn = await page.evaluate(() => (window as Moving).drawn!);
      const gaps = drawn.slice(1).map((t, i) => t - drawn[i]!);
      const late = gaps.filter((gap) => gap > 25).length;
      console.log(`${String(gaps.length)} pictures, ${String(late)} of them over 25 ms after the one before`);
    } finally {
      await context.close();
    }
  } finally {
    rmSync(profile, { recursive: true, maxRetries: 10 });
  }
}

function encode(video: string): void {
  const ffmpeg = (from: number, lasts: number, filter: string, args: readonly string[], file: string): void => {
    const cut = ['-ss', String(from), '-t', String(lasts), '-i', video];
    const all = ['-v', 'error', '-y', ...cut, '-vf', filter, ...args, path(`../../docs/assets/toaster-line${file}`)];
    execFileSync('ffmpeg', all, { stdio: 'inherit' });
  };
  // The way ends a little before the last picture of the whole line.
  const lasts = LASTS - 0.1;
  const scale = (width: number, height: number): string => `scale=${String(width)}:${String(height)}:flags=lanczos`;
  // 10 bits a channel, or the glow of the machines falls into steps.
  const deep = `fps=30,${scale(1800, 1124)}+accurate_rnd:in_range=pc:out_range=pc,format=yuv420p10le`;
  const av1 = ['-c:v', 'libsvtav1', '-preset', '5', '-crf', '31', '-g', '300'];
  const dark = ['-svtav1-params', 'tune=0:enable-variance-boost=1:variance-boost-strength=3'];
  const bt709 = ['-colorspace', 'bt709', '-color_primaries', 'bt709', '-color_trc', 'iec61966-2-1'];
  const avif = [...av1, ...dark, '-color_range', 'pc', ...bt709, '-loop', '0', '-f', 'avif'];
  ffmpeg(FROM, lasts, deep, avif, '.avif');
  // For browsers without AVIF, and so much smaller.
  const webp = ['-c:v', 'libwebp_anim', '-quality', '45', '-compression_level', '4', '-loop', '0'];
  ffmpeg(FROM, lasts, `fps=15,${scale(900, 562)}`, webp, '.webp');
  const still = ['-frames:v', '1', '-c:v', 'libwebp', '-quality', '86'];
  ffmpeg(FROM + STILL, 1, scale(1800, 1124), still, '-still.webp');
}

const [what, where] = process.argv.slice(2);
if (where === undefined || (what !== 'preview' && what !== 'record' && what !== 'encode'))
  throw new Error('say preview <folder>, record <video> or encode <video>');
if (what === 'encode') encode(where);
else
  await view(
    { text: example('.yaml'), shapes: example('.shapes.yaml') },
    async (url) => (what === 'preview' ? preview(url, where) : record(url, where)),
    START,
  );
