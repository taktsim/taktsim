// The page: what it shows, the clock, the hands, and the change to a new version of the model.
import { makeBatches } from './batch.ts';
import { drag, project, toPixels, unproject, zoomAt } from './camera.ts';
import type { Camera, Size } from './camera.ts';
import { aboutRun } from './connection.ts';
import type { Listener, LoadError } from './connection.ts';
import { Drawing } from './draw.ts';
import type { View } from './draw.ts';
import { clock, duration } from './format.ts';
import { Labels } from './labels.ts';
import { isBuffer, layOut } from './layout.ts';
import type { Layout, Place } from './layout.ts';
import type { Part } from './model.ts';
import { Panel } from './panel.ts';
import { BlockRecording } from './recording/recording.ts';
import type { Header } from './recording/recording.ts';
import { lightMap, SceneBuilder } from './scene.ts';
import type { Frame } from './scene.ts';
import { STEP } from './shaders.ts';
import { THEMES } from './theme.ts';
import type { ThemeName } from './theme.ts';
import type { Words } from './words.ts';

export const SPEEDS = [1, 10, 60, 600, 3600] as const;
/** How long the line takes to rise, and when it starts to play, in milliseconds. */
const RISE = 1000;
const START = 1700;
/** How long an edited line waits for the moment that was watched, before it is shown without it. */
const PATIENCE = 800;
/** Pixels per point, best first: a slow machine gets fewer, then no halo. */
const RATIOS = [2, 1.5, 1.25, 1];
const SLOW = 0.026;

/** One version of the model, with everything that draws it. */
interface Shown {
  readonly recording: BlockRecording;
  readonly layout: Layout;
  readonly scene: SceneBuilder;
  readonly labels: Labels;
  readonly panel: Panel;
  readonly born: number[];
}

function byId(id: string): HTMLElement {
  const found = document.getElementById(id);
  if (found === null) throw new Error(`the page has no #${id}`);
  return found;
}

export class App implements Listener {
  readonly #words: Words;
  readonly #drawing: Drawing;
  readonly #stage = byId('stage');
  readonly #slider = byId('time');
  readonly #calm = matchMedia('(prefers-reduced-motion: reduce)');
  #shown: Shown | null = null;
  /** A new version whose moment has not arrived yet, and since when it is waited for. */
  #next: { recording: BlockRecording; since: number } | null = null;
  #theme: ThemeName = 'dark';
  #time = 0;
  #speed = 60;
  #playing = false;
  #startAt = Infinity;
  #scrubbing = false;
  #selected = -1;
  #camera: Camera = { x: 0, z: 0, zoom: 20 };
  #goal: Camera = { x: 0, z: 0, zoom: 20 };
  /** The person moved the view: an edit must not move it back. */
  #moved = false;
  #size: Size = { width: 800, height: 500 };
  #awake = 0;
  #before = 0;
  #panelAt = 0;
  #quality = 0;
  #halo = true;
  #slow = 0.016;
  #judged = 0;
  readonly #view: View = {
    camera: [0, 0, 1, 1],
    middle: [0, 0, 1, 1],
    selected: [0, 0, 0, 0],
    options: [0.1, 0, 0],
    halo: true,
  };

  constructor(words: Words) {
    this.#words = words;
    this.#drawing = new Drawing(byId('drawing') as HTMLCanvasElement);
    this.#controls();
    this.#hands();
    this.#setTheme('dark');
    this.#setSpeed(60);
    this.#setPlaying(false);
    byId('waiting').textContent = words.waitingForRun;
    new ResizeObserver(() => {
      this.#resize();
    }).observe(this.#stage);
    requestAnimationFrame((now) => {
      this.#tick(now);
    });
  }

  // ---------- from the server ----------

  start(header: unknown): void {
    const recording = new BlockRecording(header as Header);
    this.#next = { recording, since: performance.now() };
    if (this.#shown === null) this.#take(recording);
    this.#wake();
  }

  block(bytes: Uint8Array): void {
    (this.#next?.recording ?? this.#shown?.recording)?.add(bytes);
    this.#wake();
  }

  end(): void {
    const recording = this.#next?.recording ?? this.#shown?.recording;
    if (recording !== undefined) recording.complete = true;
    this.#wake();
  }

  errors(file: string, errors: readonly LoadError[]): void {
    const run = aboutRun(errors);
    this.#stage.classList.toggle('stale', errors.length > 0 && !run && this.#shown !== null);
    if (errors.length === 0) {
      this.#notice([]);
      return;
    }
    const lines = errors.map((error) => {
      const where = error.line === undefined ? '' : `line ${String(error.line)}, `;
      return error.path === undefined ? error.message : `${where}${error.path}: ${error.message}`;
    });
    const last = this.#shown === null ? '' : ` ${this.#words.lastDrawing}`;
    this.#notice([run ? this.#words.runStopped(file) : `${this.#words.doesNotLoad(file)}${last}`, ...lines]);
    if (this.#shown === null) byId('waiting').textContent = '';
  }

  connected(yes: boolean): void {
    const link = byId('link');
    const file = this.#shown?.recording.file ?? '';
    link.textContent = yes ? (file === '' ? '' : this.#words.connected(file)) : this.#words.serverGone;
  }

  // ---------- versions of the model ----------

  /** Shows a version. What was there before keeps standing; what is new rises from the floor. */
  #take(recording: BlockRecording): void {
    const { model } = recording;
    const old = this.#shown;
    const now = performance.now();
    const layout = layOut(model);
    const batches = makeBatches(model.parts.length);
    const { left, right, back, front } = layout.bounds;
    const span = right - left + (front - back) * 0.4 || 1;
    const born = model.parts.map((part) => {
      const same = old?.recording.model.byId.get(part.id);
      if (this.#calm.matches || (same !== undefined && same.type === part.type)) return -Infinity;
      if (old !== null || part.type === 'Line') return now;
      const place = layout.places[part.index]!;
      return now + 100 + ((place.x - left + (front - place.z) * 0.4) / span) * RISE;
    });
    const actions = {
      select: (part: number): void => {
        this.#select(part);
      },
      goTo: (part: number): void => {
        this.#goTo(part);
      },
      wholeLine: (): void => {
        this.#select(-1);
        this.#fit();
      },
    };
    const id = old?.recording.model.parts[this.#selected]?.id;
    this.#shown = {
      recording,
      layout,
      born,
      scene: new SceneBuilder(model, layout, batches),
      labels: new Labels(byId('labels'), model, layout, this.#words, actions),
      panel: new Panel(byId('panel'), recording, this.#words, actions),
    };
    this.#drawing.use(batches, lightMap(layout));
    this.#select((id === undefined ? undefined : model.byId.get(id)?.index) ?? -1);
    byId('name').textContent = model.name;
    document.title = `${model.name} · taktsim view`;
    byId('run').textContent = this.#words.oneRun(recording.seed);
    byId('horizon').textContent = duration(recording.horizon);
    this.#slider.setAttribute('aria-valuemax', String(Math.round(recording.horizon)));
    this.connected(true);
    if (old === null) {
      this.#fit();
      Object.assign(this.#camera, this.#goal);
      if (!this.#calm.matches) {
        this.#camera.zoom *= 1.25;
        this.#startAt = now + START;
      }
    } else if (!this.#moved) this.#fit();
    this.#wake(3000);
  }

  /** Changes to the new version once it holds the moment that is watched, so that nothing flickers. */
  #change(now: number): void {
    if (this.#next === null) return;
    const { recording, since } = this.#next;
    if (this.#shown?.recording === recording) {
      if (recording.end > 0 || recording.complete) this.#next = null;
      return;
    }
    const there = recording.end >= this.#time;
    if (!there && !recording.complete && now - since < PATIENCE) return;
    this.#next = null;
    this.#stage.classList.remove('stale');
    this.#notice([]);
    this.#take(recording);
    if (there) return;
    if (recording.complete) {
      this.#time = recording.end;
      this.#setPlaying(false);
      this.#notice([this.#words.runEndsBefore(clock(recording.end))]);
    }
  }

  // ---------- one picture ----------

  #tick(now: number): void {
    requestAnimationFrame((next) => {
      this.#tick(next);
    });
    this.#change(now);
    if (now >= this.#startAt) {
      this.#startAt = Infinity;
      this.#setPlaying(true);
    }
    // A paused view at rest draws nothing.
    if (this.#shown === null || (!this.#playing && now > this.#awake)) {
      this.#before = 0;
      return;
    }
    const passed = this.#before === 0 ? 0.016 : (now - this.#before) / 1000;
    this.#before = now;
    this.#advance(Math.min(0.1, passed));
    this.picture(now, Math.min(0.1, passed));
    this.#judge(now, passed);
  }

  #advance(seconds: number): void {
    const { recording } = this.#shown!;
    if (!this.#playing || this.#scrubbing) return;
    // The run may still be computed: the clock waits at the end of what has arrived.
    if (recording.end < this.#time) return;
    this.#time = Math.min(recording.end, this.#time + seconds * this.#speed);
    if (this.#time < recording.end || !recording.complete) return;
    this.#setPlaying(false);
    this.#notice([this.#words.runEnds(clock(recording.end))]);
  }

  /** Draws the moment as it stands. */
  picture(now: number, seconds: number): void {
    const shown = this.#shown;
    if (shown === null) return;
    const { recording, layout, scene, labels, panel, born } = shown;
    const calm = this.#calm.matches;
    const camera = this.#camera;
    const follow = calm ? 1 : 1 - Math.exp(-seconds * 9);
    for (const key of ['x', 'z', 'zoom'] as const) camera[key] += (this.#goal[key] - camera[key]) * follow;
    const tracks = recording.at(this.#time);
    byId('waiting').textContent =
      tracks !== null
        ? ''
        : this.#time > 0
          ? this.#words.waitingForMoment(clock(this.#time))
          : this.#words.waitingForRun;

    const theme = THEMES[this.#theme];
    const frame: Frame = {
      time: this.#time,
      now,
      speed: this.#speed,
      paused: !this.#playing || this.#scrubbing,
      theme,
      calm,
      camera,
      size: this.#size,
      born,
    };
    scene.build(tracks, frame);
    this.#aim(layout, theme.floor);
    this.#drawing.draw(this.#view);
    labels.update(tracks, this.#time, camera, this.#size, this.#selected, (part) => now - born[part]! > 700);
    if (now - this.#panelAt > (this.#playing && this.#speed >= 600 ? 250 : 120)) {
      this.#panelAt = now;
      panel.update(tracks, this.#time);
      const text = clock(this.#time);
      byId('clock').textContent = text;
      this.#slider.setAttribute('aria-valuenow', String(Math.round(this.#time)));
      this.#slider.setAttribute('aria-valuetext', text);
    }
    const whole = Math.max(recording.horizon, recording.end) || 1;
    this.#slider.style.setProperty('--played', String(this.#time / whole));
    this.#slider.style.setProperty('--arrived', String(recording.end / whole));
  }

  /** Where the drawing looks, and the ring around what is selected. */
  #aim(layout: Layout, floor: number): void {
    const view = this.#view;
    const { width, height } = this.#size;
    const [right, up] = project(this.#camera.x, this.#camera.z);
    view.camera = [right, up, (2 * this.#camera.zoom) / width, (2 * this.#camera.zoom) / height];
    const box = layout.bounds;
    view.middle = [
      (box.left + box.right) / 2,
      (box.back + box.front) / 2,
      (box.right - box.left) / 2 + 16,
      (box.front - box.back) / 2 + 16,
    ];
    const place = layout.places[this.#selected];
    let ring = view.options[1];
    if (place === undefined) ring = ring < 0.01 ? 0 : ring * 0.8;
    else {
      const x = Math.max(place.left, place.right) + 0.4 + STEP;
      const z = Math.max(place.back, place.front) + 0.4 + STEP;
      view.selected = [place.x, place.z, x, z];
      ring += (1 - ring) * 0.2;
    }
    view.options = [floor, ring, this.#theme === 'light' ? 1 : 0];
    view.halo = this.#halo && this.#theme === 'dark';
  }

  /** A slow machine gets fewer pixels first, then no halo. */
  #judge(now: number, passed: number): void {
    if (passed > 0.5 || document.hidden) return;
    this.#slow = this.#slow * 0.95 + passed * 0.05;
    if (this.#slow < SLOW || now - this.#judged < 2000) return;
    this.#judged = now;
    this.#slow = 0.016;
    if (this.#quality < RATIOS.length - 1) {
      this.#quality++;
      this.#resize();
    } else this.#halo = false;
  }

  /** Keeps drawing for a moment, although nothing plays. */
  #wake(milliseconds = 1600): void {
    this.#awake = Math.max(this.#awake, performance.now() + milliseconds);
  }

  // ---------- the view ----------

  #resize(): void {
    const { width, height } = this.#stage.getBoundingClientRect();
    this.#size = { width: Math.max(50, width), height: Math.max(50, height) };
    this.#drawing.resize(this.#size.width, this.#size.height, Math.min(devicePixelRatio, RATIOS[this.#quality]!));
    if (!this.#moved) this.#fit();
    this.#wake();
  }

  #fit(): void {
    if (this.#shown === null) return;
    const { places } = this.#shown.layout;
    const box = { left: Infinity, right: -Infinity, low: Infinity, high: -Infinity };
    const add = (x: number, z: number, y: number): void => {
      const [right, up] = project(x, z, y);
      box.left = Math.min(box.left, right);
      box.right = Math.max(box.right, right);
      box.low = Math.min(box.low, up);
      box.high = Math.max(box.high, up);
    };
    for (const place of places) {
      add(place.x - place.left, place.z - place.back, 2.4);
      add(place.x + place.right, place.z + place.front, 0);
      add(place.x - place.left, place.z + place.front + 1.2, 0);
      add(place.x + place.right, place.z - place.back, 1);
    }
    const edge = this.#size.width < 600 ? 14 : 36;
    const zoom = Math.min(
      (this.#size.width - 2 * edge) / (box.right - box.left),
      (this.#size.height - 2 * edge - 30) / (box.high - box.low),
      60,
    );
    const [x, z] = unproject((box.left + box.right) / 2, (box.low + box.high) / 2 - 8 / zoom);
    this.#goal = { x, z, zoom };
    this.#moved = false;
    this.#wake();
  }

  #goTo(index: number): void {
    const place = this.#shown?.layout.places[index];
    const part = this.#shown?.recording.model.parts[index];
    if (place === undefined || part === undefined) return;
    const [right, up] = project(place.x, place.z, 0.8);
    const [x, z] = unproject(right, up);
    const across =
      part.type === 'Line' || isBuffer(part)
        ? Math.max(8.5, (place.left + place.right + place.back + place.front) * 0.9)
        : 8.5;
    this.#goal = { x, z, zoom: Math.min(this.#size.width / across, 86) };
    this.#moved = true;
    this.#wake();
  }

  #select(part: number): void {
    this.#selected = part;
    this.#shown?.panel.show(part);
    this.#panelAt = 0;
    document.body.classList.toggle('selecting', part >= 0);
    this.#wake();
  }

  #setTheme(name: ThemeName): void {
    this.#theme = name;
    document.documentElement.dataset['theme'] = name;
    byId('theme').textContent = name === 'dark' ? this.#words.toLight : this.#words.toDark;
    this.#drawing.colours(THEMES[name]);
    this.#wake();
  }

  // ---------- time ----------

  #setPlaying(yes: boolean): void {
    const recording = this.#shown?.recording;
    if (yes && recording?.complete === true && this.#time >= recording.end) this.#seek(0);
    this.#playing = yes;
    byId('play').textContent = yes ? this.#words.pause : this.#words.play;
    this.#panelAt = 0;
    this.#wake();
  }

  #setSpeed(speed: number): void {
    this.#speed = speed;
    for (const button of byId('speeds').querySelectorAll('button'))
      button.setAttribute('aria-pressed', String(button.value === String(speed)));
    this.#wake();
  }

  #seek(time: number): void {
    const recording = this.#shown?.recording;
    if (recording === undefined) return;
    this.#time = Math.max(0, Math.min(recording.end, time));
    this.#startAt = Infinity;
    this.#panelAt = 0;
    if (!this.#stage.classList.contains('stale')) this.#notice([]);
    this.#wake();
  }

  #notice(lines: readonly string[]): void {
    const notice = byId('notice');
    notice.hidden = lines.length === 0;
    notice.replaceChildren(
      ...lines.map((line) => {
        const p = document.createElement('p');
        p.textContent = line;
        return p;
      }),
    );
  }

  // ---------- hands ----------

  #controls(): void {
    const words = this.#words;
    byId('play').addEventListener('click', () => {
      this.#startAt = Infinity;
      this.#setPlaying(!this.#playing);
    });
    byId('theme').addEventListener('click', () => {
      this.#setTheme(this.#theme === 'dark' ? 'light' : 'dark');
    });
    const speeds = byId('speeds');
    speeds.setAttribute('aria-label', words.speed);
    for (const speed of SPEEDS) {
      const button = document.createElement('button');
      button.value = String(speed);
      button.textContent = `${String(speed)}×`;
      button.addEventListener('click', () => {
        this.#setSpeed(speed);
      });
      speeds.append(button);
    }
    const slider = this.#slider;
    slider.setAttribute('aria-label', words.time);
    const to = (event: PointerEvent): void => {
      const { left, width } = slider.getBoundingClientRect();
      const recording = this.#shown?.recording;
      if (recording !== undefined)
        this.#seek(((event.clientX - left) / width) * Math.max(recording.horizon, recording.end));
    };
    slider.addEventListener('pointerdown', (event) => {
      this.#scrubbing = true;
      slider.setPointerCapture(event.pointerId);
      to(event);
    });
    slider.addEventListener('pointermove', (event) => {
      if (this.#scrubbing) to(event);
    });
    for (const name of ['pointerup', 'pointercancel'] as const)
      slider.addEventListener(name, () => {
        this.#scrubbing = false;
        this.#wake();
      });
    addEventListener('keydown', (event) => {
      this.#key(event);
    });
  }

  #key(event: KeyboardEvent): void {
    if (event.ctrlKey || event.metaKey || event.altKey) return;
    const onButton = event.target instanceof HTMLButtonElement;
    const nth = SPEEDS.findIndex((speed) => speed === this.#speed);
    const step = Math.max(1, this.#speed);
    switch (event.key) {
      case ' ':
        if (onButton) return;
        this.#startAt = Infinity;
        this.#setPlaying(!this.#playing);
        break;
      case 'ArrowRight':
        this.#seek(this.#time + step);
        break;
      case 'ArrowLeft':
        this.#seek(this.#time - step);
        break;
      case '+':
        this.#setSpeed(SPEEDS[Math.min(SPEEDS.length - 1, nth + 1)]!);
        break;
      case '-':
        this.#setSpeed(SPEEDS[Math.max(0, nth - 1)]!);
        break;
      case 'Enter':
        if ((onButton && !event.target.matches('.label.selected')) || this.#selected < 0) return;
        this.#goTo(this.#selected);
        break;
      case 'f':
        this.#fit();
        break;
      case 'Escape':
        if (this.#selected >= 0) this.#select(-1);
        else this.#fit();
        break;
      default:
        return;
    }
    event.preventDefault();
  }

  #hands(): void {
    const stage = this.#stage;
    const fingers = new Map<number, [x: number, y: number]>();
    let moved = 0;
    let apart = 0;
    const local = (event: MouseEvent): [number, number] => {
      const { left, top } = stage.getBoundingClientRect();
      return [event.clientX - left, event.clientY - top];
    };
    const onLabel = (event: Event): boolean =>
      event.target instanceof Element && event.target.closest('.label') !== null;
    stage.addEventListener('pointerdown', (event) => {
      if (onLabel(event)) return;
      fingers.set(event.pointerId, local(event));
      moved = 0;
      apart = 0;
      stage.setPointerCapture(event.pointerId);
    });
    stage.addEventListener('pointermove', (event) => {
      const before = fingers.get(event.pointerId);
      const at = local(event);
      if (before === undefined) {
        stage.classList.toggle('over', !onLabel(event) && this.#under(at) >= 0);
        return;
      }
      const [dx, dy] = [at[0] - before[0], at[1] - before[1]];
      moved += Math.abs(dx) + Math.abs(dy);
      if (moved < 5) return;
      fingers.set(event.pointerId, at);
      this.#moved = true;
      this.#wake();
      const [a, b] = [...fingers.values()];
      if (a !== undefined && b !== undefined) {
        const distance = Math.hypot(a[0] - b[0], a[1] - b[1]);
        if (apart > 0) zoomAt(this.#goal, this.#size, (a[0] + b[0]) / 2, (a[1] + b[1]) / 2, distance / apart);
        apart = distance;
        return;
      }
      stage.classList.add('dragging');
      drag(this.#goal, dx, dy, this.#camera.zoom);
      this.#camera.x = this.#goal.x;
      this.#camera.z = this.#goal.z;
    });
    const up = (event: PointerEvent): void => {
      if (!fingers.delete(event.pointerId)) return;
      stage.classList.remove('dragging');
      apart = 0;
      if (moved >= 5 || event.type !== 'pointerup') return;
      const part = this.#under(local(event));
      if (part < 0 && this.#selected < 0) this.#fit();
      this.#select(part);
    };
    stage.addEventListener('pointerup', up);
    stage.addEventListener('pointercancel', up);
    stage.addEventListener('dblclick', (event) => {
      const part = onLabel(event) ? -1 : this.#under(local(event));
      if (part >= 0) this.#goTo(part);
    });
    stage.addEventListener(
      'wheel',
      (event) => {
        event.preventDefault();
        const [x, y] = local(event);
        zoomAt(this.#goal, this.#size, x, y, Math.exp(-event.deltaY * (event.ctrlKey ? 0.01 : 0.0016)));
        this.#moved = true;
        this.#wake();
      },
      { passive: false },
    );
  }

  /** The component under a pixel, or -1. */
  #under([px, py]: [number, number]): number {
    if (this.#shown === null) return -1;
    const { zoom } = this.#camera;
    let best = -1;
    let nearest = Infinity;
    const look = (part: Part, place: Place, dx: number, dz: number, height: number, reach: number): void => {
      const [x, y] = toPixels(this.#camera, this.#size, place.x + dx, place.z + dz, height);
      const distance = Math.hypot(px - x, (py - y) * 0.9) / zoom;
      if (distance < reach && distance < nearest) {
        nearest = distance;
        best = part.index;
      }
    };
    for (const part of this.#shown.recording.model.parts) {
      if (part.type === 'Line') continue;
      const place = this.#shown.layout.places[part.index]!;
      if (!isBuffer(part)) {
        look(part, place, 0, 0, 0.8, 1.55);
        continue;
      }
      const along = place.turned ? place.front : place.right;
      for (let s = -along + 0.4; s <= along; s += 0.8)
        look(part, place, place.turned ? 0 : s, place.turned ? s : 0, 0.1, 0.6);
    }
    return best;
  }
}
