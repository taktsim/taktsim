// The one open answer of the local server: frames of a length, a kind and a payload. It starts again when it breaks. A
// saved page holds the same frames itself.
import type { LoadError } from './error.ts';
import type { Explained } from './first.ts';
import type { Fit } from './fit.ts';
import type { LayoutFile } from './positions.ts';
import type { Result } from './result.ts';
import type { ShapesFile } from './shapes.ts';
import type { Day } from './stops.ts';

/** `lost`: nobody answers. `unreadable`: something came that this page cannot read. */
export type Link = 'connected' | 'lost' | 'unreadable';

export interface Listener {
  /** A run starts: the header of its recording. */
  start(header: unknown): void;
  block(bytes: Uint8Array): void;
  /** The run ended, with these errors if it failed, and else with its result. */
  end(errors: readonly LoadError[], result: Result | null): void;
  /**
   * The file does not load, or its run failed: then these are the errors of `end` again. With an empty list, all is well.
   * It comes with every change, and on every connection once what has been recorded has been sent.
   */
  errors(file: string, errors: readonly LoadError[]): void;
  /** `taktsim view focus` points to a component at a moment, in seconds; null leaves that part as it is. */
  focus(component: string | null, time: number | null): void;
  /** The positions a person gave to stations, at first and whenever their file changes. */
  layout(file: LayoutFile): void;
  /** The shapes of the file beside the model, before the first drawing and whenever that file changes. */
  shapes(file: ShapesFile): void;
  /** What `taktsim explain` found of this run, before its first block; null if nothing was explained. */
  explained(answer: Explained | null): void;
  /** How well the line of this run fits measured data, before its first block; null if nobody asked for it. */
  fit(fit: Fit | null): void;
  /**
   * What each stop of the day cost that is shown, before the first block of its run, and again once it is known what the day
   * makes without those struck out; null if no day is shown.
   */
  day(day: Day | null): void;
  /** What the model says and may not mean, as `taktsim validate` warns of it: with every run, and when an edit changes it. */
  warnings(file: string, warnings: readonly LoadError[]): void;
  link(state: Link): void;
}

const HEADER = 0;
const BLOCK = 1;
const END = 2;
const ERRORS = 3;
const LAYOUT = 5;
const FOCUS = 6;
const SHAPES = 7;
const EXPLAINED = 8;
const WARNINGS = 9;
const FIT = 10;
const STOPS = 11;

/** Cuts a stream of bytes into frames. */
export class Frames {
  #parts: Uint8Array[] = [];
  #have = 0;
  #length = -1;
  readonly #frame: (kind: number, payload: Uint8Array) => void;

  constructor(frame: (kind: number, payload: Uint8Array) => void) {
    this.#frame = frame;
  }

  push(bytes: Uint8Array): void {
    this.#parts.push(bytes);
    this.#have += bytes.length;
    for (;;) {
      if (this.#length < 0) {
        if (this.#have < 4) return;
        const four = this.#take(4);
        this.#length = new DataView(four.buffer, four.byteOffset, 4).getUint32(0, true);
      }
      if (this.#have < this.#length) return;
      const frame = this.#take(this.#length);
      this.#length = -1;
      if (frame.length > 0) this.#frame(frame[0]!, frame.subarray(1));
    }
  }

  #take(count: number): Uint8Array {
    const taken = new Uint8Array(count);
    let at = 0;
    while (at < count) {
      const part = this.#parts[0]!;
      const some = Math.min(part.length, count - at);
      taken.set(part.subarray(0, some), at);
      at += some;
      if (some === part.length) this.#parts.shift();
      else this.#parts[0] = part.subarray(some);
    }
    this.#have -= count;
    return taken;
  }
}

/** Hands frames to a listener. Kinds it does not know are skipped. */
export function deliver(listener: Listener): (kind: number, payload: Uint8Array) => void {
  const json = (payload: Uint8Array): unknown => JSON.parse(new TextDecoder().decode(payload));
  // These come between a header and what follows of the run. A run without one may take the place of one with it.
  const awaited = new Set<number>();
  return (kind, payload) => {
    if (kind === BLOCK || kind === END) {
      if (awaited.delete(EXPLAINED)) listener.explained(null);
      if (awaited.delete(FIT)) listener.fit(null);
      if (awaited.delete(STOPS)) listener.day(null);
    }
    if (kind === HEADER) awaited.add(EXPLAINED).add(FIT).add(STOPS);
    else awaited.delete(kind);
    if (kind === HEADER) listener.start(json(payload));
    else if (kind === BLOCK) listener.block(payload);
    else if (kind === END) {
      const { errors = [], result = null } = json(payload) as { errors?: LoadError[]; result?: Result | null };
      listener.end(errors, result);
    } else if (kind === ERRORS) {
      const { file, errors } = json(payload) as { file: string; errors: LoadError[] };
      listener.errors(file, errors);
    } else if (kind === LAYOUT) listener.layout(json(payload) as LayoutFile);
    else if (kind === SHAPES) listener.shapes(json(payload) as ShapesFile);
    else if (kind === EXPLAINED) listener.explained(json(payload) as Explained);
    else if (kind === FIT) listener.fit(json(payload) as Fit);
    else if (kind === STOPS) listener.day(json(payload) as Day);
    else if (kind === WARNINGS) {
      const { file, warnings } = json(payload) as { file: string; warnings: LoadError[] };
      listener.warnings(file, warnings);
    } else if (kind === FOCUS) {
      const { component, time } = json(payload) as { component: string | null; time: number | null };
      listener.focus(component, time);
    }
  };
}

/** The server sends something every few seconds; after this long without a word it is gone. */
const SILENCE = 15_000;
const AGAIN = 2_000;
/** A page that is hidden this long lets go of its answer. */
const LEAVE = 1_000;
const HIDDEN = 'hidden';

/** What `listen` needs of the document: whether anybody can see it. */
export type Visible = Pick<Document, 'hidden' | 'addEventListener' | 'removeEventListener'>;

const shown = (page: Visible): Promise<void> =>
  new Promise((resolve) => {
    const look = (): void => {
      if (page.hidden) return;
      page.removeEventListener('visibilitychange', look);
      resolve();
    };
    page.addEventListener('visibilitychange', look);
    look();
  });

/**
 * Listens for as long as the page is open, or until something comes that the page cannot read. A browser has only about
 * six answers for one server at a time, and forgotten tabs must not use them up: a hidden page lets go of its answer,
 * and asks again when it is seen.
 */
export async function listen(url: string, listener: Listener, page: Visible = document): Promise<void> {
  for (;;) {
    await shown(page);
    const stop = new AbortController();
    let leaving: ReturnType<typeof setTimeout> | undefined;
    const look = (): void => {
      clearTimeout(leaving);
      if (!page.hidden) return;
      leaving = setTimeout(() => {
        stop.abort(HIDDEN);
      }, LEAVE);
    };
    page.addEventListener('visibilitychange', look);
    const wait = (): ReturnType<typeof setTimeout> =>
      setTimeout(() => {
        stop.abort();
      }, SILENCE);
    let quiet = wait();
    let reading = false;
    try {
      const answer = await fetch(url, { signal: stop.signal, cache: 'no-store' });
      if (!answer.ok || answer.body === null) throw new Error(`answer ${String(answer.status)}`);
      const frames = new Frames(deliver(listener));
      const reader = answer.body.getReader();
      listener.link('connected');
      for (;;) {
        const { done, value } = await reader.read();
        if (done) break;
        clearTimeout(quiet);
        quiet = wait();
        reading = true;
        frames.push(value);
        reading = false;
      }
    } catch (error) {
      if (stop.signal.reason !== HIDDEN) console.warn('taktsim view:', error);
    } finally {
      clearTimeout(quiet);
      clearTimeout(leaving);
      page.removeEventListener('visibilitychange', look);
      // Otherwise the answer stays open, and a browser has only a few of them for one server.
      stop.abort();
    }
    if (reading) {
      // The same bytes would come again.
      listener.link('unreadable');
      return;
    }
    if (stop.signal.reason === HIDDEN) continue;
    listener.link('lost');
    await new Promise((resolve) => setTimeout(resolve, AGAIN));
  }
}

/** So many characters of a saved recording are read between two pictures; four of them are three bytes. */
const AT_ONCE = 4 << 20;

/** Plays the frames that a saved page holds, as text in base64. */
export async function replay(text: string, listener: Listener): Promise<void> {
  listener.link('connected');
  try {
    const frames = new Frames(deliver(listener));
    for (let at = 0; at < text.length; at += AT_ONCE) {
      if (at > 0) await new Promise((resolve) => setTimeout(resolve));
      const bytes = atob(text.slice(at, at + AT_ONCE));
      frames.push(Uint8Array.from(bytes, (letter) => letter.charCodeAt(0)));
    }
  } catch (error) {
    console.warn('taktsim view:', error);
    listener.link('unreadable');
  }
}
