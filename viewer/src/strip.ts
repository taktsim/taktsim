// The strip of the run: what every station did over the whole run, to find a moment and to jump there (spec §14).
import { marks, moment } from './format.ts';
import type { Layout } from './layout.ts';
import { isBuffer } from './layout.ts';
import type { Part } from './model.ts';
import { column, STRETCHES } from './recording/overview.ts';
import type { Course, Look, Overview } from './recording/overview.ts';
import type { BlockRecording } from './recording/recording.ts';
import type { Words } from './words.ts';

/** More rows than this would be too thin to read. */
export const ROWS = 8;
/** Heights in points: the band of the ShiftCalendar, and the clock below the rows. */
const BAND = 6;
const CLOCK = 18;
/** The least distance between two times on the clock. */
const APART = 84;
/** And between their texts. */
const GAP = 6;

/** How long the strip of the version before stands until the new one has been read, in milliseconds. */
const HOLD = 800;

const watched = (part: Part): boolean =>
  !['Source', 'Sink', 'Buffer', 'Line', 'ShiftCalendar', 'Operator', 'Equipment'].includes(part.type);

/**
 * The rows, in the order of the flow. Of more than eight stations the first eight, until the run is complete; from then
 * on those that lost the most time. With a station or a Buffer selected, that one alone.
 */
export function chooseRows(
  parts: readonly Part[],
  layout: Layout,
  overview: Overview,
  complete: boolean,
  selected: number,
): number[] {
  const chosen = parts[selected];
  if (chosen !== undefined && (watched(chosen) || isBuffer(chosen) || chosen.type === 'Line')) return [selected];
  const place = (part: number): number => layout.places[part]!.x * 1000 + layout.places[part]!.z;
  const flow = (a: number, b: number): number => place(a) - place(b);
  const rows = parts.filter(watched).map((part) => part.index);
  rows.sort(flow);
  if (rows.length <= ROWS) return rows;
  if (complete) rows.sort((a, b) => overview.lost[b]! - overview.lost[a]!);
  return rows.slice(0, ROWS).sort(flow);
}

export class Strip {
  readonly #canvas: HTMLCanvasElement;
  readonly #names: HTMLElement;
  readonly #tip: HTMLElement;
  readonly #recording: BlockRecording;
  readonly #layout: Layout;
  readonly #calendar: number;
  #words: Words;
  #rows: number[] = [];
  #selected = -1;
  #complete = false;
  #drawn = -1;
  #stale = true;
  /** The change came with this picture. */
  #waits = false;
  #drawnAt = 0;
  /** After an edit: up to where the strip on the page reaches, and until when it may stand. */
  readonly #reach: number;
  readonly #until: number;

  constructor(
    host: HTMLElement,
    names: HTMLElement,
    tip: HTMLElement,
    recording: BlockRecording,
    layout: Layout,
    before: BlockRecording | null,
    now: number,
    words: Words,
  ) {
    this.#words = words;
    this.#reach = before?.overview.till ?? 0;
    this.#until = now + HOLD;
    this.#canvas = host.querySelector('canvas')!;
    this.#names = names;
    this.#tip = tip;
    this.#recording = recording;
    this.#layout = layout;
    this.#calendar = recording.model.parts.findIndex((part) => part.type === 'ShiftCalendar');
    const stations = Math.min(ROWS, recording.model.parts.filter(watched).length);
    const height = Math.max(3, stations) * 15 + CLOCK + (this.#calendar >= 0 ? BAND : 0);
    host.parentElement!.style.height = `${String(height)}px`;
  }

  /** The page speaks another language. */
  speak(words: Words): void {
    this.#words = words;
    this.change(this.#selected);
  }

  /** Something else is selected, or the colours or the size changed. */
  change(selected: number): void {
    this.#selected = selected;
    // The drawing and the panel answer first, and the strip a picture later.
    this.#waits = !this.#stale;
    this.#stale = true;
  }

  /** Draws the strip again if it is not up to date. */
  update(now: number): void {
    const { overview, complete } = this.#recording;
    const done = complete && overview.till >= this.#recording.end;
    // An edit must not empty the strip for the moment it takes to read the new run.
    if (!done && overview.till < this.#reach && now < this.#until) return;
    if (this.#waits) {
      this.#waits = false;
      return;
    }
    const grown = overview.till !== this.#drawn;
    // While blocks arrive, a few times a second is enough.
    if (!this.#stale && done === this.#complete && (!grown || now - this.#drawnAt < 200)) return;
    this.#stale = false;
    this.#complete = done;
    this.#drawn = overview.till;
    this.#drawnAt = now;
    this.#rows = chooseRows(this.#recording.model.parts, this.#layout, overview, done, this.#selected);
    this.#draw();
  }

  /** Says what is under the pointer. */
  point(x: number, y: number): void {
    const { width, height } = this.#canvas.getBoundingClientRect();
    const top = this.#top;
    const row = Math.floor(((y - top) / (height - CLOCK - top)) * this.#rows.length);
    const part = this.#recording.model.parts[this.#rows[Math.max(0, Math.min(this.#rows.length - 1, row))] ?? -1];
    const { from, horizon } = this.#recording;
    const time = from + Math.max(0, Math.min(1, x / width)) * (horizon - from);
    const when = moment(time, this.#recording.model.local, this.#words, false);
    this.#tip.textContent = part === undefined ? when : `${when}  ${part.id}`;
    this.#tip.hidden = false;
    const half = Math.max(70, this.#tip.offsetWidth / 2);
    this.#tip.style.left = `${String(Math.max(half, Math.min(width - half, x)))}px`;
  }

  leave(): void {
    this.#tip.hidden = true;
  }

  get #top(): number {
    return this.#calendar >= 0 ? BAND : 0;
  }

  #draw(): void {
    const canvas = this.#canvas;
    const { courses, till } = this.#recording.overview;
    const { parts } = this.#recording.model;
    const top = this.#top;
    // The names first: how wide they are decides what is left for the rows.
    this.#names.style.paddingTop = `${String(top)}px`;
    this.#names.style.paddingBottom = `${String(CLOCK)}px`;
    this.#names.replaceChildren(
      ...this.#rows.map((part) => {
        const name = document.createElement('div');
        name.textContent = parts[part]!.id;
        return name;
      }),
    );
    const { width, height } = canvas.getBoundingClientRect();
    if (width === 0) return;
    const ratio = Math.min(2, devicePixelRatio);
    canvas.width = Math.round(width * ratio);
    canvas.height = Math.round(height * ratio);
    const g = canvas.getContext('2d')!;
    g.scale(ratio, ratio);
    const style = getComputedStyle(document.documentElement);
    const colour = (name: string): string => style.getPropertyValue(`--${name}`).trim();
    const paint = new Paint(g, colour, 1 / ratio);
    // What has not been read yet stays empty, without the line that a waiting station stands on.
    const { from, horizon } = this.#recording;
    const known = width * Math.max(0, Math.min(1, (till - from) / (horizon - from || 1)));
    const tall = (height - CLOCK - top) / Math.max(1, this.#rows.length);
    if (this.#calendar >= 0) this.#row(paint, courses[this.#calendar]!, 0, BAND - 3, width, known);
    this.#rows.forEach((part, i) => {
      const y = top + i * tall + 1.5;
      paint.base(y + tall - 4, known);
      this.#row(paint, courses[part]!, y, tall - 3, width, known);
    });
    this.#clock(g, colour, width, height);
  }

  /** One row, a column at a time: work as a bar from below, what holds a station up as a pattern over the whole height. */
  #row(paint: Paint, course: Course, y: number, height: number, width: number, known: number): void {
    const buffer = course.fill !== null;
    const step = paint.point;
    const stretch = (x: number): number => Math.floor((x / width) * STRETCHES + 1e-6);
    let from = 0;
    let shown: Look = 'dark';
    for (let x = 0; x < known; x += step) {
      const first = Math.min(STRETCHES - 1, stretch(x));
      const { look, level } = column(course, first, Math.max(first + 1, Math.min(STRETCHES, stretch(x + step))));
      if (look !== shown) {
        paint.look(shown, from, y, x - from, height);
        from = x;
        shown = look;
      }
      if (look === 'dark' || look === 'lit') paint.level(level, x, y, height, buffer);
    }
    paint.look(shown, from, y, known - from, height);
  }

  #clock(g: CanvasRenderingContext2D, colour: (name: string) => string, width: number, height: number): void {
    const { from, horizon, model } = this.#recording;
    const whole = horizon - from;
    g.font = '12px "JetBrains Mono", monospace';
    g.textAlign = 'left';
    const all = marks(horizon, whole * (APART / width), model.local, this.#words).filter(({ time }) => time >= from);
    const shown = all.map(({ time, text }) => {
      const wide = g.measureText(text).width;
      const x = ((time - from) / whole) * width;
      const middle = x - wide / 2;
      // A text at an edge moves inside.
      const left = Math.max(0, Math.min(width - wide, middle));
      return { x, text, left, right: left + wide, moved: left !== middle };
    });
    shown.forEach(({ x, text, left, right, moved }, i) => {
      g.fillStyle = colour('line');
      g.fillRect(Math.min(x, width - 1), height - CLOCK, 1, 5);
      // Unless it then touches the next one, or stands at a mark that is only nearly the end.
      if (x > width - 24 && x < width - 1) return;
      if (moved && (right + GAP > (shown[i + 1]?.left ?? Infinity) || left - GAP < (shown[i - 1]?.right ?? -Infinity)))
        return;
      g.fillStyle = colour('ink-muted');
      g.fillText(text, left, height - 2);
    });
  }
}

/** The patterns of the drawing, flat. */
class Paint {
  /** The size of a point of the screen. */
  readonly point: number;
  readonly #g: CanvasRenderingContext2D;
  readonly #colour: (name: string) => string;
  readonly #hatch: CanvasPattern;
  readonly #dots: CanvasPattern;
  readonly #crosses: CanvasPattern;

  constructor(g: CanvasRenderingContext2D, colour: (name: string) => string, point: number) {
    this.#g = g;
    this.#colour = colour;
    this.point = point;
    const tile = (size: number, name: string, draw: (to: CanvasRenderingContext2D) => void): CanvasPattern => {
      const canvas = document.createElement('canvas');
      canvas.width = canvas.height = size / point;
      const to = canvas.getContext('2d')!;
      to.scale(1 / point, 1 / point);
      to.strokeStyle = to.fillStyle = colour(name);
      draw(to);
      const pattern = g.createPattern(canvas, 'repeat')!;
      pattern.setTransform(new DOMMatrix().scale(point));
      return pattern;
    };
    this.#hatch = tile(6, 'ink-muted', (to) => {
      to.lineWidth = 1.8;
      for (const at of [-6, 0, 6]) {
        to.beginPath();
        to.moveTo(at - 1, 7);
        to.lineTo(at + 7, -1);
        to.stroke();
      }
    });
    this.#dots = tile(4, 'ink-muted', (to) => {
      to.fillRect(0, 0, 2, 2);
    });
    this.#crosses = tile(8, 'ground', (to) => {
      to.lineWidth = 1.6;
      to.beginPath();
      to.moveTo(-1, -1);
      to.lineTo(9, 9);
      to.moveTo(9, -1);
      to.lineTo(-1, 9);
      to.stroke();
    });
  }

  base(y: number, width: number): void {
    this.#fill(this.#colour('unlit'), 0.6, 0, y, width, 1);
  }

  /** The level of one column: how much of it was work, or how full a Buffer was. */
  level(share: number, x: number, y: number, height: number, buffer: boolean): void {
    if (share <= 0) return;
    const tall = Math.max(1, height * share);
    this.#fill(
      this.#colour('ink'),
      buffer ? (share >= 1 ? 1 : 0.62) : 0.3 + 0.6 * share,
      x,
      y + height - tall,
      this.point,
      tall,
    );
  }

  look(look: Look, x: number, y: number, width: number, height: number): void {
    if (width <= 0) return;
    const muted = this.#colour('ink-muted');
    switch (look) {
      case 'dark':
      case 'lit':
        return;
      case 'down':
        // Crossed out as in the drawing: without its colour it would look like a station that always worked.
        this.#fill(this.#colour('signal'), 1, x, y, Math.max(1, width), height);
        this.#fill(this.#crosses, 1, x, y, width, height);
        return;
      case 'blocked':
        this.#fill(this.#hatch, 1, x, y, width, height);
        return;
      case 'unattended':
        this.#frame(this.#colour('ink'), x, y, width, height);
        return;
      case 'unequipped':
        for (const line of [y, y + (height - 2) / 2, y + height - 2])
          this.#fill(this.#colour('ink'), 0.8, x, line, width, 2);
        return;
      case 'setup':
        this.#fill(this.#dots, 1, x, y, width, height);
        return;
      case 'held':
        this.#fill(muted, 0.6, x, y + height / 2, width, height / 2);
        return;
      case 'stopped':
        this.#dashes(muted, 2, x, y, width, height);
        return;
      case 'break':
        this.#dashes(muted, 5, x, y, width, height);
        return;
      case 'off':
        this.#fill(this.#colour('unlit'), 1, x, y + height / 2, width, 1);
        return;
    }
  }

  #frame(colour: string, x: number, y: number, width: number, height: number): void {
    for (const line of [y, y + height - 1]) this.#fill(colour, 0.8, x, line, width, 1);
    for (const line of [x, x + width - 1]) this.#fill(colour, 0.8, line, y, Math.min(1, width), height);
  }

  #dashes(colour: string, length: number, x: number, y: number, width: number, height: number): void {
    for (let at = Math.ceil(x / (2 * length)) * 2 * length; at < x + width; at += 2 * length)
      for (const line of [y, y + height - 1]) this.#fill(colour, 1, at, line, Math.min(length, x + width - at), 1);
  }

  #fill(style: string | CanvasPattern, alpha: number, x: number, y: number, width: number, height: number): void {
    this.#g.globalAlpha = alpha;
    this.#g.fillStyle = style;
    this.#g.fillRect(x, y, width, height);
    this.#g.globalAlpha = 1;
  }
}
