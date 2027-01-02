// How soon the page shows an edited model, and that the view and the moment stay (spec §11, v0.4): `npm run follow`.
// Then whether a page that `taktsim view --save` wrote plays from the disk (ADR-0072).
// And whether the page shows what `taktsim validate` warns of, until an edit removes the cause.
// And whether its clock shows the weekday, date and time of each shift, in any time zone of the browser.
// And whether its list of orders is the one of `taktsim run`, and a click on one leads to when it was complete.
// And whether the results of each station, each kind of stop and each shift are those that `taktsim run` prints.
// And whether each value, error and verdict against measured data is the one of `taktsim calibrate` and `compare`.
// And whether a long list stays unfolded in another language.
// And whether a finger finds every button on a phone, and gets from stop to stop.
// With the real program, each reference model in turn, in a browser without a graphics card.
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import type { Browser, Page } from 'playwright';
import { parse } from 'yaml';
import { amount } from '../src/amount.ts';
import { replay } from '../src/connection.ts';
import type { LoadError } from '../src/error.ts';
import { allowedOf } from '../src/fit.ts';
import type { Check } from '../src/fit.ts';
import type { ModelDocument } from '../src/generated/model.ts';
import { moment } from '../src/format.ts';
import { seconds } from '../src/model.ts';
import { momentOf, readOrders } from '../src/orders.ts';
import type { Orders } from '../src/orders.ts';
import { BlockRecording } from '../src/recording/recording.ts';
import type { Header } from '../src/recording/recording.ts';
import { ORDER_STATES } from '../src/result.ts';
import type { OrderState, Result } from '../src/result.ts';
import { eachInside } from '../src/tracks.ts';
import { english } from '../src/words.ts';
import {
  answer,
  browse,
  calibrated,
  causing,
  fileOf,
  found,
  MEASURED,
  measuredBy,
  MODELS,
  printed,
  referenceModels,
  saved,
  view,
} from './program.ts';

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
      await page.waitForFunction(() => Number(document.getElementById('time')!.ariaValueNow) > 20);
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
  return saved(fileOf(name), async (url) => {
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
      await page.waitForFunction(() => Number(document.getElementById('time')!.ariaValueNow) > 20);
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

/** Lines with stops, without and with a date beside the clock, which takes room from the buttons. */
const STOPPING = ['paced_line', 'kinds_of_stop'];
/** Without stops. It runs for two days, and its clock counts them. */
const LONG = 'mm1_rho90';
/** From an upright phone to a tablet, in pixels. */
const WIDTHS = [360, 390, 430, 462, 480, 520, 560, 600, 638, 640, 667, 700, 720, 744, 768, 820, 900, 1024, 1180];

/** What is wrong for a finger: each button at least 44 pixels high and wide and not covered, and the steps to a stop, if any. */
async function touched(browser: Browser, name: string, stops: boolean): Promise<string[]> {
  return saved(fileOf(name), async (url) => {
    const context = await browser.newContext({
      viewport: { width: WIDTHS[0]!, height: 640 },
      hasTouch: true,
      isMobile: true,
      locale: 'de',
    });
    const page = await context.newPage();
    const wrong: string[] = [];
    try {
      await page.goto(url);
      const at = (): Promise<number> => page.evaluate(() => Number(document.getElementById('time')!.ariaValueNow));
      await page.waitForFunction(() => Number(document.getElementById('time')!.ariaValueNow) > 20);
      const bar = page.locator('#time');
      const press = async (part: number): Promise<void> => {
        const { width, height } = (await bar.boundingBox())!;
        await bar.click({ position: { x: part * (width - 1), y: height / 2 } });
        await page.waitForTimeout(400);
      };
      // At the end the clock is widest; until the run is there, a press leads less far.
      const end = Number(await bar.getAttribute('aria-valuemax'));
      for (let turn = 0; (await at()) < 0.9 * end; turn++) {
        if (turn > 50) throw new Error('the end of the run is not reached');
        await press(1);
      }
      for (const width of WIDTHS) {
        await page.setViewportSize({ width, height: 640 });
        await page.waitForFunction((wide) => document.documentElement.clientWidth === wide, width);
        // Not `innerWidth`: on a phone it grows with a page that is too wide.
        const found = await page.evaluate((screen) => {
          const small = [...document.querySelectorAll<HTMLElement>('button:not(.label), summary, .stop > label')]
            .map((button) => ({ button, box: button.getBoundingClientRect() }))
            .filter(({ button, box }) => button.offsetParent !== null && (box.width < 43.9 || box.height < 43.9))
            .map(
              ({ button, box }) => `${button.id || button.textContent} is ${String(box.width)} x ${String(box.height)}`,
            );
          const wide = document.documentElement.scrollWidth;
          const out = [...document.querySelectorAll('footer button, footer output, #since')]
            .filter((part) => part.getBoundingClientRect().right > screen)
            .map((part) => `${part.id} reaches out of the screen`);
          // Where a finger lands in its middle, the button itself is.
          const covered = [...document.querySelectorAll<HTMLElement>('header button, footer button')]
            .filter((button) => button.offsetParent !== null)
            .filter((button) => {
              const box = button.getBoundingClientRect();
              const hit = document.elementFromPoint(box.x + box.width / 2, box.y + box.height / 2);
              return !button.contains(hit);
            })
            .map((button) => `${button.id || button.textContent} is covered`);
          return [...small, ...covered, ...out, ...(wide > screen ? [`the page is ${String(wide)} wide`] : [])];
        }, width);
        wrong.push(...found.map((one) => `${String(width)} wide: ${one}`));
      }
      if (!stops) return wrong;
      await page.setViewportSize({ width: WIDTHS[0]!, height: 640 });
      await press(0);
      const step = async (id: string): Promise<number> => {
        await page.tap(id);
        // The panel and the clock follow a little later.
        await page.waitForTimeout(400);
        return at();
      };
      const first = await step('#stop-on');
      const second = await step('#stop-on');
      if (second <= first) wrong.push(`the next stop after ${String(first)} s is at ${String(second)} s`);
      const back = await step('#stop-back');
      if (back !== first) wrong.push(`the stop before is at ${String(back)} s, not at ${String(first)} s`);
      if ((await page.getAttribute('#stop-back', 'aria-disabled')) !== 'true')
        wrong.push('the button does not say that no stop comes before the first');
    } catch (error) {
      wrong.push(String(error));
    } finally {
      await context.close();
    }
    return wrong;
  });
}

/** What is wrong with the page in a browser that cannot draw the line: it says so, and shows no control that does nothing. */
async function undrawn(browser: Browser, touch: boolean): Promise<string[]> {
  return saved(fileOf(SAVED), async (url) => {
    const context = await browser.newContext({
      viewport: { width: 390, height: 780 },
      hasTouch: touch,
      isMobile: touch,
    });
    const page = await context.newPage();
    try {
      await page.addInitScript(() => {
        HTMLCanvasElement.prototype.getContext = () => null;
      });
      await page.goto(url);
      await page.waitForSelector('body.bare');
      return await page.evaluate(() =>
        [...document.querySelectorAll<HTMLElement>('footer, button')]
          .filter((part) => part.checkVisibility())
          .map((part) => `without a drawing it shows ${part.id || part.localName}`),
      );
    } catch (error) {
      return [String(error)];
    } finally {
      await context.close();
    }
  });
}

/** What `taktsim validate` warns of. */
const warnings = (file: string): readonly LoadError[] =>
  (answer('validate', file) as { warnings: readonly LoadError[] }).warnings;

/** What is wrong with the warnings on a page: it has as many as `expected`, each with its words and its place. */
async function warned(page: Page, expected: readonly LoadError[], placed: boolean): Promise<string[]> {
  const title = expected.length === 0 ? null : new RegExp(`^${String(expected.length)} `);
  const summary = page.locator('#notice summary');
  await (title === null ? summary.waitFor({ state: 'detached' }) : summary.filter({ hasText: title }).waitFor());
  const said = await page.locator('#notice details p').allTextContents();
  return expected
    .map(({ line, path, message }) => `${placed ? `line ${String(line)}, ` : ''}${path!}: ${message}`)
    .filter((text) => !said.includes(text))
    .map((text) => `the page does not say "${text}" but "${said.join('\n')}"`);
}

/** What is wrong with how the page warns of a model: while it is followed, and saved. */
async function warns(browser: Browser, warning: string): Promise<string[]> {
  const text = readFileSync(causing(warning), 'utf8');
  const page = await browser.newPage({ locale: 'en', viewport: { width: 1280, height: 800 } });
  try {
    const wrong = await view({ text }, async (url, file) => {
      await page.goto(url);
      const found = await warned(page, warnings(file), true);
      writeFileSync(file, readFileSync(causing(warning, '.mended'), 'utf8'));
      return [...found, ...(await warned(page, warnings(file), true))];
    });
    const alone = await saved(causing(warning), async (url) => {
      await page.goto(url);
      return warned(page, warnings(causing(warning)), false);
    });
    return [...wrong, ...alone];
  } catch (error) {
    return [String(error)];
  } finally {
    await page.close();
  }
}

const DAYS = ['sun', 'mon', 'tue', 'wed', 'thu', 'fri', 'sat'];
const CALENDAR = 'two_shifts_spring_change';

interface Shift {
  readonly shift: string;
  readonly date: string;
  readonly metrics: readonly { readonly over: { readonly from?: string } }[];
}

/** What is wrong with the clock at the start of each shift of the run: the run says when that is, the model the time. */
async function dated(browser: Browser, timezoneId: string): Promise<string[]> {
  const model = parse(readFileSync(fileOf(CALENDAR), 'utf8')) as ModelDocument;
  const calendar = model.components!.find((one) => one.type === 'ShiftCalendar')!;
  const store = mkdtempSync(join(tmpdir(), 'taktsim-runs-'));
  const { shifts } = answer('run', fileOf(CALENDAR), '--store', store) as { shifts: readonly Shift[] };
  rmSync(store, { recursive: true, maxRetries: 10 });
  const page = await browser.newPage({ locale: 'en', timezoneId, viewport: { width: 1280, height: 800 } });
  const wrong: string[] = [];
  try {
    await view(CALENDAR, async (url) => {
      await page.goto(url);
      await page.waitForFunction(() => document.getElementById('rows')!.childElementCount > 0);
      for (const { shift, date, metrics } of shifts) {
        const { days, from } = calendar.pattern.find((entry) => entry.shift === shift)!;
        const at = metrics.find(({ over }) => over.from !== undefined)!.over.from!;
        answer('view', 'focus', calendar.id, '--at', at, '--port', new URL(url).port);
        const day = new Date(`${date}T00:00:00Z`);
        const name = DAYS[day.getUTCDay()]!;
        if (!(days as readonly string[]).includes(name)) wrong.push(`${shift} is not on a ${name}`);
        const month = day.toLocaleString('en', { month: 'short', timeZone: 'UTC' });
        const expected = `${name} ${String(day.getUTCDate())} ${month} ${String(day.getUTCFullYear())} ${from}:00`;
        const shown = page.waitForFunction(
          (text) => document.getElementById('clock')!.textContent.toLowerCase() === text,
          expected.toLowerCase(),
          { timeout: 5000 },
        );
        await shown.catch(async () => {
          wrong.push(`at ${at} the clock shows ${(await standing(page)).clock}, not ${expected}`);
        });
      }
    });
    if (shifts.length !== 11) wrong.push(`the run has ${String(shifts.length)} shifts, not 11`);
  } catch (error) {
    wrong.push(String(error));
  } finally {
    await page.close();
  }
  return wrong;
}

/** The state of each order as ADR-0056 §5 reads it from the result of a run. */
function stateIn(result: Result, order: string): OrderState {
  const of = (metric: string): number | null | undefined =>
    result.metrics.find(({ name }) => name === metric)?.values.find(({ labels }) => labels?.['order'] === order)?.value;
  const onTime = of('order_on_time()');
  if (onTime === undefined) return 'not_due';
  if (onTime === 1) return 'on_time';
  return of('order_completion()') === undefined ? 'open' : 'late';
}

/** The run in a saved page, as the page reads it. */
async function readSaved(url: string): Promise<{ recording: BlockRecording; orders: Orders }> {
  const text = /id="recording">([^<]*)</.exec(readFileSync(fileURLToPath(url), 'utf8'))![1]!;
  let recording: BlockRecording | null = null;
  let orders: Orders | null = null;
  const nothing = (): void => undefined;
  await replay(text, {
    start: (header) => (recording = new BlockRecording(header as Header)),
    block: (bytes) => {
      recording!.add(bytes);
    },
    end: (_, result) => (orders = readOrders(recording!.document, result!)),
    errors: nothing,
    focus: nothing,
    layout: nothing,
    shapes: nothing,
    explained: nothing,
    fit: nothing,
    day: nothing,
    warnings: nothing,
    link: nothing,
  });
  return { recording: recording!, orders: orders! };
}

/** How many units of an order are in the line at a moment. */
function inLine(recording: BlockRecording, order: string, time: number): number {
  const tracks = recording.at(time)!;
  const number = recording.names.order.indexOf(order) + 1;
  let count = 0;
  for (const component of tracks.components)
    eachInside(component, time, (visit) => {
      if (tracks.units.orders[component.visits.unit[visit]!]!.includes(number)) count++;
    });
  return count;
}

/** What is wrong with the orders on an open page, against the model and the result of its run. */
async function listed(page: Page, model: ModelDocument, result: Result): Promise<string[]> {
  const wrong: string[] = [];
  const same = (what: string, shows: unknown, expected: unknown): void => {
    if (JSON.stringify(shows) !== JSON.stringify(expected))
      wrong.push(`${what}: the page has ${JSON.stringify(shows)}, not ${JSON.stringify(expected)}`);
  };
  const values = (metric: string): Result['metrics'][number]['values'] =>
    result.metrics.find(({ name }) => name === metric)?.values ?? [];
  const list = page.locator('.orders');
  await list.waitFor();
  // What is folded up, such as the orders on time, has no text that can be seen.
  await list.evaluate((host) => {
    for (const group of host.querySelectorAll('details')) group.open = true;
  });
  const ordersOf = model.orders as Exclude<NonNullable<ModelDocument['orders']>, { from: string }>;
  const [onTime, inFull] = ['order_on_time()', 'order_on_time_in_full()'].map((metric) => {
    const share = values(metric).find(({ labels }) => labels === undefined)!.value!;
    return amount(english, 'share', share, null);
  });
  const shares = await list.locator('.rows .row').allTextContents();
  const shown = shares.map((text) => text.replace(/^(.*?)\d+ of .*\((.*)\)$/, '$1: $2'));
  same('the shares', shown, [`On time: ${onTime!}`, `On time and in full: ${inFull!}`]);
  const onPage = new Map<string, { group: string; late: string; dates: string; click: boolean }>();
  for (const group of await list.locator('details').all()) {
    const title = (await group.locator('summary').textContent())!;
    for (const row of await group.locator('.entry').all()) {
      const [id, late, dates] = await row.locator(':scope > *').allTextContents();
      const click = await row.evaluate((element) => element.localName === 'button');
      onPage.set(id!, { group: title, late: late!, dates: dates!, click });
    }
  }
  same('the orders', [...onPage.keys()].sort(), ordersOf.map(({ id }) => id).sort());
  for (const { id, due } of ordersOf) {
    const order = onPage.get(id);
    if (order === undefined) continue;
    const state = stateIn(result, id);
    const count = values('order_status()').find(({ labels }) => labels!['status'] === state)!.value!;
    same(`the state of ${id}`, order.group, english.orders.states[state](count));
    const late = values('order_lateness()').find(({ labels }) => labels!['order'] === id)?.value;
    const by = late === undefined ? '' : amount(english, 's', Math.abs(late!), null);
    same(`how late ${id} is`, order.late.replace(/ (late|early|late so far)$/, ''), by);
    // The day as the browser writes it, and the time as the model does.
    const [date, time] = due.split('T');
    const day = new Date(`${date!}T00:00:00Z`);
    const [weekday, month] = [{ weekday: 'short' } as const, { month: 'short' } as const].map((what) =>
      day.toLocaleString('en', { ...what, timeZone: 'UTC' }),
    );
    const expected = `due ${weekday!} ${String(day.getUTCDate())} ${month!}${time === undefined ? '' : `, ${time}`}`;
    same(`the due date of ${id}`, order.dates.split(' · ')[0], expected);
    const complete = values('order_completion()').find(({ labels }) => labels!['order'] === id)?.value;
    same(`whether ${id} can be clicked`, order.click, complete !== undefined);
  }
  return wrong;
}

/** What is wrong with a long list: its button keeps the focus in it, and it stays as it is in another language. */
async function unfolded(browser: Browser): Promise<string[]> {
  const count = 25;
  const orders = Array.from(
    { length: count },
    (_, i) => `  - {id: o${String(i)}, quantity: 90 parts, release: "2026-03-02", due: "2026-03-02T06:30"}`,
  );
  const text = [
    'format: "1.0"',
    'model: {name: many-orders}',
    'experiment: {type: terminating, horizon: 1h, start: "2026-03-02T06:00:00Z"}',
    'orders:',
    ...orders,
    'components: [{id: in, type: Source, releases: orders}, {id: cut, type: Machine, cycle_time: 1min}, {id: out, type: Sink}]',
    'flow: [[in, cut, out]]',
  ].join('\n');
  const page = await browser.newPage({ locale: 'en', viewport: { width: 1280, height: 800 } });
  const wrong: string[] = [];
  try {
    await view({ text }, async (url) => {
      await page.goto(url);
      const open = page.locator('.orders details');
      await open.getByRole('button', { name: 'Show 15 more' }).click();
      const focused = await page.evaluate(() => document.activeElement?.querySelector('b')?.textContent);
      if (focused !== 'o10') wrong.push(`after the last "Show more" the focus is at ${String(focused)}, not at o10`);
      await page.locator('.results summary').first().click();
      await page.click('#language');
      await page.locator('.orders', { hasText: 'Noch offen' }).waitFor();
      const rows = await open.locator('li').count();
      if (rows !== count)
        wrong.push(`in the other language the list shows ${String(rows)} orders, not ${String(count)}`);
      if (
        await page
          .locator('.results details')
          .first()
          .evaluate((list) => (list as HTMLDetailsElement).open)
      )
        wrong.push('in the other language a list that was folded up is open');
    });
  } catch (error) {
    wrong.push(String(error));
  } finally {
    await page.close();
  }
  return wrong;
}

/** What is wrong with the orders of a model: in the page that follows it and in the saved one. */
async function ordered(browser: Browser, text: string): Promise<string[]> {
  const folder = mkdtempSync(join(tmpdir(), 'taktsim-orders-'));
  const file = join(folder, 'line.yaml');
  const page = await browser.newPage({ locale: 'en', viewport: { width: 1280, height: 800 } });
  try {
    writeFileSync(file, text);
    const model = parse(text) as ModelDocument;
    const result = answer('run', file, '--store', join(folder, 'runs')) as Result;
    const wrong = await view({ text }, async (url) => {
      await page.goto(url);
      return listed(page, model, result);
    });
    const alone = await saved(file, async (url) => {
      await page.goto(url);
      const found = await listed(page, model, result);
      const { recording, orders } = await readSaved(url);
      for (const order of ORDER_STATES.flatMap((state) => orders.by[state])) {
        const time = momentOf(order);
        if (time === null) continue;
        const left = [inLine(recording, order.id, order.complete! - 1e-3), inLine(recording, order.id, time)];
        if (left[0] === 0 || left[1] !== 0)
          found.push(`${order.id} has ${left.join(', then ')} units in the line when it is complete`);
        const name = new RegExp(`^${order.id}$`);
        await page
          .locator('.orders button.entry')
          .filter({ has: page.locator('b', { hasText: name }) })
          .click();
        const expected = moment(order.complete!, recording.model.local, english).replace(',', '');
        await page
          .waitForFunction((clock) => document.getElementById('clock')!.textContent === clock, expected, {
            timeout: 5000,
          })
          .catch(async () => {
            found.push(`a click on ${order.id} leads to ${(await standing(page)).clock}, not ${expected}`);
          });
      }
      return found;
    });
    return [...wrong, ...alone];
  } catch (error) {
    return [String(error)];
  } finally {
    await page.close();
    rmSync(folder, { recursive: true, maxRetries: 10 });
  }
}

/** The cells of a line of a table that `taktsim run` prints, with the words of the page for a value that is missing. */
const cellsOf = (line: string): string[] => line.split(/ {2,}/).map((cell) => (cell === '–' ? 'no value' : cell));
/** The lines below the one that starts a table, up to the next empty one. */
function table(text: string, title: RegExp): string[] {
  const lines = text.split('\n');
  const from = lines.findIndex((line) => title.test(line));
  return from < 0 ? [] : lines.slice(from + 1, lines.indexOf('', from));
}

/** The results on a page: of the whole line, as its texts. */
const resultsOn = (page: Page): Promise<{ times: string[][]; lists: [string, string[][]][]; notes: string[] }> =>
  page.locator('.results').evaluate((host) => {
    const said = (node: Element): string => node.textContent.replaceAll('\u00a0', ' ');
    const texts = (nodes: Iterable<Element>): string[] => [...nodes].map(said);
    return {
      times: [...host.querySelectorAll(':scope > .rows .row')].map((row) => texts(row.children)),
      lists: [...host.querySelectorAll('details')].map((list): [string, string[][]] => [
        said(list.querySelector('summary')!),
        [...list.querySelectorAll('.entry')].map((entry) => [
          ...texts(entry.querySelectorAll(':scope > :not(.row)')),
          ...texts(entry.querySelectorAll(':scope > .row > :last-child')),
        ]),
      ]),
      notes: texts(host.querySelectorAll('.note')),
    };
  });

/**
 * What is wrong with the results on an open page, against the result of the run and what `run` prints of it. So each
 * value has to be there as `run` rounds it, and nothing that the run does not have.
 */
async function resulted(page: Page, result: Result, text: string): Promise<string[]> {
  const wrong: string[] = [];
  const same = (what: string, shows: unknown, expected: unknown): void => {
    if (JSON.stringify(shows) !== JSON.stringify(expected))
      wrong.push(`${what}: the page has ${JSON.stringify(shows)}, not ${JSON.stringify(expected)}`);
  };
  await page.locator('.results:not([hidden])').waitFor();
  // A long list shows its first rows only.
  const more = page.locator('.results button:not([hidden])', { hasText: 'Show' });
  while ((await more.count()) > 0) await more.first().click();
  const { times, lists, notes } = await resultsOn(page);
  const average = /^Time from start to finish(?: at (\S+))? +average (.*?)(?: · .*)?$/gm;
  const sinks = [...text.matchAll(average)].map(([, sink, time]) => [
    `Time from start to finish${sink === undefined ? '' : ` at ${sink}`}, on average`,
    time!,
  ]);
  if (sinks.length > 0) same('the times from start to finish', times, sinks);
  else if (times.some(([, time]) => time !== 'no value')) wrong.push(`the run has no time like ${String(times)}`);

  const stations = table(text, /^Machine +availability/).map((line) => {
    const [station, availability, performance, quality, oee] = cellsOf(line);
    return [station, oee, `availability ${availability!} · performance ${performance!} · quality ${quality!}`];
  });
  const ofOee = result.metrics.filter(({ name }) => name.startsWith('oee('));
  same('the stations with an OEE', stations.length, ofOee.length);
  const calendars = [...new Set((result.shifts ?? []).map(({ calendar }) => calendar))];
  const expected = calendars.map((calendar): [string, string[][]] => {
    const rows = table(text, new RegExp(`^Shifts of ${calendar}$`)).slice(1);
    same(`the shifts of ${calendar}`, rows.length, result.shifts!.filter((one) => one.calendar === calendar).length);
    return [
      `Shifts of ${calendar}`,
      rows.map((line) => {
        const [, shift, date, ...cells] = cellsOf(line);
        const day = new Date(`${date!.slice(0, 10)}T00:00:00Z`);
        const part = (what: Intl.DateTimeFormatOptions): string =>
          day.toLocaleString('en', { ...what, timeZone: 'UTC' });
        const on = `${part({ weekday: 'short' })} ${String(day.getUTCDate())} ${part({ month: 'short' })}`;
        return [shift!, `${on}${date!.endsWith('(part)') ? ', in part' : ''}`, ...cells];
      }),
    ];
  });
  // Why a value is missing is the page's own to say, and that a station has none: `run` leaves it out.
  const none = (row: readonly string[]): boolean => row[1] === 'no value' && /^(\w+ no value( · )?){3}$/.test(row[2]!);
  const withValue = lists
    .map(([title, rows]) => [title, title === 'OEE of each station' ? rows.filter((row) => !none(row)) : rows] as const)
    .filter(([, rows]) => rows.length > 0);
  const shown = withValue.map(([title, rows]) => [
    title,
    rows.map((row) => row.map((one) => one.replace(/^no value: .*/, 'no value'))),
  ]);
  same('the lists', shown, [...(stations.length > 0 ? [['OEE of each station', stations]] : []), ...expected]);

  const says = (what: string, printed: RegExp, note: RegExp): void => {
    same(
      `the note on ${what}`,
      notes.some((one) => note.test(one)),
      printed.test(text),
    );
  };
  says('parts still inside', /^Time from .* leaves out the/m, /^Time from .* leaves out the/);
  says('parts not inspected', /^Quality of .* leaves out/m, /^Quality leaves out/);
  says('ideal times', /^No ideal cycle time is stated/m, /^No ideal cycle time is stated/);
  says('a warm-up', /^Warm-up .*left out/m, /What came before is the warm-up/);
  const { length } = result.warm_up ?? { length: '0s' };
  if (seconds(length) > 0) {
    const till = result.metrics.find(({ over }) => over?.to !== undefined)!.over!.to!;
    const [from, to] = [length, till].map((time) =>
      amount(english, 's', seconds(time), null).replaceAll('\u00a0', ' '),
    );
    const stretch = `From ${from!} to ${to!} of the run, `;
    if (!notes.some((one) => one.startsWith(stretch))) wrong.push(`no note says "${stretch}"`);
  }
  says('one run', /This is one run/, /One run, so these numbers have no error bar\. .*taktsim run/);
  says('a model without chance', /draws no random numbers/, /draws no random numbers/);

  for (const { name, values } of result.metrics) {
    const id = /^(?:stop_share|lead_time|oee)\((.*)\)$/.exec(name)?.[1];
    if (id === undefined) continue;
    // The names come with the first pictures, and some of them cover others.
    await page.waitForFunction((part) => {
      const names = [...document.querySelectorAll<HTMLElement>('#labels .label')];
      const label = names.find((one) => one.querySelector('b')!.textContent === part);
      label?.click();
      return label !== undefined;
    }, id);
    await page.locator('.head b', { hasText: new RegExp(`^${id}$`) }).waitFor();
    const rows = (await resultsOn(page)).times;
    if (name.startsWith('lead_time')) {
      same(
        `the time at ${id}`,
        rows[0]![1],
        sinks.find(([what]) => sinks.length === 1 || what!.includes(` at ${id},`))![1],
      );
    } else if (name.startsWith('oee')) {
      const [, oee, factors] = stations.find(([station]) => station === id)!;
      const told = rows.slice(0, 4).map(([what, value]) => `${what!} ${value!}`);
      same(`the OEE of ${id}`, [told[0], told.slice(1).join(' · ')], [`OEE ${oee!}`, factors]);
    } else {
      // What a station or a Line lost: to all its stops, and to each kind or station.
      const kinds = values.flatMap(({ labels }) => labels?.['stop'] ?? labels?.['station'] ?? []);
      const at = rows.findIndex(([what]) => what === 'all together' || kinds.includes(what!));
      const losses = new Map<string, string[]>();
      let kind = '';
      for (const [what, value] of rows.slice(at)) {
        if (what === 'number of stops' || what === 'average length') losses.get(kind)!.push(value!);
        else losses.set((kind = what!), [value!]);
      }
      losses.delete('all together');
      same(`what stopped ${id}`, [...losses.keys()].sort(), kinds.sort());
      const line = text.split('\n').find((one) => new RegExp(`^(Line stopped|Stopped) +${id} `).test(one)) ?? '';
      for (const [cause, [share, count, length]] of losses) {
        const stops = count === undefined ? '' : ` (${count} ${count === '1' ? 'stop' : 'stops'}, average ${length!})`;
        // `run` leaves out what stopped nothing.
        if (share !== '0 %') {
          if (!` ${line} ·`.includes(` ${cause} ${share!}${stops} ·`))
            wrong.push(`${id} lost ${share!}${stops} to ${cause}, but the run prints "${line}"`);
        } else if (line.includes(` ${cause} `))
          wrong.push(`${id} lost nothing to ${cause}, but the run prints "${line}"`);
        else if (count === '0' && seconds(result.warm_up?.length ?? '0s') === 0)
          same(`the length of ${cause} at ${id}`, length, 'no value: it never came');
      }
    }
  }
  return wrong;
}

/** What is wrong with the results of a model: on its saved page, and if an `edit` is given, in the page that follows it. */
async function finished(browser: Browser, file: string, edit?: (text: string) => string): Promise<string[]> {
  const folder = mkdtempSync(join(tmpdir(), 'taktsim-results-'));
  const page = await browser.newPage({ locale: 'en', viewport: { width: 1280, height: 800 } });
  const ran = (model: string): [Result, string] => {
    const store = ['--store', join(folder, 'runs')];
    return [answer('run', model, ...store) as Result, printed('run', model, ...store)];
  };
  try {
    const wrong = await saved(file, async (url) => {
      await page.goto(url);
      return resulted(page, ...ran(file));
    });
    if (edit === undefined) return wrong;
    const text = readFileSync(file, 'utf8');
    const followed = await view({ text }, async (url, copy) => {
      await page.goto(url);
      const before = await resulted(page, ...ran(copy));
      await page.keyboard.press('Escape');
      const old = JSON.stringify((await resultsOn(page)).lists);
      const name = (await page.locator('#name').textContent())!;
      writeFileSync(copy, edit(text).replace(/(\bname: *)([\w-]+)/, '$1$2-edited'));
      // The results with the first picture of the new line: none yet, or its own.
      const first = await page.waitForFunction((was) => {
        if (document.getElementById('name')!.textContent === was) return false;
        return { told: document.querySelector('.results:not([hidden])') !== null };
      }, name);
      const { told } = (await first.jsonValue()) as { told: boolean };
      if (told && JSON.stringify((await resultsOn(page)).lists) === old)
        before.push('the results of the version before are beside the new line');
      return [...before, ...(await resulted(page, ...ran(copy)))];
    });
    return [...wrong, ...followed];
  } catch (error) {
    return [String(error)];
  } finally {
    await page.close();
    rmSync(folder, { recursive: true, maxRetries: 10 });
  }
}

/** What the page says of how well the line fits: its answer, its lists with each value, and its notes. */
const fitOn = (page: Page): Promise<{ says: string[]; lists: [string, string[][]][]; marked: string[] }> =>
  page.evaluate(() => {
    // A drawn sign says its name, as a screen reader has it.
    const said = (node: Element): string => {
      const copy = node.cloneNode(true) as Element;
      for (const drawn of copy.querySelectorAll('[role=img]')) drawn.replaceWith(drawn.getAttribute('aria-label')!);
      return copy.textContent.replaceAll('\u00a0', ' ');
    };
    const host = document.querySelector('.fit')!;
    return {
      says: [...host.querySelectorAll(':scope > p')].map(said),
      lists: [...host.querySelectorAll('details')].map((list): [string, string[][]] => [
        said(list.querySelector('summary')!),
        [...list.querySelectorAll('.entry')].map((entry) => [
          ...[...entry.querySelectorAll(':scope > :not(.row)')].map(said),
          ...[...entry.querySelectorAll(':scope > .row > :last-child')].map(said),
        ]),
      ]),
      marked: [...document.querySelectorAll('#labels .label .rank')]
        .filter((mark) => said(mark) === 'doesn’t match')
        .map((mark) => mark.parentElement!.lastChild!.textContent!)
        .sort(),
    };
  });

interface Judged {
  readonly checks: readonly Check[];
  readonly periods: readonly { readonly from: string }[];
}

interface Calibration {
  readonly verdict: string;
  readonly held_out_periods: Judged;
  readonly fitted_periods: Judged;
}

/** What `compare` prints above the values of each verdict. */
const PRINTED_VERDICTS = { differs: 'Doesn’t match', cannot_tell_yet: 'Can’t tell yet', agrees: 'Matches' } as const;
const PAGE_VERDICTS: Readonly<Record<string, readonly [string, string]>> = {
  differs: ['doesn’t match', 'doesn’t match'],
  cannot_tell_yet: ['?', 'can’t tell yet'],
  agrees: ['=', 'matches'],
};

/**
 * What is wrong with the values against measured data on an open page: of the line and of each component, against the
 * document that `calibrate` made, and against the names and verdicts that `compare` prints of the periods kept back.
 */
async function measured(
  page: Page,
  components: readonly string[],
  report: Calibration,
  text: string,
): Promise<string[]> {
  const wrong: string[] = [];
  const same = (what: string, shows: unknown, expected: unknown): void => {
    if (JSON.stringify(shows) !== JSON.stringify(expected))
      wrong.push(`${what}: the page has ${JSON.stringify(shows)}, not ${JSON.stringify(expected)}`);
  };
  const number = (unit: string, value: number, half?: number): string =>
    amount(english, unit, value, half ?? null).replaceAll('\u00a0', ' ');
  const values = (check: Check): string[] => {
    const { unit, simulated, measured, gap } = check;
    const [model, data] = [simulated, measured].map(({ value, accuracy }) =>
      number(unit, value!, accuracy.find(({ interval }) => interval !== undefined)?.interval!.half_width),
    );
    const allowed = allowedOf(english, check).replaceAll('\u00a0', ' ');
    return [model!, data!, `${gap!.value > 0 ? '+' : ''}${number(unit, gap!.value, gap!.half_width)}`, allowed];
  };
  const parts = [report.held_out_periods.checks, report.fitted_periods.checks];
  const placeOf = ({ metric }: Check): string => /\((.*)\)$/.exec(metric)![1]!;
  await page.locator('.fit').waitFor();
  // The names come with the first pictures.
  await page.waitForFunction(
    (count) => document.querySelectorAll('#labels .label').length === count,
    components.length,
  );
  const line = await fitOn(page);
  if (!line.says[0]!.startsWith(report.verdict === 'rejected' ? 'Rejected: ' : 'Partially calibrated: '))
    wrong.push(`the verdict is ${report.verdict}, but the page says "${line.says[0]!}"`);
  const missing = new Set(
    parts.flatMap((checks) => checks.filter(({ verdict }) => verdict === 'differs')).map(placeOf),
  );
  same('the marks', line.marked, [...missing].sort());
  // Each period is a shift of one March.
  const days = [report.held_out_periods, report.fitted_periods].map(({ periods }) => {
    const [first, last] = [periods[0]!, periods.at(-1)!].map(({ from }) => String(Number(from.slice(8, 10))));
    return `${String(periods.length)} periods (${first!} to ${last!} Mar 2026)`;
  });
  const titles = line.lists.map(([title]) => /\d+ periods \(.*?\)/.exec(title)?.[0]);
  same('the days of the lists', titles, days);
  // The values of the periods kept back, below each verdict as `compare` prints them.
  const rows = Object.entries(PRINTED_VERDICTS).flatMap(([verdict, title]) =>
    table(text, new RegExp(`^${title.replace('’', "['’]")}(: .*)?$`)).map((row) => {
      const [place, what] = row.trim().split(/ {2,}/);
      return [`${place!}: ${what!}`, ...PAGE_VERDICTS[verdict]!].join(' | ');
    }),
  );
  const shown = line.lists[0]![1].map(([what, sign, , verdict]) => [what, sign, verdict].join(' | '));
  same('the values of the line', shown.sort(), rows.sort());

  for (const id of components) {
    await page.evaluate((part) => {
      const names = [...document.querySelectorAll<HTMLElement>('#labels .label')];
      names.find((label) => label.querySelector('b')!.lastChild!.textContent === part)!.click();
    }, id);
    await page.locator('.head b', { hasText: new RegExp(`^${id}$`) }).waitFor();
    const { says, lists } = await fitOn(page);
    const expected = parts.map((checks) => checks.filter((check) => placeOf(check) === id));
    same(`the lists of ${id}`, lists.length, expected.filter((checks) => checks.length > 0).length);
    if (lists.length === 0) same(`what ${id} says`, says, [`No measured value of ${id} was compared.`]);
    for (const [i, checks] of expected.entries()) {
      if (checks.length === 0) continue;
      same(
        `the values of ${id}`,
        lists[i]![1].map(([, sign, verdict, ...numbers]) => [sign, verdict, ...numbers.slice(0, 4)].join(' | ')).sort(),
        checks.map((check) => [...PAGE_VERDICTS[check.verdict]!, ...values(check)].join(' | ')).sort(),
      );
    }
  }
  await page.keyboard.press('Escape');
  return wrong;
}

/** What is wrong with a fitted line beside its data: as it is followed, after an edit and back, and saved. */
async function fits(browser: Browser, name: 'days' | 'later'): Promise<string[]> {
  const folder = mkdtempSync(join(tmpdir(), 'taktsim-fits-'));
  const page = await browser.newPage({ locale: 'en', viewport: { width: 1280, height: 800 } });
  try {
    const store = join(folder, 'runs');
    const { text, fit } = calibrated(name, store);
    const components = (parse(text) as ModelDocument).components!.map(({ id }) => id);
    const document = JSON.parse(fit) as Calibration & { readonly experiment: string };
    const checks = join(MEASURED, 'line.checks.yaml');
    const compared = found('compare', document.experiment, measuredBy(name), '--checks', checks, '--store', store);
    const wrong = await view({ text, fit }, async (url, file) => {
      await page.goto(url);
      const wrongs = await measured(page, components, document, compared);
      const edit = async (to: string, says: RegExp): Promise<void> => {
        writeFileSync(file, to);
        await page.locator('.fit > p', { hasText: says }).first().waitFor();
      };
      await edit(text.replace('cycle_time: 35s', 'cycle_time: 36s'), /^The document is about another line/);
      const { lists, marked } = await fitOn(page);
      if (lists.length + marked.length > 0) wrongs.push('the values of the line before are beside the new one');
      await edit(text, /^(Rejected|Partially calibrated): /);
      return [...wrongs, ...(await measured(page, components, document, compared))];
    });
    const [line, said] = [join(folder, 'line.yaml'), join(folder, 'fit.json')];
    writeFileSync(line, text);
    writeFileSync(said, fit);
    const alone = await saved(
      line,
      async (url) => {
        await page.goto(url);
        return measured(page, components, document, compared);
      },
      said,
    );
    return [...wrong, ...alone];
  } catch (error) {
    return [String(error)];
  } finally {
    await page.close();
    rmSync(folder, { recursive: true, maxRetries: 10 });
  }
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
      // One with stops of several kinds, and with shifts, is also edited.
      const edit =
        name === 'kinds_of_stop' ? (text: string) => text.replace('cycle_time: 55s', 'cycle_time: 65s') : undefined;
      wrong.push(...(await finished(browser, fileOf(name), edit)));
      for (const one of wrong) console.error(`  ${name}: ${one}`);
      failed.push(...wrong);
    }
  }),
);
const unfolds = await unfolded(browser);
console.log(`${'many-orders'.padEnd(28)} a long list: ${unfolds.length === 0 ? 'stays unfolded' : 'wrong'}`);
for (const one of unfolds) console.error(`  many-orders: ${one}`);
failed.push(...unfolds);
for (const name of ['results-by-hand', 'after-warm-up']) {
  const wrongs = await finished(browser, fileURLToPath(new URL(`../test/${name}.yaml`, import.meta.url)));
  console.log(`${name.padEnd(28)} results: ${wrongs.length === 0 ? 'as the run prints them' : 'wrong'}`);
  for (const one of wrongs) console.error(`  ${name}: ${one}`);
  failed.push(...wrongs);
}
for (const name of ['days', 'later'] as const) {
  const wrongs = await fits(browser, name);
  console.log(`${name.padEnd(28)} measured data: ${wrongs.length === 0 ? 'as the report has it' : 'wrong'}`);
  for (const one of wrongs) console.error(`  ${name}: ${one}`);
  failed.push(...wrongs);
}
const wrong = await alone(browser, SAVED);
console.log(`${SAVED.padEnd(28)} saved as a page: ${wrong.length === 0 ? 'it plays' : 'wrong'}`);
for (const one of wrong) console.error(`  ${SAVED}, saved: ${one}`);
failed.push(...wrong);
for (const name of [...STOPPING, LONG]) {
  const wrongs = await touched(browser, name, name !== LONG);
  console.log(`${name.padEnd(28)} by touch: ${wrongs.length === 0 ? 'all in reach' : 'wrong'}`);
  for (const one of wrongs) console.error(`  ${name}, by touch: ${one}`);
  failed.push(...wrongs);
}
for (const touch of [false, true]) {
  const wrongs = await undrawn(browser, touch);
  const how = touch ? 'by touch' : 'by mouse';
  console.log(`${SAVED.padEnd(28)} not drawn, ${how}: ${wrongs.length === 0 ? 'no dead control' : 'wrong'}`);
  for (const one of wrongs) console.error(`  ${SAVED}, ${how}: ${one}`);
  failed.push(...wrongs);
}
for (const zone of ['Europe/Berlin', 'America/New_York']) {
  const wrongs = await dated(browser, zone);
  console.log(`${CALENDAR.padEnd(28)} clock in ${zone}: ${wrongs.length === 0 ? 'the time of each shift' : 'wrong'}`);
  for (const one of wrongs) console.error(`  ${CALENDAR}, ${zone}: ${one}`);
  failed.push(...wrongs);
}
for (const [name, file] of [
  ['order_week', fileOf('order_week')],
  ['four-orders', fileURLToPath(new URL('../test/four-orders.yaml', import.meta.url))],
] as const) {
  const wrongs = await ordered(browser, readFileSync(file, 'utf8'));
  console.log(`${name.padEnd(28)} orders: ${wrongs.length === 0 ? 'as the run says them' : 'wrong'}`);
  for (const one of wrongs) console.error(`  ${name}: ${one}`);
  failed.push(...wrongs);
}
// The list is the program's own: a new warning needs a model that causes it.
const [validate] = (answer('describe', 'validate') as { commands: { warning_types: string[] }[] }).commands;
await Promise.all(
  validate!.warning_types.map(async (warning) => {
    const wrongs = await warns(browser, warning);
    console.log(`${warning.padEnd(28)} ${wrongs.length === 0 ? 'on the page' : 'wrong'}`);
    for (const one of wrongs) console.error(`  ${warning}: ${one}`);
    failed.push(...wrongs);
  }),
);
await browser.close();
if (failed.length > 0) process.exitCode = 1;
