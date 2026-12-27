// How soon the page shows an edited model, and that the view and the moment stay (spec §11, v0.4): `npm run follow`.
// Then whether a page that `taktsim view --save` wrote plays from the disk (ADR-0072).
// With the real program, each reference model in turn, in a browser without a graphics card.
import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import type { Browser, Page } from 'playwright';
import { browse, MODELS, referenceModels, saved, view } from './program.ts';

/** From saving the file to the new drawing, in milliseconds. */
const LIMIT = 1000;
/** A machine that others use too can be slow for a moment. So the quickest of up to so many tries counts, never a mean. */
const TRIES = 3;
/** Up to this length of a run, in seconds, the moment comes back with the drawing; in a longer one a little later. */
const SHIFT = 8 * 3600;

/** What must not change: the clock, and where on the screen the components stand. */
const standing = (page: Page): Promise<{ clock: string; labels: string }> =>
  page.evaluate(() => ({
    clock: document.getElementById('clock')!.textContent,
    // Where each name was put, in whole pixels. A name outside the view is hidden, or has not been made yet.
    labels: [...document.querySelectorAll<HTMLElement>('#labels .label:not([hidden])')]
      .map((label) => `${label.textContent}: ${label.style.transform}`)
      .sort()
      .join('\n'),
  }));

/** Whether the same names stand in the same places. The view glides to rest, so the last pixel may still come. */
function samePlaces(before: string, after: string): boolean {
  const places = (labels: string): number[] => (labels.match(/-?\d+(?=px)/g) ?? []).map(Number);
  const [was, is] = [places(before), places(after)];
  const names = (labels: string): string => labels.replaceAll(/-?\d+px/g, '');
  return names(before) === names(after) && was.every((at, i) => Math.abs(at - is[i]!) <= 1);
}

/** Waits until nothing on the page moves any more. */
async function settled(page: Page): Promise<{ clock: string; labels: string }> {
  let before = await standing(page);
  for (let tries = 0; tries < 50; tries++) {
    await page.waitForTimeout(200);
    const now = await standing(page);
    if (now.clock === before.clock && now.labels === before.labels) return now;
    before = now;
  }
  throw new Error('the page does not come to rest');
}

async function follow(browser: Browser, name: string): Promise<{ took: number; wrong: string[] }> {
  const text = readFileSync(join(MODELS, `${name}.yaml`), 'utf8');
  // Another name is shown at once and moves no station.
  const edited = text.replace(/(\bname: *)([\w-]+)/, '$1$2-edited');
  if (edited === text) throw new Error(`${name}: no name to change`);
  return view({ text }, async (url, file) => {
    const page = await browser.newPage({ viewport: { width: 1280, height: 800 } });
    const wrong: string[] = [];
    try {
      page.on('pageerror', (error) => wrong.push(error.message));
      await page.goto(url);
      await page.waitForFunction(() => document.getElementById('clock')!.textContent > '00:00:20');
      await page.keyboard.press('Space');
      const strip = page.locator('#time');
      const length = Number(await strip.getAttribute('aria-valuemax'));
      const { width, height } = (await strip.boundingBox())!;
      // Late in the run, where the engine has the most to do before it is there again.
      if (length <= SHIFT) await strip.click({ position: { x: width * 0.95, y: height / 2 } });
      const whole = await settled(page);
      // The free floor in the corner: the hand moves the view, and the wheel brings it nearer.
      await page.mouse.move(40, 660);
      await page.mouse.down();
      await page.mouse.move(150, 600, { steps: 5 });
      await page.mouse.up();
      await page.mouse.wheel(0, -200);
      const before = await settled(page);
      if (samePlaces(whole.labels, before.labels)) wrong.push('the hand did not move the view');

      // The names say what every component does: once they are the same, the moment is back.
      const shown = page.waitForFunction(
        (names) =>
          document.getElementById('name')!.textContent.endsWith('-edited') &&
          (names === null ||
            [...document.querySelectorAll('#labels .label:not([hidden])')]
              .map((label) => label.textContent)
              .sort()
              .join('\n') === names),
        length <= SHIFT ? before.labels.replaceAll(/: translate.*/g, '') : null,
      );
      const saved = performance.now();
      writeFileSync(file, edited);
      await shown;
      const took = performance.now() - saved;
      const after = await settled(page);
      if (after.clock !== before.clock) wrong.push(`the clock went from ${before.clock} to ${after.clock}`);
      if (!samePlaces(before.labels, after.labels))
        wrong.push(`the edit moved the view:\n${before.labels}\nto\n${after.labels}`);
      return { took, wrong };
    } finally {
      await page.close();
    }
  });
}

/** What is wrong with a saved page: it plays, asks nobody for anything, and its button changes how it looks. */
async function alone(browser: Browser, name: string): Promise<string[]> {
  return saved(name, async (url) => {
    const page = await browser.newPage({ viewport: { width: 1280, height: 800 } });
    const wrong: string[] = [];
    try {
      page.on('pageerror', (error) => wrong.push(error.message));
      // Such as a recording that cannot be read to its end.
      page.on('console', (said) => {
        if (said.text().startsWith('taktsim view:')) wrong.push(said.text());
      });
      page.on('request', (request) => {
        const asked = request.url();
        if (!request.isNavigationRequest() && !/^(data|blob):/.test(asked))
          wrong.push(`the saved page asks for ${asked}`);
      });
      await page.goto(url);
      await page.waitForFunction(() => document.getElementById('clock')!.textContent > '00:00:20');
      await page.waitForFunction(() => document.querySelector('#labels .label:not([hidden])') !== null);
      const floor = (): Promise<string> => page.evaluate(() => getComputedStyle(document.body).backgroundColor);
      const before = await floor();
      await page.click('#theme');
      if ((await floor()) === before) wrong.push('the button for the light look changes nothing');
    } catch (error) {
      wrong.push(String(error));
    } finally {
      await page.close();
    }
    return wrong;
  });
}

/** Any model will do: what differs is the page, not the line. */
const SAVED = 'paced_line';

const browser = await browse();
// All of them, or those named on the command line.
const queue = process.argv.length > 2 ? process.argv.slice(2) : referenceModels();
const failed: string[] = [];
await Promise.all(
  // Two at a time: more would measure how they get in each other's way.
  Array.from({ length: 2 }, async () => {
    for (let name = queue.shift(); name !== undefined; name = queue.shift()) {
      const times: number[] = [];
      const wrong: string[] = [];
      do {
        const tried = await follow(browser, name);
        times.push(tried.took);
        wrong.push(...tried.wrong);
      } while (wrong.length === 0 && times.at(-1)! > LIMIT && times.length < TRIES);
      console.log(`${name.padEnd(28)} ${times.map((took) => `${took.toFixed(0).padStart(5)} ms`).join(', then')}`);
      if (Math.min(...times) > LIMIT) wrong.push(`the edit took more than ${String(LIMIT)} ms each time`);
      for (const one of wrong) console.error(`  ${name}: ${one}`);
      failed.push(...wrong);
    }
  }),
);
const wrong = await alone(browser, SAVED);
console.log(`${SAVED.padEnd(28)} saved as a page: ${wrong.length === 0 ? 'it plays' : 'wrong'}`);
for (const one of wrong) console.error(`  ${SAVED}, saved: ${one}`);
failed.push(...wrong);
await browser.close();
if (failed.length > 0) process.exitCode = 1;
