// The lines above the drawing: what is wrong with the last edit and how to mend it, and what the clock ran into.
import type { FixStep, LoadError } from './error.ts';
import { moment } from './format.ts';
import type { Playable, Playback } from './playback.ts';
import type { ByHand } from './positions.ts';
import type { ShapesFile } from './shapes.ts';
import type { Words } from './words.ts';

/** The warnings about a model, and the name of its file or of the run that is shown. */
export interface Warned {
  readonly file: string;
  readonly warnings: readonly LoadError[];
}

const name = (path: string): string => path.slice(Math.max(path.lastIndexOf('/'), path.lastIndexOf('\\')) + 1);

/** The model's own file: by its name alone, or as an absolute path, since what a model includes is named from it. */
const isModel = (file: string, model: string): boolean =>
  file === model || (name(file) === name(model) && /^([/\\]|[A-Za-z]:)/.test(file));

/** One error or warning: where it is, what it is, and what mends it. The file is named if it is not the model's own. */
function describe(words: Words, model: string, error: LoadError): string[] {
  const { file, line, path, message, found, allowed, example, fix, time } = error;
  const where = [
    file === undefined || isModel(file, model) ? '' : file,
    line === undefined ? '' : words.inLine(line),
    path ?? '',
  ].filter((part) => part !== '');
  const lines = [where.length === 0 ? message : `${where.join(', ')}: ${message}`];
  const said = (text: string | undefined): text is string => text === undefined || message.includes(text);
  const more = [
    said(found) ? '' : words.found(found!),
    said(allowed) ? '' : words.allowed(allowed!),
    said(example) ? '' : words.example(example!),
    time === undefined ? '' : words.atTime(time),
  ].filter((part) => part !== '');
  if (more.length > 0) lines.push(more.join(' '));
  if (fix !== undefined && fix.length > 0) lines.push(words.fix(fix.map((one) => step(words, one))));
  return lines;
}

const step = (words: Words, { path, value }: FixStep): string =>
  value === undefined ? words.remove(path) : words.set(path, JSON.stringify(value));

export function noticeLines<R extends Playable>(words: Words, playback: Playback<R>): string[] {
  const { problem, remark, shown, stale } = playback;
  const lines: string[] = [];
  const end = (run: R): string => moment(run.end, run.model?.local ?? [], words);
  if (problem !== null) {
    const { file, errors, ofRun } = problem;
    // Errors that a run ended with, or that come from one: the file itself loads.
    const runs = ofRun || errors.some(({ type }) => type !== undefined && !/^(model|io)\./.test(type));
    const heading = !runs
      ? words.doesNotLoad(file)
      : ofRun && shown !== null && playback.newest!.end > 0
        ? words.runStopped(file, end(playback.newest!))
        : words.cannotRun(file);
    lines.push(stale ? `${heading} ${words.lastDrawing}` : heading);
    for (const error of errors) lines.push(...describe(words, file, error));
  }
  if (shown !== null && remark === 'ends before') lines.push(words.runEndsBefore(end(shown)));
  if (shown !== null && remark === 'ends before day') lines.push(words.runEndsBeforeDay(end(shown)));
  if (shown !== null && remark === 'ends' && problem?.ofRun !== true) lines.push(words.runEnds(end(shown)));
  return lines;
}

/** What the model says and may not mean: how many warnings there are, and the lines of them all. */
export function warningLines(words: Words, told: Warned | null): { title: string; lines: string[] } | null {
  if (told === null || told.warnings.length === 0) return null;
  const { file, warnings } = told;
  return { title: words.warnings(warnings.length), lines: warnings.flatMap((one) => describe(words, file, one)) };
}

/** What is wrong with the file of the shapes. */
export function shapesLines(words: Words, file: Pick<ShapesFile, 'file' | 'errors'> | null): string[] {
  if (file === null || file.errors.length === 0) return [];
  return [words.shapesNotRead(file.file), ...file.errors.flatMap((error) => describe(words, file.file, error))];
}

/** What is wrong with the file of the positions, and with keeping the last move. */
export function layoutLines(words: Words, { file, failed }: Pick<ByHand, 'file' | 'failed'>): string[] {
  const lines: string[] = [];
  if (file !== null && file.errors.length > 0) {
    lines.push(words.layoutNotRead(file.file));
    for (const error of file.errors) lines.push(...describe(words, file.file, error));
  }
  if (failed !== null) lines.push(failed === 'changed' ? words.layoutChanged : words.notSaved(failed.message));
  return lines;
}
