// The one open answer of the local server: frames of a length, a kind and a payload. It starts again when it breaks.

export interface LoadError {
  readonly type?: string;
  readonly message: string;
  readonly path?: string;
  readonly file?: string;
  readonly line?: number;
}

export interface Listener {
  /** A run starts: the header of its recording. */
  start(header: unknown): void;
  block(bytes: Uint8Array): void;
  /** The run ended. */
  end(end: unknown): void;
  /** The file does not load or its run failed (`aboutRun`); with an empty list, all is well again. */
  errors(file: string, errors: readonly LoadError[]): void;
  /** Whether the server answers. */
  connected(yes: boolean): void;
}

/** Whether the errors are about the run shown, which failed or grew too long, and not about a file that does not load. */
export const aboutRun = (errors: readonly LoadError[]): boolean =>
  errors.some(({ type }) => type !== undefined && /^(run|view)\./.test(type));

const HEADER = 0;
const BLOCK = 1;
const END = 2;
const ERRORS = 3;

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
  return (kind, payload) => {
    if (kind === HEADER) listener.start(json(payload));
    else if (kind === BLOCK) listener.block(payload);
    else if (kind === END) listener.end(json(payload));
    else if (kind === ERRORS) {
      const { file, errors } = json(payload) as { file: string; errors: LoadError[] };
      listener.errors(file, errors);
    }
  };
}

/** The server sends something every few seconds; after this long without a word it is gone. */
const SILENCE = 15_000;
const AGAIN = 2_000;

/** Listens for as long as the page is open. */
export async function listen(url: string, listener: Listener): Promise<never> {
  for (;;) {
    const stop = new AbortController();
    let quiet = setTimeout(() => {
      stop.abort();
    }, SILENCE);
    try {
      const answer = await fetch(url, { signal: stop.signal, cache: 'no-store' });
      if (!answer.ok || answer.body === null) throw new Error(`answer ${String(answer.status)}`);
      const frames = new Frames(deliver(listener));
      const reader = answer.body.getReader();
      listener.connected(true);
      for (;;) {
        const { done, value } = await reader.read();
        if (done) break;
        clearTimeout(quiet);
        quiet = setTimeout(() => {
          stop.abort();
        }, SILENCE);
        frames.push(value);
      }
    } catch (error) {
      console.warn('taktsim view:', error);
    } finally {
      clearTimeout(quiet);
    }
    listener.connected(false);
    await new Promise((resolve) => setTimeout(resolve, AGAIN));
  }
}
