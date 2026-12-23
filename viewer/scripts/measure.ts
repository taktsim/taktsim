// Measures the targets of spec §14 on this machine, in the browser of the person: the page does it (src/check.ts), and
// this shows it the reference load, waits until it has moved a station, and then edits the model three times. The time
// of each edit is in the model's name, so that the page can tell how long it took to arrive.
//
//   node scripts/measure.ts [<model file>]          prints the address to open
//   node scripts/measure.ts --slow 4 [<model file>]  uses Playwright's browser, with the processor so many times slower.
//                                                    Nothing is drawn: only the script counts
//
// The page has a button "Copy" when it is done; then stop this with Ctrl+C. With --slow it ends by itself.
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { parseArgs } from 'node:util';
import { browse, load, view } from './program.ts';

const pause = async (milliseconds: number): Promise<void> =>
  new Promise((resolve) => setTimeout(resolve, milliseconds));

const { values, positionals } = parseArgs({ options: { slow: { type: 'string' } }, allowPositionals: true });
const text = positionals[0] === undefined ? load() : readFileSync(positionals[0], 'utf8');

/** Three edits that change the run, and tell when they were written. */
async function edit(file: string): Promise<void> {
  while (!existsSync(file.replace(/\.yaml$/, '.layout.json'))) await pause(100);
  for (let i = 1; i <= 3; i++) {
    // Longer than the moment takes to return in a very large line, or the next edit takes the place of this one.
    await pause(8000);
    const seeded = text.replace(/seed: \d+/, `seed: ${String(100 + i)}`);
    writeFileSync(file, seeded.replace(/name: ([\w-]+)/, `name: $1-${String(Date.now())}`));
  }
}

await view({ text }, async (url, file) => {
  const address = `${url}?measure=edits`;
  if (values.slow === undefined) {
    console.log(`Open ${address}, press the button, and leave the page alone. Ctrl+C ends this.`);
    await edit(file);
    await new Promise(() => undefined);
  }
  const browser = await browse();
  const page = await browser.newPage({ viewport: { width: 1440, height: 900 } });
  const wire = await page.context().newCDPSession(page);
  await wire.send('Emulation.setCPUThrottlingRate', { rate: Number(values.slow) });
  // This machine may have no graphics chip, and then drawing hides what the script takes.
  await page.addInitScript(() => {
    for (const name of ['drawElements', 'drawElementsInstanced', 'clear'] as const)
      WebGL2RenderingContext.prototype[name] = () => undefined;
  });
  await page.goto(address);
  await page.locator('#copy').click();
  void edit(file);
  await page.locator('#copy').waitFor({ timeout: 180_000 });
  console.log(await page.locator('#measured pre').textContent());
  await browser.close();
});
