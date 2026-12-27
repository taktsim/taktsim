// Where a person put the stations, and keeping it in the file beside the model. It knows no page, so that every order in
// which the answers can come is tested.
import type { LoadError } from './error.ts';
import type { Positions } from './layout.ts';

/** What the server says of the file of the positions. */
export interface LayoutFile {
  readonly file: string;
  readonly positions: Readonly<Record<string, { readonly x: number; readonly y: number }>>;
  /** Changes with the file. */
  readonly version: string;
  /** Why the file does not load; it then counts as empty. */
  readonly errors: readonly LoadError[];
}

/** What the server is asked to write, whole. */
export interface Wanted {
  readonly positions: LayoutFile['positions'];
  /** The version of the file it is based on. */
  readonly version: string;
}

/** The version after it was written, or why it was not: somebody else changed the file, or a sentence of the server. */
export type Saved = { readonly version: string } | 'changed' | { readonly message: string };

/** How many moves can be taken back. */
const UNDO = 50;

const text = (positions: LayoutFile['positions']): string =>
  JSON.stringify(Object.entries(positions).sort(([a], [b]) => (a < b ? -1 : 1)));

export class ByHand {
  positions: Positions = new Map();
  /** The file that the positions follow from; none for a run that has no file beside it: then nothing can be moved. */
  file: LayoutFile | null = null;
  /** Why the last move is not kept. */
  failed: Exclude<Saved, { readonly version: string }> | null = null;
  readonly #save: ((wanted: Wanted) => Promise<Saved>) | null;
  readonly #changed: () => void;
  #before: Positions[] = [];
  /** What the server said last, also if it was late news of this page's own writes. */
  #told: LayoutFile | null = null;
  /** The versions this page has written and not heard of yet. */
  readonly #own = new Set<string>();
  /** What is being written, as text. */
  #writing = '';
  /** There are moves after the one that is being written. */
  #again = false;
  /** Somebody else has changed the file since the write began: its answer is older than what the page knows. */
  #overtaken = false;

  /** Without `save` nothing can be moved. `changed` is called when the positions or what there is to say about them changed by themselves. */
  constructor(save: ((wanted: Wanted) => Promise<Saved>) | null, changed: () => void) {
    this.#save = save;
    this.#changed = changed;
  }

  /** Whether a hand may move anything. Not while the file does not load: a write would replace all that is in it. */
  get open(): boolean {
    return this.#save !== null && this.file?.errors.length === 0;
  }

  /** The server tells the file: at first, and whenever it changed. */
  heard(told: LayoutFile): void {
    this.#told = told;
    if (this.open && told.errors.length === 0) {
      if (told.version === this.file!.version) return;
      // News of this page's own writes, before the answer or long after it. The person may have moved on meanwhile.
      if (text(told.positions) === this.#writing || this.#own.delete(told.version)) return;
      if (this.#writing === '' && text(told.positions) === text(Object.fromEntries(this.positions))) {
        // The answer to a write was lost, but the write was not.
        this.file = told;
        this.failed = null;
        this.#changed();
        return;
      }
    }
    this.#take(told);
    this.#changed();
  }

  /** Somebody else has changed the file: it wins. While it does not load, everything stays where it was. */
  #take(told: LayoutFile): void {
    this.#overtaken = this.#writing !== '';
    if (this.#again) this.failed = 'changed';
    this.#again = false;
    this.#before = [];
    this.#own.clear();
    this.file = told;
    if (told.errors.length === 0) this.positions = new Map(Object.entries(told.positions));
  }

  /** Puts components somewhere, or with null back to where the layout puts them by itself. */
  put(ids: readonly string[], position: { readonly x: number; readonly y: number } | null): void {
    if (!this.open) return;
    this.#before = [...this.#before.slice(1 - UNDO), this.positions];
    const positions = new Map(this.positions);
    for (const id of ids)
      if (position === null) positions.delete(id);
      else positions.set(id, position);
    this.positions = positions;
    void this.#write();
  }

  /** Takes back the last move; `false` if there is none. */
  undo(): boolean {
    const before = this.open ? this.#before.pop() : undefined;
    if (before === undefined) return false;
    this.positions = before;
    void this.#write();
    return true;
  }

  /** Writes what stands now. One write at a time: each needs the version that the one before has made. */
  async #write(): Promise<void> {
    if (this.#writing !== '') {
      this.#again = true;
      return;
    }
    do {
      this.#again = false;
      this.#overtaken = false;
      const positions = Object.fromEntries(this.positions);
      this.#writing = text(positions);
      const answer = await this.#save!({ positions, version: this.file!.version });
      this.#answered(positions, answer);
      this.#changed();
    } while (this.#more());
  }

  #answered(positions: LayoutFile['positions'], answer: Saved): void {
    const written = this.#writing;
    this.#writing = '';
    const told = this.#told!;
    if (this.#overtaken) {
      if (typeof answer !== 'object' || !('version' in answer)) this.failed = answer;
      return;
    }
    const news = told.version !== this.file!.version;
    // Without an answer, the news of the file tells whether it was written.
    const heard = news && text(told.positions) === written ? told.version : null;
    const version = typeof answer === 'object' && 'version' in answer ? answer.version : heard;
    if (version !== null) {
      this.file = { ...this.file!, positions, version };
      this.failed = null;
      if (version !== told.version) this.#own.add(version);
      return;
    }
    // What the page took for late news of its own was somebody else who went back to it.
    if (answer === 'changed' && news) this.#take(told);
    this.failed = answer as Exclude<Saved, { readonly version: string }>;
    this.#again = false;
  }

  #more(): boolean {
    return this.#again;
  }
}

/** Asks the server to write the file. */
export async function save(wanted: Wanted): Promise<Saved> {
  try {
    const answer = await fetch('layout', {
      method: 'PUT',
      headers: { 'content-type': 'application/json' },
      body: JSON.stringify(wanted),
    });
    if (answer.status === 409) return 'changed';
    const said = (await answer.json()) as { version?: string; message?: string };
    if (answer.ok && said.version !== undefined) return { version: said.version };
    return { message: said.message ?? `answer ${String(answer.status)}` };
  } catch (error) {
    return { message: error instanceof Error ? error.message : String(error) };
  }
}
