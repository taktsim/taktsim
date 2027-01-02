// The page: what it shows, and the hands. What plays, and which version, is in playback.ts.
import { drag, project, toFloor, toPixels, unproject, zoomAt } from './camera.ts';
import type { Camera, Size } from './camera.ts';
import { Check, report } from './check.ts';
import type { Link, Listener } from './connection.ts';
import { Drawing } from './draw.ts';
import type { View } from './draw.ts';
import type { LoadError } from './error.ts';
import { canStop, findEvent, stopBeside } from './events.ts';
import { asArgument, clock, day, moment, timeOfDay } from './format.ts';
import { Answers, marksOf } from './first.ts';
import type { Explained } from './first.ts';
import { missesOf } from './fit.ts';
import type { Fit } from './fit.ts';
import { hand } from './icons.ts';
import { Labels } from './labels.ts';
import { canMove, isAside, isBuffer, layOut, nudged, settle, shapeUnder } from './layout.ts';
import type { Layout, Place } from './layout.ts';
import { Measure } from './measure.ts';
import { localAt } from './model.ts';
import type { Offset, Part } from './model.ts';
import { copyText } from './copy.ts';
import { layoutLines, noticeLines, shapesLines, warningLines } from './notice.ts';
import type { Warned } from './notice.ts';
import { readOrders } from './orders.ts';
import type { Orders } from './orders.ts';
import { Panel } from './panel.ts';
import { Playback } from './playback.ts';
import { ByHand, save } from './positions.ts';
import type { LayoutFile } from './positions.ts';
import { Quality, steps } from './quality.ts';
import { BlockRecording } from './recording/recording.ts';
import type { Header } from './recording/recording.ts';
import type { Result } from './result.ts';
import { readResults } from './results.ts';
import type { Results } from './results.ts';
import { batchesFor, lightMap, SceneBuilder } from './scene.ts';
import type { Frame } from './scene.ts';
import { isMissed, momentAt, placeOf } from './run.ts';
import { keep, setting } from './settings.ts';
import { STEP } from './shaders.ts';
import { NO_SHAPES, Shapes } from './shapes.ts';
import type { ShapesFile } from './shapes.ts';
import { marksOfDay, strike, withoutStruck } from './stops.ts';
import type { Day } from './stops.ts';
import { Strip } from './strip.ts';
import { THEMES } from './theme.ts';
import type { ThemeName } from './theme.ts';
import { countInside, delivered } from './tracks.ts';
import { german } from './words.de.ts';
import { english } from './words.ts';
import type { Words } from './words.ts';

export const SPEEDS = [1, 10, 60, 600, 3600] as const;
/** What the page is to measure, if anything. */
const asked = new URLSearchParams(location.search).get('measure');
/** How long the line takes to rise, and when it starts to play, in milliseconds. */
const RISE = 1000;
const START = 1700;
/** For so long, at the most, a late picture is put down to a run that arrives, in milliseconds. */
const ARRIVES = 5000;

/** One version of the model, with everything that draws it. */
interface Shown {
  readonly recording: BlockRecording;
  readonly layout: Layout;
  scene: SceneBuilder;
  labels: Labels;
  panel: Panel;
  readonly strip: Strip;
  readonly born: number[];
}

function byId(id: string): HTMLElement {
  const found = document.getElementById(id);
  if (found === null) throw new Error(`the page has no #${id}`);
  return found;
}

export class App implements Listener {
  #words: Words;
  readonly #drawing: Drawing;
  readonly #stage = byId('stage');
  readonly #slider = byId('time');
  readonly #calm = matchMedia('(prefers-reduced-motion: reduce)');
  #shown: Shown | null = null;
  readonly #playback = new Playback<BlockRecording>();
  /** None before the first answer. */
  #link: Link | null = null;
  /** What had the focus before the presentation. */
  #focused: HTMLElement | null = null;
  /** The build of the program that sent this page. */
  #build: string | undefined;
  /** Where a person put the stations. */
  readonly #byHand: ByHand;
  /** The shapes that a person or an agent gave to stations and units; none for a run without a file beside it. */
  #shapes = NO_SHAPES;
  /** What the program said last of their file. */
  #shapesFile: ShapesFile | null = null;
  /** What the model says and may not mean. */
  #warned: Warned | null = null;
  /** The warnings above the drawing: a person can fold them up, and then they stay so. */
  readonly #warnings = this.#foldable();
  /** What they say, to notice that it changes. */
  #warnedOf = '';
  readonly #answers = new Answers<Explained>();
  readonly #fits = new Answers<Fit>();
  readonly #days = new Answers<Day>();
  /** What came out of each run that has ended, with its orders if it has any. */
  readonly #results = new WeakMap<BlockRecording, { readonly results: Results; readonly orders: Orders | null }>();
  /** From the hand to the middle of the component it holds. */
  #held: { readonly id: string; readonly x: number; readonly z: number } | null = null;
  /** What a hand is moving, and where it has it. */
  #dragged: { readonly id: string; readonly x: number; readonly y: number } | null = null;
  /** Where `taktsim view focus` points, until the page has gone there. */
  #pointed: { readonly component: string | null; readonly time: number | null } | null = null;
  /** What was selected and how the view stood before that, and what it pointed to. */
  #left: { readonly selected: string | undefined; readonly camera: Camera; readonly moved: boolean } | null = null;
  #pointedTo = '';
  /** What was selected and where the view was to go when it had gone there. */
  #brought = '';
  readonly #movingLine = this.#moving();
  /** The lines above the drawing, to see when they change. */
  #said = '';
  #theme: ThemeName = 'dark';
  #startAt = Infinity;
  /** When the first drawing was shown. */
  #opened = Infinity;
  #selected = -1;
  #camera: Camera = { x: 0, z: 0, zoom: 20 };
  #goal: Camera = { x: 0, z: 0, zoom: 20 };
  /** Where the last picture had it. */
  #pictured: Camera = { x: 0, z: 0, zoom: 20 };
  /** The person moved the view: an edit must not move it back. */
  #moved = false;
  #size: Size = { width: 800, height: 500 };
  #awake = 0;
  #before = 0;
  #panelAt = 0;
  /** The step under way: a long quiet time takes more than one turn to search. */
  #found: { readonly search: ReturnType<typeof findEvent>; readonly direction: 1 | -1 } | null = null;
  readonly #quality = new Quality(steps(devicePixelRatio, true));
  /** Only for a page that is opened with `?measure`. */
  readonly #measure = asked === null ? null : new Measure();
  /** Only for one that is opened with `?measure=all`, or `=edits` by scripts/measure.ts. */
  readonly #check = asked === 'all' || asked === 'edits' ? this.#checked(asked === 'edits') : null;
  /** It waits for the person. */
  #toStart = this.#check !== null;
  /** The moment that the last picture showed; none if it had not arrived. */
  #drawn: number | null = null;
  #measuredAt = 0;
  /** Milliseconds that the last picture took to draw, and what else its turn did. */
  #drawingTook = 0;
  #worked = 0;
  /** When the version that is shown came. */
  #takenAt = 0;
  readonly #view: View = {
    camera: [0, 0, 1, 1],
    middle: [0, 0, 1, 1],
    selected: [0, 0, 0, 0],
    options: [0.1, 0, 0],
    halo: true,
  };

  /** In a `saved` page nobody can keep where a person puts a station. */
  constructor(words: Words, saved: boolean) {
    this.#words = words;
    this.#byHand = new ByHand(saved ? null : save, () => {
      this.#layOut(true);
    });
    this.#drawing = new Drawing(byId('drawing') as HTMLCanvasElement);
    this.#controls();
    this.#hands();
    // A hidden page gets no turns: what arrived meanwhile is drawn now.
    document.addEventListener('visibilitychange', () => {
      // The time it was hidden is no gap between two pictures.
      this.#before = 0;
      this.#quality.rest();
      this.#wake();
    });
    byId('drawing').addEventListener('webglcontextrestored', () => {
      this.#wake();
    });
    this.#name();
    this.#setTheme(setting('theme') === 'light' ? 'light' : 'dark');
    this.#setSpeed(60);
    this.#setPlaying(false);
    byId('waiting').textContent = words.waitingForRun;
    new ResizeObserver(() => {
      this.#resize();
    }).observe(this.#stage);
    // The strip has what the names and the clock beside it leave. When those get wider the browser would only squeeze it.
    new ResizeObserver(() => {
      this.#shown?.strip.change(this.#selected);
      this.#wake();
    }).observe(this.#slider);
    requestAnimationFrame((now) => {
      this.#tick(now);
    });
  }

  // ---------- from the server ----------

  start(header: unknown): void {
    const { build } = header as Header;
    this.#build ??= build;
    if (build !== this.#build) {
      // Another version of taktsim answers now, with a page of its own (ADR-0061 §5).
      location.reload();
      return;
    }
    this.#playback.begin(JSON.stringify(header), () => new BlockRecording(header as Header), performance.now());
    this.#wake();
  }

  block(bytes: Uint8Array): void {
    this.#playback.newest?.add(bytes);
    this.#wake();
  }

  end(errors: readonly LoadError[], result: Result | null): void {
    this.#playback.finish(errors);
    const { newest } = this.#playback;
    // The same run can come again.
    if (newest !== null && result !== null && !this.#results.has(newest)) {
      const told = {
        results: readResults(newest.model, result, newest.end),
        orders: readOrders(newest.document, result),
      };
      this.#results.set(newest, told);
      if (this.#shown?.recording === newest) this.#tell(newest, this.#shown.panel);
    }
    this.#wake();
  }

  errors(file: string, errors: readonly LoadError[]): void {
    this.#playback.report(file, errors);
    this.#wake();
  }

  warnings(file: string, warnings: readonly LoadError[]): void {
    this.#warned = { file, warnings };
    this.#wake();
  }

  focus(component: string | null, time: number | null): void {
    this.#pointed = { component, time };
    this.#wake();
  }

  layout(file: LayoutFile): void {
    this.#byHand.heard(file);
    this.#wake();
  }

  shapes(told: ShapesFile): void {
    // It comes with every edit of the model again.
    const all = ({ shapes, stations, units, other_units }: ShapesFile): string =>
      JSON.stringify([shapes, stations, units, other_units]);
    const before = this.#shapesFile;
    this.#shapesFile = told;
    this.#wake();
    if (before !== null && all(told) === all(before)) return;
    this.#shapes = new Shapes(told);
    const shown = this.#shown;
    if (shown === null) return;
    this.#layOut(true);
    this.#scene(shown);
  }

  explained(answer: Explained | null): void {
    this.#learn(this.#answers, answer);
  }

  fit(fit: Fit | null): void {
    this.#learn(this.#fits, fit);
  }

  day(day: Day | null): void {
    // The days before only lead to the one that is asked about.
    if (day !== null) this.#playback.newest?.showFrom(day.begins);
    this.#learn(this.#days, day);
    // The panel is made anew with each recording, and a screen reader only follows an element that stays.
    const said = (day === null ? null : withoutStruck(this.#words, day)) ?? '';
    const heard = byId('heard');
    if (heard.textContent !== said) heard.textContent = said;
  }

  /** Something was found of the newest run: the names and the panel say it. */
  #learn<T extends object>(all: Answers<T>, found: T | null): void {
    const { newest } = this.#playback;
    if (newest === null || !all.tell(newest, found)) return;
    const shown = this.#shown;
    if (shown?.recording === newest) {
      Object.assign(shown, this.#wordy(shown.recording, shown.layout));
      this.#select(this.#selected);
    }
    this.#wake();
  }

  link(state: Link): void {
    this.#link = state;
    // A stored run has no file to follow.
    const file = this.#shown?.recording.file ?? '';
    const words = this.#words;
    const text =
      state === 'lost'
        ? file === ''
          ? words.serverGone
          : `${words.serverGone}: ${words.notSeen}`
        : state === 'unreadable'
          ? words.unreadable
          : file === ''
            ? ''
            : words.connected(file);
    byId('link').textContent = text;
    this.#note();
  }

  // ---------- versions of the model ----------

  /** Shows a version. What was there before keeps standing; what is new rises from the floor. */
  #take(recording: BlockRecording): void {
    const { model } = recording;
    const old = this.#shown;
    const now = performance.now();
    this.#takenAt = now;
    const untouched = this.#brought === this.#stands();
    const layout = layOut(model, this.#byHand.positions, this.#shapes);
    const { left, right, back, front } = layout.bounds;
    const span = right - left + (front - back) * 0.4 || 1;
    const born = model.parts.map((part) => {
      const same = old?.recording.model.byId.get(part.id);
      if (this.#calm.matches || (same !== undefined && same.type === part.type)) return -Infinity;
      if (old !== null || part.type === 'Line') return now;
      const place = layout.places[part.index]!;
      return now + 100 + ((place.x - left + (front - place.z) * 0.4) / span) * RISE;
    });
    const id = old?.recording.model.parts[this.#selected]?.id;
    this.#shown = {
      recording,
      layout,
      born,
      scene: this.#scene({ recording, layout }),
      ...this.#wordy(recording, layout),
      strip: new Strip(
        this.#slider,
        byId('rows'),
        byId('tip'),
        recording,
        layout,
        old?.recording ?? null,
        now,
        this.#words,
      ),
    };
    this.#select((id === undefined ? undefined : model.byId.get(id)?.index) ?? -1);
    byId('name').textContent = model.name;
    document.title = `${model.name} · taktsim view`;
    this.#slider.setAttribute('aria-valuemin', String(Math.round(recording.from)));
    this.#slider.setAttribute('aria-valuemax', String(Math.round(recording.horizon)));
    if (this.#link !== null) this.link(this.#link);
    if (old === null) {
      this.#opened = now;
      this.#fit();
      Object.assign(this.#camera, this.#goal);
      if (!this.#calm.matches) {
        this.#camera.zoom *= 1.25;
        this.#startAt = now + START;
      }
    } else if (!this.#moved) this.#fit();
    // What the edit took away was not the person's own move.
    if (untouched) this.#brought = this.#stands();
    this.#wake(3000);
  }

  /** What fills the arrays that are drawn, and the arrays: a set for each version, and for each change of the shapes. */
  #scene(shown: Pick<Shown, 'recording' | 'layout'> & Partial<Pick<Shown, 'scene'>>): SceneBuilder {
    const { model } = shown.recording;
    shown.recording.beatsOf(new Set(shown.layout.places.flatMap(({ shape }, i) => (shape === null ? [] : [i]))));
    const batches = batchesFor(model, this.#shapes);
    this.#drawing.use(batches, lightMap(shown.layout));
    shown.scene = new SceneBuilder(model, shown.layout, batches, this.#shapes);
    return shown.scene;
  }

  /** The parts of a version that hold words. */
  #wordy(recording: BlockRecording, layout: Layout): Pick<Shown, 'labels' | 'panel'> {
    const actions = {
      select: (part: number): void => {
        this.#select(part);
      },
      goTo: (part: number): void => {
        this.#goTo(part);
      },
      seek: (time: number): void => {
        this.#playback.play(false);
        this.#seek(time);
      },
      canMove: (part: number): boolean => this.#byHand.open && canMove(recording.model.parts[part]),
      moved: (part: number): boolean => {
        const { positions, open } = this.#byHand;
        if (!open) return false;
        return part < 0
          ? recording.model.parts.some(({ id }) => positions.has(id))
          : positions.has(recording.model.parts[part]!.id);
      },
      putBack: (part: number): void => {
        const { parts } = recording.model;
        const back = part < 0 ? parts : [parts[part]!];
        this.#byHand.put(
          back.map(({ id }) => id),
          null,
        );
        this.#layOut(true);
      },
      strike,
      wholeLine: (): void => {
        this.#select(-1);
        this.#fit();
      },
    };
    const explained = this.#answers.of(recording);
    const fit = this.#fits.of(recording);
    const day = this.#days.of(recording);
    const marks = new Map([...missesOf(fit), ...marksOf(explained), ...marksOfDay(day)]);
    // In another language the lists stay as a person unfolded them.
    const folds = this.#shown?.recording === recording ? this.#shown.panel.folds : undefined;
    const panel = new Panel(byId('panel'), recording, this.#words, actions, { explained, fit, day }, folds);
    this.#tell(recording, panel);
    return {
      labels: new Labels(byId('labels'), recording.model, layout, this.#words, actions, marks),
      panel,
    };
  }

  /** Shows what came out of a run, if it has ended. */
  #tell(recording: BlockRecording, panel: Panel): void {
    const told = this.#results.get(recording);
    // They are of all the days that were played, not of the one that is shown.
    if (told === undefined || this.#days.of(recording) !== null) return;
    if (told.orders !== null) panel.tellOrders(told.orders);
    panel.tellResults(told.results);
  }

  #setLanguage(words: Words): void {
    this.#words = words;
    keep('language', words.language);
    document.documentElement.lang = words.language;
    this.#name();
    this.#said = '';
    this.#setTheme(this.#theme);
    if (this.#link !== null) this.link(this.#link);
    const shown = this.#shown;
    if (shown === null) return;
    Object.assign(shown, this.#wordy(shown.recording, shown.layout));
    shown.strip.speak(words);
    this.#select(this.#selected);
    this.#note();
  }

  /** What the numbers are of; and, while presenting, that they no longer follow the file. */
  #note(): void {
    const { recording } = this.#shown ?? {};
    const run = recording === undefined ? '' : this.#words.oneRun(recording.seed);
    byId('run').textContent = run;
    const lost = this.#link === 'connected' ? '' : byId('link').textContent;
    byId('note').textContent = [run, lost].filter((text) => text !== '').join('. ');
  }

  /** The words that never change while the page speaks one language. */
  #name(): void {
    const words = this.#words;
    const say = (id: string, text: string, name = text): void => {
      byId(id).textContent = text;
      byId(id).setAttribute('aria-label', name);
    };
    say('present', words.present);
    say('leave', words.leave);
    say('language', words.otherLanguage, words.otherLanguageName);
    byId('help').setAttribute('aria-label', words.keys);
    byId('help').title = words.keys;
    for (const [id, text] of [
      ['back', words.eventBefore],
      ['on', words.eventAfter],
      ['stop-back', words.toStopBefore],
      ['stop-on', words.toStopAfter],
    ] as const) {
      byId(id).title = text;
      byId(id).setAttribute('aria-label', text);
    }
    byId('speeds').setAttribute('aria-label', words.speed);
    this.#slider.setAttribute('aria-label', words.time);
    byId('keys-title').textContent = words.keys;
    byId('close').textContent = words.close;
    byId('copy').textContent = this.#toStart ? this.#words.startMeasuring : this.#words.copy;
    byId('keys')
      .querySelector('dl')!
      .replaceChildren(
        ...words.keyList.flatMap(([what, does]) => {
          const dt = document.createElement('dt');
          const dd = document.createElement('dd');
          dt.textContent = what;
          dd.textContent = does;
          return [dt, dd];
        }),
      );
  }

  /** Hides everything but the line, the clock, what was delivered and the strip. */
  #present(yes: boolean): void {
    document.body.classList.toggle('presenting', yes);
    // What had the focus may be hidden meanwhile.
    if (yes) {
      this.#focused = document.activeElement instanceof HTMLElement ? document.activeElement : null;
      this.#focused?.blur();
    } else {
      this.#focused?.focus();
      this.#focused = null;
    }
    this.#moved = false;
    this.#panelAt = 0;
    this.#wake();
  }

  // ---------- moved by hand ----------

  /** Lays the line out again, with what a hand has moved and is moving. */
  #layOut(done: boolean): void {
    this.#wake();
    const shown = this.#shown;
    if (shown === null) return;
    const { positions } = this.#byHand;
    const dragged = this.#dragged;
    const { model } = shown.recording;
    // Everything that draws holds this one object.
    Object.assign(
      shown.layout,
      layOut(model, dragged === null ? positions : new Map([...positions, [dragged.id, dragged]]), this.#shapes),
    );
    this.#panelAt = 0;
    if (!done) return;
    this.#drawing.light(lightMap(shown.layout));
    shown.strip.change(this.#selected);
    if (!this.#moved) this.#fit();
  }

  /** The selected component, if a hand can move it now. */
  #movable(): Part | null {
    const part = this.#shown?.recording.model.parts[this.#selected];
    return this.#byHand.open && canMove(part) ? part! : null;
  }

  /** Whether a hand at this point of the picture takes the selected component: on it, or on the floor in its ring. */
  #grabs(at: [number, number]): boolean {
    const part = this.#movable();
    if (part === null) return false;
    const under = this.#under(at);
    if (under >= 0) return under === part.index;
    const [x, z] = toFloor(this.#camera, this.#size, ...at);
    const [middleX, middleZ, halfX, halfZ] = this.#view.selected;
    return Math.abs(x - middleX) < halfX && Math.abs(z - middleZ) < halfZ;
  }

  /** Moves the selected component by some steps. */
  #nudge(dx: number, dy: number): void {
    const part = this.#movable();
    if (part === null) return;
    const { recording, layout } = this.#shown!;
    this.#moved = true;
    this.#byHand.put([part.id], nudged(recording.model, layout, part.index, dx, dy));
    this.#layOut(true);
  }

  // ---------- one picture ----------

  #tick(now: number): void {
    const started = performance.now();
    requestAnimationFrame((next) => {
      this.#tick(next);
    });
    const taken = this.#playback.change(now);
    if (taken !== null) this.#take(taken);
    this.#point();
    if (now >= this.#startAt) {
      this.#startAt = Infinity;
      this.#setPlaying(true);
    }
    // A few milliseconds in each turn, so that a long run fills the strip while the line plays on. An edited run is read
    // while it still waits to be shown.
    for (const from = performance.now(); performance.now() - from < 4 && this.#playback.newest?.survey() === true;)
      this.#wake(400);
    this.#search();
    // A paused view at rest draws nothing.
    if (this.#shown === null || (!this.#playback.playing && now > this.#awake)) {
      this.#say();
      this.#before = 0;
      this.#quality.rest();
      return;
    }
    const before = this.#before;
    const passed = before === 0 ? 0.016 : (now - before) / 1000;
    this.#before = now;
    this.#playback.advance(Math.min(0.1, passed));
    this.#say();
    this.#drawingTook = 0;
    this.picture(now, Math.min(0.1, passed));
    const script = performance.now() - started;
    if (before > 0) this.#judge(now, now - before, script);
    this.#worked = script - this.#drawingTook;
  }

  /** Follows `taktsim view focus`, once the newest version is on the page. */
  #point(): void {
    const recording = this.#shown?.recording;
    if (this.#pointed === null || recording === undefined || recording !== this.#playback.newest) return;
    const { component, time } = this.#pointed;
    this.#pointed = null;
    // A page that opens at a moment, such as with `--at`: the person was nowhere before.
    const opens = performance.now() - this.#opened < 1000 && this.#selected < 0 && !this.#moved;
    // Who has moved on by themselves since the last time wants to come back to here.
    if (this.#playback.movedOn || this.#brought !== this.#stands()) this.#stay();
    this.#left ??= {
      selected: recording.model.parts[this.#selected]?.id,
      camera: { ...this.#goal },
      moved: this.#moved,
    };
    const when = time === null ? '' : moment(time, recording.model.local, this.#words);
    this.#pointedTo = [component ?? '', when].filter((one) => one !== '').join(', ');
    // The line was about to play by itself: that is what the way back leads to.
    if (this.#startAt !== Infinity) this.#setPlaying(true);
    this.#startAt = Infinity;
    this.#playback.point(time);
    this.#found = null;
    this.#panelAt = 0;
    this.#wake();
    const part = component === null ? undefined : recording.model.byId.get(component);
    if (part !== undefined) {
      this.#select(part.index);
      this.#goTo(part.index);
    }
    this.#brought = this.#stands();
    if (opens) this.#stay();
  }

  /** What is selected, and where a person has put the view. */
  #stands(): string {
    return JSON.stringify([this.#shown?.recording.model.parts[this.#selected]?.id, this.#moved ? this.#goal : null]);
  }

  /** The person stays where `taktsim view focus` has brought them, or has gone on from there. */
  #stay(): void {
    this.#left = null;
    this.#playback.left = null;
  }

  /** Back to the moment, the component and the view that the person had before `taktsim view focus` moved them. */
  #back(): void {
    const { selected, camera, moved } = this.#left!;
    this.#left = null;
    this.#playback.back();
    this.#select(selected === undefined ? -1 : (this.#shown?.recording.model.byId.get(selected)?.index ?? -1));
    if (moved) {
      this.#goal = { ...camera };
      this.#moved = true;
    } else this.#fit();
  }

  /** The line that says who moved the view, with the way back. It stays the same one, so that its buttons keep the focus. */
  #moving(): HTMLElement {
    const line = document.createElement('p');
    const button = (press: () => void): HTMLElement => {
      const made = document.createElement('button');
      made.addEventListener('click', press);
      return made;
    };
    line.className = 'moving';
    line.append(
      document.createElement('span'),
      button(() => {
        this.#back();
      }),
      button(() => {
        this.#stay();
        this.#wake();
      }),
    );
    return line;
  }

  /** What a person can fold up, which is open at first. */
  #foldable(): HTMLDetailsElement {
    const made = document.createElement('details');
    made.open = true;
    made.append(document.createElement('summary'));
    return made;
  }

  /** The words that follow from what plays: the lines above the drawing, and the button. */
  #say(): void {
    const lines = [
      ...noticeLines(this.#words, this.#playback),
      ...shapesLines(this.#words, this.#shapesFile),
      ...layoutLines(this.#words, this.#byHand),
    ];
    const warned = warningLines(this.#words, this.#warned);
    const button = this.#playback.playing ? this.#words.pause : this.#words.play;
    const said = [
      button,
      String(this.#playback.stale),
      this.#left === null ? '' : this.#words.movedBy(this.#pointedTo),
      ...lines,
      // Apart from the errors: the same words can stand in either.
      JSON.stringify(warned),
    ].join('\n');
    if (said === this.#said) return;
    this.#said = said;
    byId('play').setAttribute('aria-label', button);
    byId('play').title = button;
    byId('play').replaceChildren(hand(this.#playback.playing ? 'pause' : 'play'));
    this.#stage.classList.toggle('stale', this.#playback.stale);
    const notice = byId('notice');
    const moving = this.#movingLine;
    [this.#words.movedBy(this.#pointedTo), this.#words.goBack, this.#words.stay].forEach((text, i) => {
      moving.children[i]!.textContent = text;
    });
    if (this.#left === null) moving.remove();
    else if (!moving.isConnected) notice.prepend(moving);
    for (const line of notice.querySelectorAll(':scope > p:not(.moving)')) line.remove();
    const paragraph = (line: string): HTMLElement => {
      const p = document.createElement('p');
      p.textContent = line;
      return p;
    };
    // The warnings stand last. They stay where they are, and as they are until they change: an element that moves loses
    // the focus, and one that is made again is read out again.
    const warnings = this.#warnings;
    if (warned === null) warnings.remove();
    else if (!warnings.isConnected) notice.append(warnings);
    const made = lines.map(paragraph);
    if (warned === null) notice.append(...made);
    else warnings.before(...made);
    const text = JSON.stringify(warned);
    if (warned !== null && text !== this.#warnedOf) {
      warnings.querySelector('summary')!.textContent = warned.title;
      for (const line of warnings.querySelectorAll('p')) line.remove();
      warnings.append(...warned.lines.map(paragraph));
    }
    this.#warnedOf = text;
    notice.hidden = notice.childElementCount === 0;
    if (this.#shown === null) byId('waiting').textContent = lines.length > 0 ? '' : this.#words.waitingForRun;
  }

  /** Draws the moment as it stands. */
  picture(now: number, seconds: number): void {
    const shown = this.#shown;
    if (shown === null) return;
    const { recording, layout, scene, labels, panel, strip, born } = shown;
    const calm = this.#calm.matches;
    const camera = this.#camera;
    const follow = calm ? 1 : 1 - Math.exp(-seconds * 9);
    for (const key of ['x', 'z', 'zoom'] as const) camera[key] += (this.#goal[key] - camera[key]) * follow;
    this.#slider.style.setProperty('--played', String(placeOf(recording, this.#playback.time)));
    // A jump with much to read takes a few turns, and until then the last picture stays.
    const time = recording.moment(this.#playback.time);
    if (time !== this.#playback.time) {
      this.#wake(400);
      if (time === this.#drawn) return;
    }
    const tracks = recording.at(time);
    byId('waiting').textContent =
      tracks !== null || this.#playback.problem !== null || isMissed(recording)
        ? ''
        : this.#playback.time > recording.end
          ? this.#words.waitingForMoment(moment(this.#playback.time, recording.model.local, this.#words))
          : this.#words.waitingForRun;

    const theme = THEMES[this.#theme];
    const frame: Frame = {
      time,
      now,
      speed: this.#playback.speed,
      paused: !this.#playback.playing || this.#playback.held,
      theme,
      calm,
      camera,
      size: this.#size,
      born,
    };
    this.#drawn = tracks === null ? null : time;
    scene.build(tracks, frame);
    this.#aim(layout, theme.floor);
    const from = performance.now();
    this.#drawing.draw(this.#view);
    this.#drawingTook = performance.now() - from;
    this.#pictured = { ...camera };
    const named = labels.update(tracks, time, camera, this.#size, this.#selected, (part) => now - born[part]! > 700);
    if (!named) this.#wake(100);
    if (now - this.#panelAt > (this.#playback.playing && this.#playback.speed >= 600 ? 250 : 120)) {
      this.#panelAt = now;
      panel.update(tracks, time);
      this.#clock(this.#playback.time, recording.model.local);
      // They keep the focus: another stop may come, or another station be selected.
      for (const [id, direction] of [
        ['stop-back', -1],
        ['stop-on', 1],
      ] as const)
        byId(id).setAttribute('aria-disabled', String(this.#stopBeside(recording, time, direction) === null));
      if (tracks !== null && document.body.classList.contains('presenting')) {
        const sinks = recording.model.parts.filter((part) => part.type === 'Sink');
        const count = sinks.reduce((sum, part) => sum + delivered(tracks.components[part.index]!, time), 0);
        const number = document.createElement('b');
        number.textContent = String(count);
        byId('count').replaceChildren(number, ` ${this.#words.delivered}`);
      }
      this.#slider.setAttribute('aria-valuenow', String(Math.round(this.#playback.time)));
      this.#slider.setAttribute('aria-valuetext', moment(this.#playback.time, recording.model.local, this.#words));
    }
    strip.update(now);
  }

  /** The clock: the local date and time with the time since the start beside it, or that time alone. */
  #clock(time: number, offsets: readonly Offset[]): void {
    const local = localAt(offsets, time);
    const since = byId('since');
    since.hidden = local === null;
    if (local === null) {
      byId('clock').textContent = clock(time);
      return;
    }
    const date = document.createElement('small');
    date.textContent = day(local, this.#words, true);
    byId('clock').replaceChildren(date, ` ${timeOfDay(local)}`);
    since.children[0]!.textContent = this.#words.sinceStart;
    since.children[1]!.textContent = clock(time - (this.#shown?.recording.from ?? 0) + 1e-7);
    since.title = `--at ${asArgument(time)}`;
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
      const edge = 0.4 + STEP;
      // Around the shape and its plate together, not around the middle of the shape.
      if (place.shape === null)
        view.selected = [
          place.x,
          place.z,
          Math.max(place.left, place.right) + edge,
          Math.max(place.back, place.front) + edge,
        ];
      else
        view.selected = [
          place.x + (place.right - place.left) / 2,
          place.z + (place.front - place.back) / 2,
          (place.left + place.right) / 2 + edge,
          (place.back + place.front) / 2 + edge,
        ];
      ring += (1 - ring) * 0.2;
    }
    view.options = [floor, ring, this.#theme === 'light' ? 1 : 0];
    view.halo = this.#quality.step.halo;
  }

  /** After each picture: what it cost, and whether the next ones are to cost less. */
  #judge(now: number, passed: number, script: number): void {
    // While a run arrives the page takes in megabytes between two pictures, and that is not the drawing's fault. A very
    // long run arrives for longer than a slow machine should wait.
    const arrives = this.#playback.newest?.complete !== true && now - this.#takenAt < ARRIVES;
    const work = arrives ? passed : this.#worked;
    const picture = { passed, chip: this.#drawing.chip.read(), work };
    if (this.#quality.drawn(picture)) this.#resize();
    if (this.#measure === null) return;
    this.#measure.add({ ...picture, script });
    this.#check?.add({ ...picture, script });
    if (now - this.#measuredAt < 1000) return;
    this.#measuredAt = now;
    const measured = byId('measured');
    measured.hidden = false;
    // For scripts/pictures.ts, which waits until the whole run is on the page.
    measured.dataset['work'] = JSON.stringify({ whole: this.#whole(), size: this.#size, ...this.#drawing.work });
    // It has its own words there.
    if (this.#check !== null) return;
    // Somebody marks the text to copy it.
    if (measured.contains(getSelection()?.anchorNode ?? null) && getSelection()?.isCollapsed === false) return;
    const lines = this.#measure.lines(this.#drawing.work, this.#quality.step, this.#size);
    measured.querySelector('pre')!.textContent = lines.join('\n');
  }

  /** The whole newest run is on the page. */
  #whole(): boolean {
    const { newest } = this.#playback;
    return newest?.complete === true && newest.overview.till >= newest.end;
  }

  /** What the check of the targets asks of the page (check.ts). */
  #checked(edits: boolean): Check {
    const parts = (): readonly Part[] => this.#shown?.recording.model.parts ?? [];
    // oxlint-disable-next-line typescript/no-this-alias
    const app = this;
    return new Check(
      {
        get name() {
          return app.#shown?.recording.model.name ?? '';
        },
        get stations() {
          return parts().filter(canStop).length;
        },
        get units() {
          const tracks = app.#shown?.recording.at(app.#playback.time);
          const inside = parts().filter(({ type }) => type !== 'Source' && type !== 'Sink');
          return inside.reduce(
            (sum, { index }) => sum + countInside(tracks!.components[index]!, app.#playback.time),
            0,
          );
        },
        get whole() {
          return app.#whole();
        },
        get there() {
          return app.#drawn === app.#playback.time && app.#found === null;
        },
        get time() {
          return app.#playback.time;
        },
        get playing() {
          return app.#playback.playing;
        },
        get goal() {
          return { ...app.#goal };
        },
        get camera() {
          return app.#pictured;
        },
        get horizon() {
          return app.#shown?.recording.horizon ?? 0;
        },
        get selected() {
          return app.#selected;
        },
        get places() {
          return app.#someStations();
        },
        get drawing() {
          const { ratio, halo } = app.#quality.step;
          const [width, height] = [app.#size.width, app.#size.height].map(Math.round);
          return `${String(width)} x ${String(height)} points at ${ratio.toFixed(2)}, halo ${halo ? 'on' : 'off'}`;
        },
        get lowered() {
          const { step, best } = app.#quality;
          return step === best
            ? null
            : `${step.ratio.toFixed(2)} pixels a point${best.halo && !step.halo ? ', without the halo' : ''}`;
        },
      },
      edits,
    );
  }

  /** Where five stations are on the drawing, spread over the line; those that a hand can move, if there are any. */
  #someStations(): { station: number; x: number; y: number }[] {
    if (this.#shown === null) return [];
    const { recording, layout } = this.#shown;
    const stations = recording.model.parts.filter((part) => canStop(part) && part.type !== 'Line' && !isAside(part));
    const movable = stations.filter(canMove);
    const seen = (movable.length > 0 ? movable : stations)
      .map(({ index }) => {
        const place = layout.places[index]!;
        const [x, y] = toPixels(this.#camera, this.#size, place.x, place.z, 0.8);
        return { station: index, x, y };
      })
      .filter(({ x, y }) => x > 0 && y > 0 && x < this.#size.width && y < this.#size.height);
    return [0.5, 0.3, 0.7, 0.1, 0.9].flatMap((part) => seen[Math.floor(seen.length * part)] ?? []);
  }

  /** Keeps drawing for a moment, although nothing plays. */
  #wake(milliseconds = 1600): void {
    this.#awake = Math.max(this.#awake, performance.now() + milliseconds);
  }

  // ---------- the view ----------

  #resize(): void {
    const { width, height } = this.#stage.getBoundingClientRect();
    this.#size = { width: Math.max(50, width), height: Math.max(50, height) };
    this.#quality.offer(steps(devicePixelRatio, this.#theme === 'dark'));
    this.#drawing.resize(this.#size.width, this.#size.height, this.#quality.step.ratio);
    if (!this.#moved) this.#fit();
    this.#shown?.strip.change(this.#selected);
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
      add(place.x - place.left, place.z - place.back, Math.max(2.4, place.shape?.height ?? 0));
      add(place.x + place.right, place.z + place.front, 0);
      add(place.x - place.left, place.z + place.front + 1.2, 0);
      add(place.x + place.right, place.z - place.back, 1);
    }
    const edge = this.#size.width < 600 ? 14 : 36;
    // Of a low drawing the edges would leave the line nothing.
    const above = Math.min(2 * edge + 30, this.#size.height * 0.3);
    const zoom = Math.min(
      (this.#size.width - 2 * edge) / (box.right - box.left),
      (this.#size.height - above) / (box.high - box.low),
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
      part.type === 'Line' ||
      part.type === 'Operator' ||
      part.type === 'Equipment' ||
      isBuffer(part) ||
      place.shape !== null
        ? Math.max(8.5, (place.left + place.right + place.back + place.front) * 0.9)
        : 8.5;
    this.#goal = { x, z, zoom: Math.min(this.#size.width / across, 86) };
    this.#moved = true;
    this.#wake();
  }

  #select(part: number): void {
    this.#selected = part;
    this.#found = null;
    this.#shown?.panel.show(part);
    this.#shown?.strip.change(part);
    this.#panelAt = 0;
    document.body.classList.toggle('selecting', part >= 0);
    this.#wake();
  }

  #setTheme(name: ThemeName): void {
    this.#theme = name;
    // A name of its own: a site that shows a saved page may set `data-theme` for itself.
    document.documentElement.dataset['taktsimTheme'] = name;
    byId('theme').textContent = name === 'dark' ? this.#words.toLight : this.#words.toDark;
    this.#drawing.colours(THEMES[name]);
    this.#resize();
    this.#shown?.strip.change(this.#selected);
    this.#wake();
  }

  // ---------- time ----------

  #setPlaying(yes: boolean): void {
    this.#playback.play(yes);
    this.#found = null;
    this.#panelAt = 0;
    this.#wake();
  }

  #setSpeed(speed: number): void {
    this.#playback.speed = speed;
    for (const button of byId('speeds').querySelectorAll('button'))
      button.setAttribute('aria-pressed', String(button.value === String(speed)));
    this.#wake();
  }

  #seek(time: number): void {
    this.#playback.seek(time);
    this.#found = null;
    this.#startAt = Infinity;
    this.#panelAt = 0;
    this.#wake();
  }

  /** To the event before or after, or to the start of the stop before or after: of what is selected, or of anything. */
  #step(direction: 1 | -1, stops: boolean): void {
    const recording = this.#shown?.recording;
    if (recording === undefined) return;
    this.#playback.play(false);
    this.#startAt = Infinity;
    this.#wake();
    const { time } = this.#playback;
    if (stops) {
      const found = this.#stopBeside(recording, time, direction);
      if (found !== null) this.#seek(found);
      return;
    }
    // A key that is held down must not begin the same search again and again.
    if (this.#found?.direction !== direction)
      this.#found = { search: findEvent(recording, time, direction, this.#selected), direction };
    this.#search();
  }

  /** The start of a stop of what is selected. What never stops, such as a Buffer, has none of its own: then of anything. */
  #stopBeside({ model, overview }: BlockRecording, time: number, direction: 1 | -1): number | null {
    const part = canStop(model.parts[this.#selected]) ? this.#selected : -1;
    return stopBeside(overview.stops, time, direction, part);
  }

  /** Goes on with the step under way, for a few milliseconds. */
  #search(): void {
    if (this.#found === null) return;
    const { search } = this.#found;
    for (const from = performance.now(); performance.now() - from < 8;) {
      const { done, value } = search.next();
      if (done !== true) continue;
      this.#found = null;
      if (value !== null) this.#seek(value);
      return;
    }
  }

  // ---------- hands ----------

  #controls(): void {
    const copy = byId('copy');
    const measured = byId('measured');
    if (this.#check !== null) {
      measured.hidden = false;
      measured.querySelector('pre')!.textContent = this.#words.beforeMeasuring;
    }
    copy.addEventListener('click', () => {
      if (this.#toStart) {
        this.#toStart = false;
        copy.hidden = true;
        const says = (text: string): void => {
          measured.querySelector('pre')!.textContent = text;
        };
        void this.#check!.run((done, of) => {
          says(this.#words.measuring(done, of));
        }).then(
          (found) => {
            says(report(found).join('\n'));
            copy.hidden = false;
            copy.textContent = this.#words.copy;
          },
          (error: unknown) => {
            says(this.#words.notMeasured(String(error)));
            this.#toStart = true;
            copy.hidden = false;
          },
        );
        return;
      }
      void copyText(byId('measured').querySelector('pre')!).then((done) => {
        copy.textContent = done ? this.#words.copied : this.#words.copy;
        setTimeout(() => (copy.textContent = this.#words.copy), 2000);
      });
    });
    byId('play').addEventListener('click', () => {
      this.#startAt = Infinity;
      this.#setPlaying(!this.#playback.playing);
    });
    for (const [id, direction, stops] of [
      ['back', -1, false],
      ['on', 1, false],
      ['stop-back', -1, true],
      ['stop-on', 1, true],
    ] as const) {
      const button = byId(id);
      button.append(hand(id));
      button.addEventListener('click', (event) => {
        this.#step(direction, stops || event.shiftKey);
      });
    }
    byId('theme').addEventListener('click', () => {
      this.#setTheme(this.#theme === 'dark' ? 'light' : 'dark');
      keep('theme', this.#theme);
    });
    byId('language').addEventListener('click', () => {
      this.#setLanguage(this.#words.language === 'en' ? german : english);
    });
    byId('present').addEventListener('click', () => {
      this.#present(true);
    });
    byId('leave').addEventListener('click', () => {
      this.#present(false);
    });
    const keys = byId('keys') as HTMLDialogElement;
    byId('help').addEventListener('click', () => {
      keys.showModal();
    });
    byId('close').addEventListener('click', () => {
      keys.close();
    });
    const speeds = byId('speeds');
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
    const to = (event: PointerEvent): void => {
      const { left, width } = slider.getBoundingClientRect();
      const recording = this.#shown?.recording;
      if (recording === undefined) return;
      this.#seek(momentAt(recording, (event.clientX - left) / width));
    };
    slider.addEventListener('pointerdown', (event) => {
      this.#playback.held = true;
      slider.setPointerCapture(event.pointerId);
      to(event);
    });
    slider.addEventListener('pointermove', (event) => {
      if (this.#playback.held) to(event);
      const { left, top } = slider.getBoundingClientRect();
      this.#shown?.strip.point(event.clientX - left, event.clientY - top);
    });
    slider.addEventListener('pointerleave', () => {
      this.#shown?.strip.leave();
    });
    for (const name of ['pointerup', 'pointercancel'] as const)
      slider.addEventListener(name, () => {
        this.#playback.held = false;
        this.#wake();
      });
    addEventListener('keydown', (event) => {
      this.#key(event);
    });
  }

  #key(event: KeyboardEvent): void {
    if ((byId('keys') as HTMLDialogElement).open) return;
    if (event.ctrlKey && !event.altKey && !event.metaKey) {
      const by = { ArrowRight: [1, 0], ArrowLeft: [-1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] }[event.key];
      if (by !== undefined) this.#nudge(by[0]!, by[1]!);
      else if (event.key.toLowerCase() === 'z' && !event.shiftKey && this.#byHand.undo()) this.#layOut(true);
      else return;
      event.preventDefault();
      return;
    }
    if (event.ctrlKey || event.metaKey || event.altKey) return;
    // What unfolds the warnings is pressed like a button, and so is the mark of a stop.
    const onButton = ['button', 'input', 'summary'].includes((event.target as Element).localName);
    const nth = SPEEDS.findIndex((speed) => speed === this.#playback.speed);
    switch (event.key) {
      case ' ':
        if (onButton) return;
        this.#startAt = Infinity;
        this.#setPlaying(!this.#playback.playing);
        break;
      case 'ArrowRight':
        this.#step(1, event.shiftKey);
        break;
      case 'ArrowLeft':
        this.#step(-1, event.shiftKey);
        break;
      case '+':
        this.#setSpeed(SPEEDS[Math.min(SPEEDS.length - 1, nth + 1)]!);
        break;
      case '-':
        this.#setSpeed(SPEEDS[Math.max(0, nth - 1)]!);
        break;
      case 'Enter':
        if ((onButton && !(event.target as Element).matches('.label.selected')) || this.#selected < 0) return;
        this.#goTo(this.#selected);
        break;
      case 'f':
      case 'F':
        this.#fit();
        break;
      case 'p':
      case 'P':
        if (event.repeat) break;
        this.#present(!document.body.classList.contains('presenting'));
        break;
      case '?':
        (byId('keys') as HTMLDialogElement).showModal();
        break;
      case 'Escape':
        if (this.#dragged !== null) {
          this.#held = null;
          this.#dragged = null;
          this.#layOut(true);
        } else if (document.body.classList.contains('presenting')) this.#present(false);
        else if (this.#selected >= 0) this.#select(-1);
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
      event.target instanceof Element && event.target.closest('.label, #measured') !== null;
    const letGo = (): void => {
      if (this.#dragged === null) return;
      this.#dragged = null;
      this.#layOut(true);
    };
    stage.addEventListener('pointerdown', (event) => {
      if (onLabel(event)) return;
      fingers.set(event.pointerId, local(event));
      moved = 0;
      apart = 0;
      const part = this.#movable();
      this.#held = null;
      // A second finger zooms, and lets go of what the first has moved.
      if (fingers.size > 1) letGo();
      else if (part !== null && this.#grabs(local(event))) {
        const place = this.#shown!.layout.places[part.index]!;
        const [x, z] = toFloor(this.#camera, this.#size, ...local(event));
        this.#held = { id: part.id, x: place.x - x, z: place.z - z };
      }
      stage.setPointerCapture(event.pointerId);
    });
    stage.addEventListener('pointermove', (event) => {
      const before = fingers.get(event.pointerId);
      const at = local(event);
      if (before === undefined) {
        const part = onLabel(event) ? -1 : this.#under(at);
        stage.classList.toggle('over', part >= 0);
        stage.classList.toggle('movable', !onLabel(event) && this.#grabs(at));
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
      if (this.#held !== null) {
        // The one that was taken, whatever is selected meanwhile. A new version may not have it any more.
        const { recording, layout } = this.#shown!;
        const part = recording.model.byId.get(this.#held.id);
        if (part === undefined || !this.#byHand.open) return;
        const [x, z] = toFloor(this.#camera, this.#size, ...at);
        const to = settle(recording.model, layout, part.index, x + this.#held.x, z + this.#held.z);
        if (to.x === this.#dragged?.x && to.y === this.#dragged.y) return;
        this.#dragged = { id: part.id, ...to };
        this.#layOut(false);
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
      this.#held = null;
      const dragged = this.#dragged;
      if (dragged !== null) {
        this.#dragged = null;
        if (event.type === 'pointerup') this.#byHand.put([dragged.id], { x: dragged.x, y: dragged.y });
        this.#layOut(true);
      }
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
      if (place.shape !== null) {
        // The one in front of the others, before symbols that are not under the middle of the hand.
        const depth = shapeUnder(place, ...toFloor(this.#camera, this.#size, px, py));
        if (depth !== null && 0.4 - depth * 1e-4 < nearest) {
          nearest = 0.4 - depth * 1e-4;
          best = part.index;
        }
        continue;
      }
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
