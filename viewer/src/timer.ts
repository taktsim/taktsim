// How long the graphics chip works on a picture. Chrome and Edge tell, in steps of a tenth of a millisecond; Firefox and
// Safari don't.

interface TimerExtension {
  readonly TIME_ELAPSED_EXT: number;
  readonly GPU_DISJOINT_EXT: number;
}

export class ChipTimer {
  readonly #gl: WebGL2RenderingContext;
  #extension: TimerExtension | null = null;
  /** The question whose answer is awaited. One at a time: it comes some pictures later. */
  #asked: WebGLQuery | null = null;
  #asking = false;

  constructor(gl: WebGL2RenderingContext) {
    this.#gl = gl;
    this.again();
  }

  /** The context is new: what was asked of the old one is gone. */
  again(): void {
    this.#extension = this.#gl.getExtension('EXT_disjoint_timer_query_webgl2') as TimerExtension | null;
    this.#asked = null;
    this.#asking = false;
  }

  begin(): void {
    if (this.#extension === null || this.#asked !== null) return;
    this.#asked = this.#gl.createQuery();
    this.#gl.beginQuery(this.#extension.TIME_ELAPSED_EXT, this.#asked);
    this.#asking = true;
  }

  end(): void {
    if (!this.#asking) return;
    this.#asking = false;
    this.#gl.endQuery(this.#extension!.TIME_ELAPSED_EXT);
  }

  /** The milliseconds of one of the last pictures, once; `null` as long as there is nothing new. */
  read(): number | null {
    const [gl, asked] = [this.#gl, this.#asked];
    if (this.#extension === null || asked === null || this.#asking) return null;
    if (gl.getQueryParameter(asked, gl.QUERY_RESULT_AVAILABLE) !== true) return null;
    const nanoseconds = gl.getQueryParameter(asked, gl.QUERY_RESULT) as number;
    // The chip was taken away in between, or slept: the number means nothing.
    const broken = gl.getParameter(this.#extension.GPU_DISJOINT_EXT) as boolean;
    gl.deleteQuery(asked);
    this.#asked = null;
    return broken ? null : nanoseconds / 1e6;
  }
}
