// An error as the program tells it: of the model, of the files beside it, or of a run.

/** One step that mends an error: write a value at a path, or take out what is there. */
export interface FixStep {
  readonly action: string;
  readonly path: string;
  readonly value?: unknown;
}

/** An error, or a warning, as `taktsim validate --format json` prints it. */
export interface LoadError {
  readonly type?: string;
  readonly message: string;
  readonly path?: string;
  readonly file?: string;
  readonly line?: number;
  readonly found?: string;
  readonly allowed?: string;
  readonly example?: string;
  readonly fix?: readonly FixStep[];
  readonly time?: string;
}
