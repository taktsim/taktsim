// What the scripts beside this share: the real program with a model, and a browser on its page.
import { execFileSync, spawn, spawnSync } from 'node:child_process';
import { mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { basename, join } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { chromium } from 'playwright';
import type { Browser } from 'playwright';
import { parse } from 'yaml';
import { seconds } from '../src/model.ts';

const here = (path: string): string => fileURLToPath(new URL(path, import.meta.url));

export const MODELS = here('../../benchmarks/models');
export const PICTURES = here('../pictures');
/** A model for each warning that `taktsim validate` can give, and the same without its cause. */
const WARNINGS = here('../../crates/taktsim-cli/tests/warnings');
export const causing = (warning: string, mended = ''): string => join(WARNINGS, `${warning}${mended}.yaml`);
/** `cargo build -p taktsim-cli`, or another build of it. */
const PROGRAM = process.env['TAKTSIM'] ?? here('../../target/debug/taktsim');

export const referenceModels = (): string[] =>
  readdirSync(MODELS)
    .filter((file) => file.endsWith('.yaml'))
    .map((file) => basename(file, '.yaml'))
    .sort();

/** Spec §14's reference load: 500 stations in 20 lines, slower towards the end, so that the buffers between them fill. */
export function load(): string {
  const [lines, stations] = [20, 25];
  const components: string[] = [];
  const flow: string[] = [];
  for (let line = 1; line <= lines; line++) {
    const way = [`in-${String(line)}`];
    components.push(`  - {id: in-${String(line)}, type: Source}`);
    for (let station = 1; station <= stations; station++) {
      const id = `${String(line)}-${String(station)}`;
      if (station > 1) {
        components.push(`  - {id: b${id}, type: Buffer, capacity: 14 parts}`);
        way.push(`b${id}`);
      }
      const mean = (40 + line * 0.4 + station * 1.6).toFixed(1);
      components.push(
        `  - {id: s${id}, type: Machine, cycle_time: {dist: lognormal, mean: ${mean}s, sigma: 0.2}, ` +
          'mtbf: {dist: exponential, mean: 4h}, mttr: {dist: exponential, mean: 8min}}',
      );
      way.push(`s${id}`);
    }
    components.push(`  - {id: out-${String(line)}, type: Sink}`);
    flow.push(`  - [${[...way, `out-${String(line)}`].join(', ')}]`);
  }
  return [
    'format: "1.0"',
    'model: {name: reference-load, seed: 5}',
    'experiment: {type: terminating, horizon: 9h}',
    'components:',
    ...components,
    'flow:',
    ...flow,
    '',
  ].join('\n');
}

/**
 * A browser that draws letters alike on every machine: how wide they are moves what stands beside them, and a system can
 * ask for coloured edges on them, as Ubuntu's own settings do.
 */
export const browse = async (): Promise<Browser> =>
  chromium.launch({ args: ['--font-render-hinting=none', '--disable-lcd-text'] });

/** What the program prints for a person. */
export const printed = (...args: string[]): string =>
  execFileSync(PROGRAM, args, { stdio: ['ignore', 'pipe', 'ignore'], maxBuffer: 2 ** 28 }).toString();

/** What a command prints that says by its exit code what it found, such as `compare`. */
export function found(...args: string[]): string {
  const { stdout, stderr } = spawnSync(PROGRAM, args, { encoding: 'utf8', maxBuffer: 2 ** 28 });
  if (stdout === '') throw new Error(`${args[0]!} has no answer: ${stderr}`);
  return stdout;
}

/** What it prints as JSON for these arguments. */
export const answer = (...args: string[]): unknown => JSON.parse(printed(...args, '--format', 'json'));

/**
 * A reference model, or a model as text, with the shapes of its stations and units, and what `calibrate` or `compare`
 * said of it.
 */
export type Shown =
  | string
  | { readonly text: string; readonly shapes?: string; readonly fit?: string; readonly day?: MeasuredDay };

/** A day with its stops for `taktsim stop-costs`, and the measured data and checks it is in. */
export interface MeasuredDay {
  readonly date: string;
  readonly data: string;
  readonly checks: string;
}

/** A line with measured data that it was fitted to, and the same where the last days went worse. */
export const MEASURED = here('../../crates/taktsim-cli/tests/fit');
export const measuredBy = (name: 'days' | 'later'): string => join(MEASURED, `${name}.csv`);

/** The line of `MEASURED` after `taktsim calibrate`, with its document, whatever the verdict is. */
export function calibrated(name: 'days' | 'later', store?: string): { readonly text: string; readonly fit: string } {
  const folder = mkdtempSync(join(tmpdir(), 'taktsim-fit-'));
  try {
    const out = join(folder, 'line.yaml');
    const limits = ['--seed', '1..5', '--max-runs', '400', '--max-seconds', '600'];
    const files = [join(MEASURED, 'line.yaml'), measuredBy(name), '--checks', join(MEASURED, 'line.checks.yaml')];
    const kept = ['--out', out, '--store', store ?? join(folder, 'runs'), '--format', 'json-summary'];
    const fit = found('calibrate', ...files, ...limits, ...kept);
    return { text: readFileSync(out, 'utf8'), fit };
  } finally {
    rmSync(folder, { recursive: true, maxRetries: 10 });
  }
}

export const fileOf = (name: string): string => join(MODELS, `${name}.yaml`);

/** The moment that is so far into the run of a model, in whole seconds. */
export function moment(model: Shown, part: number): number {
  const text = typeof model === 'string' ? readFileSync(fileOf(model), 'utf8') : model.text;
  const { experiment } = parse(text) as { experiment: { horizon: string } };
  return Math.round(seconds(experiment.horizon) * part);
}

/** The page that `taktsim view --save` writes for a model, as an address on the disk; `fit` is the file for `--fit`. */
export async function saved<T>(file: string, use: (url: string) => Promise<T>, fit?: string): Promise<T> {
  const folder = mkdtempSync(join(tmpdir(), 'taktsim-saved-'));
  try {
    const page = join(folder, 'line.html');
    const more = fit === undefined ? [] : ['--fit', fit];
    execFileSync(PROGRAM, ['view', file, '--save', page, ...more], { stdio: ['ignore', 'ignore', 'inherit'] });
    return await use(pathToFileURL(page).href);
  } finally {
    rmSync(folder, { recursive: true, maxRetries: 10 });
  }
}

/**
 * `taktsim view` with a model, for as long as `use` takes. With a time the page opens at that moment and stands. With
 * `explain` it is the page of `taktsim explain --view` for five runs, and for a model with a day that of `taktsim
 * stop-costs --view`: these open at the start.
 */
export async function view<T>(
  model: Shown,
  use: (url: string, file: string) => Promise<T>,
  at?: number,
  explain = false,
): Promise<T> {
  const folder = mkdtempSync(join(tmpdir(), 'taktsim-view-'));
  let file = typeof model === 'string' ? fileOf(model) : join(folder, 'line.yaml');
  if (typeof model !== 'string') {
    writeFileSync(file, model.text);
    if (model.shapes !== undefined) writeFileSync(join(folder, 'line.shapes.yaml'), model.shapes);
    if (model.fit !== undefined) writeFileSync(join(folder, 'fit.json'), model.fit);
  }
  const fit = typeof model === 'string' || model.fit === undefined ? [] : ['--fit', join(folder, 'fit.json')];
  file = file.replaceAll('\\', '/');
  const store = ['--store', join(folder, 'runs'), '--format', 'json'];
  const experiment = (): string => {
    const said = execFileSync(PROGRAM, ['run', file, '--seed', '1..5', ...store], {
      stdio: ['ignore', 'pipe', 'ignore'],
      maxBuffer: 2 ** 28,
    });
    return (JSON.parse(said.toString()) as { experiment_id: string }).experiment_id;
  };
  const costs = (day: MeasuredDay): string[] => {
    const [data, checks] = [join(folder, 'data.csv'), join(folder, 'line.checks.yaml')];
    writeFileSync(data, day.data);
    writeFileSync(checks, day.checks);
    return ['stop-costs', file, data, '--checks', checks, '--day', day.date, '--view', '--no-open', '--format', 'json'];
  };
  const day = typeof model === 'string' ? undefined : model.day;
  const args =
    day !== undefined
      ? costs(day)
      : explain
        ? ['explain', experiment(), '--view', '--no-open', ...store]
        : [
            'view',
            file,
            '--no-open',
            '--format',
            'json',
            ...fit,
            ...(at === undefined ? [] : ['--at', `${String(at)}s`]),
          ];
  const program = spawn(PROGRAM, args, { stdio: ['ignore', 'pipe', 'pipe'] });
  try {
    const url = await new Promise<string>((resolve, reject) => {
      let said = '';
      const hear = (bytes: Buffer): void => {
        said += bytes.toString();
        const found = /"url":"([^"]+)"/.exec(said);
        if (found !== null) resolve(found[1]!);
      };
      program.stdout.on('data', hear);
      program.stderr.on('data', hear);
      program.on('error', reject);
      program.on('exit', () => {
        reject(new Error(`taktsim view has ended: ${said}`));
      });
    });
    return await use(url, file);
  } finally {
    program.kill();
    // Windows lets go of the file a little later.
    rmSync(folder, { recursive: true, maxRetries: 10 });
  }
}
