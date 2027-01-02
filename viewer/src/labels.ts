// The names on the drawing: page elements, so that they can be selected, read aloud and translated (ADR-0062 §5).
import { toPixels } from './camera.ts';
import type { Camera, Size } from './camera.ts';
import { badge } from './first.ts';
import type { Mark } from './first.ts';
import { makeSign, setSign } from './icons.ts';
import type { Sign } from './icons.ts';
import { isBuffer } from './layout.ts';
import type { Layout } from './layout.ts';
import type { Model, Part } from './model.ts';
import { Plates } from './names.ts';
import type { Box } from './names.ts';
import type { Tracks } from './run.ts';
import { doingAt, lasted } from './sentence.ts';
import { countInside, delivered } from './tracks.ts';
import type { Words } from './words.ts';

/** Below this zoom the names would cover the line. */
const FAR = 11;
/** From this zoom on every station says its state in words. */
const CLOSE = 46;
/** Names made for one picture: hundreds at once would hold up the drawing while somebody zooms. */
const MADE_AT_ONCE = 24;

interface Label {
  readonly part: Part;
  readonly button: HTMLButtonElement;
  readonly sign: SVGSVGElement;
  readonly detail: HTMLSpanElement;
  shown: boolean;
  /** Its size, once it was asked for, and what it was asked for with: it changes with the words. */
  width: number;
  height: number;
  measured: string;
  /** Where it is, without giving way to plates. */
  x: number;
  y: number;
  /** The way on which it gave way in the last picture, or -1. */
  way: number;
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
  readonly #plates: Plates;
  /** What to change first, or what does not fit the measured data, by the id of the component. */
  readonly #marks: ReadonlyMap<string, Mark>;

  constructor(
    host: HTMLElement,
    model: Model,
    layout: Layout,
    words: Words,
    actions: LabelActions,
    marks: ReadonlyMap<string, Mark>,
  ) {
    this.#marks = marks;
    this.#host = host;
    this.#layout = layout;
    this.#words = words;
    this.#parts = model.parts;
    this.#labels = model.parts.map(() => undefined);
    this.#actions = actions;
    this.#plates = new Plates(layout);
    host.replaceChildren();
  }

  /** Moves the names and says what each part does; false while some are still to be made, for the next pictures. */
  update(
    tracks: Tracks | null,
    time: number,
    camera: Camera,
    size: Size,
    selected: number,
    risen: (part: number) => boolean,
  ): boolean {
    this.#host.classList.toggle('far', camera.zoom < FAR);
    this.#host.classList.toggle('close', camera.zoom > CLOSE);
    // From far away only the marked ones have their names.
    const far = camera.zoom < FAR;
    if (far && this.#marks.size === 0) return true;
    let made = 0;
    const shown: Label[] = [];
    for (const part of this.#parts) {
      if (far && !this.#marks.has(part.id)) continue;
      const [x, y] = this.#at(part, camera, size, selected === part.index);
      const visible = x > -90 && y > -30 && x < size.width + 90 && y < size.height + 20 && risen(part.index);
      let label = this.#labels[part.index];
      if (label === undefined) {
        if (!visible || ++made > MADE_AT_ONCE) continue;
        label = this.#labels[part.index] = this.#make(part);
      }
      if (label.shown !== visible) {
        label.shown = visible;
        label.button.hidden = !visible;
      }
      if (!visible) continue;
      const { sign, detail, tone } = this.#say(part, tracks, time);
      setSign(label.sign, sign);
      const name = `label ${tone}${selected === part.index ? ' selected' : ''}${this.#marks.has(part.id) ? ' first' : ''}`;
      if (label.detail.textContent !== detail || label.button.className !== name) {
        label.detail.textContent = detail;
        label.button.className = name;
      }
      [label.x, label.y] = [x, y + 3];
      shown.push(label);
    }
    this.#put(shown, camera, size, selected);
    return made <= MADE_AT_ONCE;
  }

  /** Puts the names where they belong, or beside the plates that they would cover. */
  #put(shown: readonly Label[], camera: Camera, size: Size, selected: number): void {
    this.#plates.look(camera, size);
    const { any } = this.#plates;
    // Sizes are asked for all together, before anything is moved: the page is then laid out once at most.
    const level = camera.zoom > CLOSE ? 'close' : camera.zoom < FAR ? 'far' : '';
    for (const label of shown) if (any || label.part.index === selected) measure(label, level);
    const placed: Box[] = [];
    const covering: [Label, Box][] = [];
    for (const label of shown) {
      const isSelected = selected === label.part.index;
      let { x } = label;
      // The words of the selected one stay in view as far as they fit, also on a phone. They leave with their station.
      if (isSelected && label.part.type !== 'Line') {
        const half = label.width / 2;
        const inside = Math.max(0, Math.min(size.width, x));
        x = Math.max(half, Math.min(size.width - half, inside)) + x - inside;
      }
      label.x = x;
      if (any) {
        const [right, down, across, along] = this.#anchor(label.part);
        const box = {
          left: x + right + across * label.width,
          top: label.y + down + along * label.height,
          width: label.width,
          height: label.height,
        };
        if (this.#plates.covered(box)) {
          covering.push([label, box]);
          continue;
        }
        placed.push(box);
      }
      label.way = -1;
      this.#move(label, 0, 0);
    }
    for (const [label, box] of covering) {
      const given = this.#plates.giveWay(box, placed, label.way, label.part.index === selected);
      // Its station still says its state, and the panel its name.
      if (given === null) {
        label.button.style.visibility = 'hidden';
        continue;
      }
      label.way = given.way;
      placed.push({ ...box, left: box.left + given.dx, top: box.top + given.dy });
      this.#move(label, given.dx, given.dy);
    }
  }

  #move({ part, button, x, y }: Label, dx: number, dy: number): void {
    const [right, down, across, along] = this.#anchor(part);
    const [left, top] = [Math.round(x + dx) + right, Math.round(y + dy) + down];
    button.style.visibility = '';
    button.style.transform = `translate(${String(left)}px, ${String(top)}px) translate(${String(across * 100)}%, ${String(along * 100)}%)`;
  }

  #make(part: Part): Label {
    const button = document.createElement('button');
    const name = document.createElement('b');
    const sign = makeSign();
    const detail = document.createElement('span');
    const mark = this.#marks.get(part.id);
    if (mark !== undefined) name.append(badge(this.#words, mark));
    name.append(sign, part.id);
    button.append(name, detail);
    button.addEventListener('click', () => {
      this.#actions.select(part.index);
    });
    button.addEventListener('dblclick', () => {
      this.#actions.goTo(part.index);
    });
    this.#host.append(button);
    return { part, button, sign, detail, shown: true, width: 0, height: 0, measured: '', x: 0, y: 0, way: -1 };
  }

  /** In front of a station; beside what stands behind the row, where the front is taken by its path. */
  #at(part: Part, camera: Camera, size: Size, selected: boolean): [number, number] {
    const place = this.#layout.places[part.index]!;
    const at = (x: number, z: number, y = 0): [number, number] => toPixels(camera, size, x, z, y);
    if (part.type === 'Line') return at(place.x + place.right, place.z - place.back);
    // Above a shape, as high as its farthest corner seems to be.
    const { shape } = place;
    if (place.turned && shape !== null)
      return at(place.x, place.z, shape.height + (shape.width + shape.depth) / 4 + 0.15);
    if (place.turned) return isBuffer(part) ? at(place.x + 1.3, place.z) : at(place.x, place.z - 1.9, 1.4);
    if (part.type === 'ShiftCalendar') return at(place.x, place.z + 0.7);
    if (part.type === 'Equipment') {
      // Above its floor, as high as its farthest corner: the line is in front of it.
      const [x] = at(place.x, place.z - place.back);
      return [x, at(place.x - place.left, place.z - place.back)[1]];
    }
    const front = isBuffer(part)
      ? 0.8
      : part.type === 'Sink'
        ? 2
        : part.line >= 0
          ? place.front + 1.5
          : place.front + 0.3;
    return at(place.x, place.z + front + (selected && camera.zoom > 40 ? 1.1 : 0));
  }

  /** How far a name is from its point: in pixels to the right and down, and in parts of its width and its height. */
  #anchor(part: Part): readonly [right: number, down: number, across: number, along: number] {
    if (part.type === 'Line') return [12, 0, 0, -0.6];
    const isAbove = part.type === 'Equipment' || (this.#layout.places[part.index]!.turned && !isBuffer(part));
    return isAbove ? [0, 0, -0.5, -1] : [0, 0, -0.5, 0];
  }

  #say(part: Part, tracks: Tracks | null, time: number): { sign: Sign | null; detail: string; tone: string } {
    if (tracks === null) return { sign: null, detail: '', tone: '' };
    const track = tracks.components[part.index]!;
    if (isBuffer(part))
      return { sign: null, detail: `${String(countInside(track, time))}/${String(part.capacity)}`, tone: 'always' };
    if (part.type === 'Sink') return { sign: null, detail: String(delivered(track, time)), tone: 'always' };
    const doing = doingAt(this.#words, part, tracks, time);
    if (doing === null) return { sign: null, detail: '', tone: '' };
    const { sign, stop } = doing;
    const waits = sign === 'unattended' || sign === 'unequipped';
    // The sign beside it says whether the stop is a breakdown or planned. Where people or equipment are missing, the words say it: the
    // name alone would read as if the repair were under way. How long they have been is in the panel.
    const brief = waits ? doing.brief : (stop ?? doing.brief);
    const long = track.station !== null && !waits && (sign === 'down' || sign === 'setup' || stop !== null);
    return {
      sign,
      detail: long ? `${brief} ${lasted(this.#words, doing, time)}` : brief,
      tone: sign === 'down' ? 'always down' : long || waits || track.station === null ? 'always' : '',
    };
  }
}

/** Asks for the size of a name, unless it is known: all letters are as wide, so that it changes with their number, the sign and the zoom. */
function measure(label: Label, level: string): void {
  const { button, detail, sign } = label;
  const measured = `${String(detail.textContent.length)} ${button.className} ${sign.getAttribute('class') ?? ''} ${level}`;
  if (label.measured === measured) return;
  label.measured = measured;
  [label.width, label.height] = [button.offsetWidth, button.offsetHeight];
}
