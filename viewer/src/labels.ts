// The names on the drawing: page elements, so that they can be selected, read aloud and translated (ADR-0062 §5).
import { toPixels } from './camera.ts';
import type { Camera, Size } from './camera.ts';
import { duration } from './format.ts';
import { makeSign, setSign } from './icons.ts';
import type { Sign } from './icons.ts';
import { isBuffer } from './layout.ts';
import type { Layout } from './layout.ts';
import type { Model, Part } from './model.ts';
import type { ComponentTrack, Tracks } from './run.ts';
import { countInside, delivered, stateIndex } from './tracks.ts';
import type { Words } from './words.ts';

/** Below this zoom the names would cover the line. */
const FAR = 11;
/** From this zoom on every station says its state in words. */
const CLOSE = 46;

interface Label {
  readonly part: Part;
  readonly button: HTMLButtonElement;
  readonly sign: SVGSVGElement;
  readonly detail: HTMLSpanElement;
  shown: boolean;
}

export interface LabelActions {
  select(part: number): void;
  goTo(part: number): void;
}

export class Labels {
  readonly #host: HTMLElement;
  readonly #layout: Layout;
  readonly #words: Words;
  readonly #labels: (Label | undefined)[];
  readonly #parts: readonly Part[];
  readonly #actions: LabelActions;

  constructor(host: HTMLElement, model: Model, layout: Layout, words: Words, actions: LabelActions) {
    this.#host = host;
    this.#layout = layout;
    this.#words = words;
    this.#parts = model.parts;
    this.#labels = model.parts.map(() => undefined);
    this.#actions = actions;
    host.replaceChildren();
  }

  update(
    tracks: Tracks | null,
    time: number,
    camera: Camera,
    size: Size,
    selected: number,
    risen: (part: number) => boolean,
  ): void {
    this.#host.classList.toggle('far', camera.zoom < FAR);
    this.#host.classList.toggle('close', camera.zoom > CLOSE);
    if (camera.zoom < FAR) return;
    for (const part of this.#parts) {
      const [x, y] = this.#at(part, camera, size, selected === part.index);
      const visible = x > -90 && y > -30 && x < size.width + 90 && y < size.height + 20 && risen(part.index);
      let label = this.#labels[part.index];
      if (label === undefined) {
        if (!visible) continue;
        label = this.#labels[part.index] = this.#make(part);
      }
      if (label.shown !== visible) {
        label.shown = visible;
        label.button.hidden = !visible;
      }
      if (!visible) continue;
      label.button.style.transform = `translate(${String(Math.round(x))}px, ${String(Math.round(y + 3))}px) ${this.#anchor(part)}`;
      const track = tracks?.components[part.index] ?? null;
      const { sign, detail, tone } = this.#say(part, track, time);
      setSign(label.sign, sign);
      if (label.detail.textContent !== detail) label.detail.textContent = detail;
      label.button.className = `label ${tone}${selected === part.index ? ' selected' : ''}`;
    }
  }

  #make(part: Part): Label {
    const button = document.createElement('button');
    const name = document.createElement('b');
    const sign = makeSign();
    const detail = document.createElement('span');
    name.append(sign, part.id);
    button.append(name, detail);
    button.addEventListener('click', () => {
      this.#actions.select(part.index);
    });
    button.addEventListener('dblclick', () => {
      this.#actions.goTo(part.index);
    });
    this.#host.append(button);
    return { part, button, sign, detail, shown: true };
  }

  /** In front of a station; beside what stands behind the row, where the front is taken by its path. */
  #at(part: Part, camera: Camera, size: Size, selected: boolean): [number, number] {
    const place = this.#layout.places[part.index]!;
    const at = (x: number, z: number, y = 0): [number, number] => toPixels(camera, size, x, z, y);
    if (part.type === 'Line') return at(place.x + place.right, place.z - place.back);
    if (place.turned) return isBuffer(part) ? at(place.x + 1.3, place.z) : at(place.x, place.z - 1.9, 1.4);
    if (part.type === 'ShiftCalendar') return at(place.x, place.z + 0.7);
    const front = isBuffer(part)
      ? 0.8
      : part.type === 'Sink'
        ? 2
        : part.line >= 0
          ? place.front + 1.5
          : place.front + 0.3;
    return at(place.x, place.z + front + (selected && camera.zoom > 40 ? 1.1 : 0));
  }

  #anchor(part: Part): string {
    if (part.type === 'Line') return 'translate(12px, -60%)';
    return this.#layout.places[part.index]!.turned && !isBuffer(part) ? 'translate(-50%, -100%)' : 'translate(-50%, 0)';
  }

  #say(part: Part, track: ComponentTrack | null, time: number): { sign: Sign | null; detail: string; tone: string } {
    if (track === null) return { sign: null, detail: '', tone: '' };
    if (isBuffer(part))
      return { sign: null, detail: `${String(countInside(track, time))}/${String(part.capacity)}`, tone: 'always' };
    if (part.type === 'Sink') return { sign: null, detail: String(delivered(track, time)), tone: 'always' };
    if (track.line !== null) {
      const state = track.line.state[stateIndex(track.line, time)]!;
      return { sign: state, detail: this.#words.line[state], tone: state === 'down' ? 'always down' : 'always' };
    }
    if (track.calendar !== null) {
      const state = track.calendar.state[stateIndex(track.calendar, time)]!;
      return { sign: state, detail: this.#words.calendar[state], tone: 'always' };
    }
    if (track.station === null) return { sign: null, detail: '', tone: '' };
    const i = stateIndex(track.station, time);
    const state = track.station.state[i]!;
    const long = state === 'down' || state === 'setup';
    const words = this.#words.station[state];
    return {
      sign: state,
      detail: long ? `${words} ${duration(time - track.station.since[i]!)}` : words,
      tone: state === 'down' ? 'always down' : long ? 'always' : '',
    };
  }
}
