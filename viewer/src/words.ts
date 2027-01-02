// The texts the page shows (units and numbers are in format.ts), in one place, so that another language is another object of this type.
import type { Factor, OrderState } from './result.ts';
import type { CalendarState, LineState, PersonState, PieceState } from './run.ts';
import type { Does } from './waits.ts';

export interface Words {
  readonly language: 'en' | 'de';
  /** A number with so many digits after the point. */
  readonly number: (value: number, digits: number) => string;
  /** A date in short, the weekday from Sunday and the month from January on counted from 0. */
  readonly date: (weekday: number, day: number, month: number, year: number | null) => string;
  /** Below the time since the start of the run. */
  readonly sinceStart: string;
  readonly station: Readonly<Record<Does, string>>;
  readonly line: Readonly<Record<LineState, string>>;
  readonly calendar: Readonly<Record<CalendarState, string>>;
  /** On the drawing and in the list of stops, where `station` is too long. */
  readonly short: Readonly<Record<'lineEmpty' | 'lineChangeover', string>>;
  /** What a state of a station of a Line adds up to over a run: also what it waited for because of the Line. */
  readonly onLine: Readonly<Record<'blocked' | 'starved', string>>;
  /** What another does that a station waits on, as a sentence with its name. */
  readonly stationDoes: Readonly<Record<Does, (name: string) => string>>;
  /** The same in one of its own stops, with the name of that. */
  readonly stationStops: Readonly<Record<'breakdown' | 'planned', (name: string, stop: string) => string>>;
  readonly lineDoes: Readonly<Record<LineState, (name: string) => string>>;
  readonly holds: (name: string, count: number, capacity: number) => string;
  /** What people do at a station beside clearing one of its stops, which has a name of its own. */
  readonly tasks: Readonly<Record<'repair' | 'changeover' | 'load' | 'cycle' | 'unload', string>>;
  /** How many people of a group are free, or how many do what. */
  readonly freeOf: (free: number, people: number) => string;
  readonly group: Readonly<Record<PersonState, (count: number) => string>>;
  /** A group that a station waits for, as a sentence: how many of it are on the way, or what they do instead. */
  readonly comes: (name: string, count: number) => string;
  readonly groupDoes: (name: string, count: Readonly<Record<PersonState, number>>) => string;
  /** One person, with the station and the task there. */
  readonly personDoes: Readonly<Record<PersonState, (station: string, task: string) => string>>;
  /** The same of one at the station that is shown. */
  readonly here: Readonly<Record<'busy' | 'walking', (task: string) => string>>;
  readonly people: string;
  readonly peopleHere: string;
  readonly peopleShares: string;
  readonly peopleShare: Readonly<Record<PersonState, string>>;
  /** So many pieces of equipment are in a state, and at a component. */
  readonly pieces: Readonly<Record<PieceState, (count: number) => string>>;
  readonly piecesAt: (count: number, place: string) => string;
  /** Equipment that a station waits for, as a sentence: what its pieces do, and where those in use are. */
  readonly gearDoes: (name: string, count: Readonly<Record<PieceState, number>>, places: string) => string;
  /** One piece, with where the unit is that has it, and for how long it has been so. */
  readonly pieceDoes: Readonly<Record<PieceState, (place: string, duration: string) => string>>;
  /** The same of one at the component that is shown. */
  readonly pieceHere: (duration: string) => string;
  readonly equipment: string;
  readonly equipmentHere: string;
  /** The stations that wait for a piece of it. */
  readonly wantIt: string;
  readonly pieceShares: string;
  readonly pieceShare: Readonly<Record<PieceState, string>>;
  /** Who does a task, from the model. */
  readonly by: (who: string) => string;
  /** Who ends a breakdown: not who causes it. */
  readonly clearedBy: (who: string) => string;
  readonly byNumber: (people: number, who: string) => string;
  readonly or: string;
  /** What an empty Line waits for that has a unit in front of it. */
  readonly nextAdvance: string;
  readonly andMore: (others: number) => string;
  readonly oneRun: (seed: number | null) => string;
  readonly delivered: string;
  readonly perHour: (rate: string) => string;
  readonly onTheLine: string;
  readonly brokenDown: string;
  readonly stations: string;
  readonly noErrorBar: string;
  readonly wholeLine: string;
  readonly working: (share: string) => string;
  readonly since: (state: string, duration: string) => string;
  /** At least so long. */
  readonly over: (duration: string) => string;
  readonly workingOn: (unit: string, percent: string) => string;
  readonly unit: string;
  readonly variant: (name: string) => string;
  readonly order: (name: string) => string;
  readonly unitsOf: (count: number, capacity: number) => string;
  readonly nextToLeave: string;
  readonly byArrival: string;
  readonly byPriority: string;
  readonly nothingInside: string;
  readonly needs: (product: string) => string;
  readonly has: (count: number, needed: number) => string;
  readonly waitingInFront: string;
  readonly timeSoFar: string;
  readonly fromTheModel: string;
  readonly kindsOfStop: string;
  /** What a kind of stop is, by what it counts, and how long it takes. */
  readonly kindOfStop: (planned: boolean, after: string, lasts: string) => string;
  readonly stopAfter: Readonly<Record<'calendar_time' | 'running_time' | 'cycles', (count: string) => string>>;
  readonly takt: string;
  /** What to change first, as `taktsim explain` found it. */
  readonly first: {
    readonly title: string;
    /** What is to get better, and which way that is. */
    readonly goal: (more: boolean, what: string) => string;
    readonly metrics: Readonly<Record<string, string>>;
    readonly one: string;
    readonly several: (changes: number) => string;
    readonly none: string;
    /** Nothing was judged: from one run, or from several that do not say how much a value varies. */
    readonly oneRun: string;
    readonly notJudged: string;
    /** What gains does so by the same in every run, or is known from too few. */
    readonly sameGain: string;
    /** What a step is, and over how many runs it was tried. */
    readonly step: (runs: number) => string;
    readonly fromTo: (from: string, to: string) => string;
    readonly tenthLess: string;
    readonly stops: string;
    readonly places: string;
    /** Above the changes that were tried at one component. */
    readonly triedHere: string;
    readonly shows: (runs: number) => string;
    readonly evidence: Readonly<Record<string, string>>;
    readonly worse: (gain: string) => string;
    readonly noDifference: string;
    readonly mayBeChance: (gain: string) => string;
    readonly unjudged: (gain: string) => string;
    readonly failed: string;
    readonly noValue: string;
  };
  /** The orders at the end of the run. */
  readonly orders: {
    readonly title: string;
    /** What the list is about, and what a click does. */
    readonly wholeRun: string;
    readonly onTime: string;
    readonly inFull: string;
    readonly ofDue: (kept: number, due: number, share: string) => string;
    readonly noneDue: string;
    readonly states: Readonly<Record<OrderState, (count: number) => string>>;
    readonly lateBy: (time: string) => string;
    readonly lateSoFar: (time: string) => string;
    readonly earlyBy: (time: string) => string;
    /** Complete just when it was due. */
    readonly justOnTime: string;
    readonly due: (date: string) => string;
    readonly complete: (moment: string) => string;
    readonly left: (parts: number) => string;
    /** All parts of an order were scrapped. */
    readonly nothingLeft: string;
    readonly scrapped: (parts: number) => string;
  };
  /** Shows so many more rows of a list. */
  readonly more: (rows: number) => string;
  /** The results at the end of the run. */
  readonly results: {
    readonly title: string;
    /** What the numbers are about. */
    readonly wholeRun: string;
    readonly after: (from: string, to: string, how: string) => string;
    readonly foundInRun: string;
    readonly asStated: string;
    readonly tooShort: string;
    readonly mayBeLonger: string;
    readonly exact: string;
    /** From start to finish, on average. */
    readonly time: string;
    readonly timeTo: (sink: string) => string;
    readonly stations: string;
    readonly factors: Readonly<Record<Factor, string>>;
    readonly stops: string;
    readonly lineStops: string;
    readonly all: string;
    readonly count: string;
    readonly average: string;
    readonly noValue: string;
    readonly noValueAs: (why: string) => string;
    readonly nothingToMeasure: string;
    /** In place of the average length of a stop. */
    readonly neverCame: string;
    readonly noneEnded: string;
    readonly shifts: (calendar: string) => string;
    readonly inPart: (date: string) => string;
    /** What a metric is, by the word of its name; `stoppedBy` is of a Line. */
    readonly metrics: Readonly<Record<string, string>>;
    readonly longestStop: string;
    readonly stoppedBy: (station: string) => string;
    readonly statistics: {
      readonly median: string;
      readonly within: (share: string) => string;
      readonly longest: string;
      readonly shortest: string;
    };
    /** What limits a value. */
    readonly inside: (parts: number, time: string) => string;
    readonly unjudged: (stations: string) => string;
    readonly ownAverage: (stations: string) => string;
    readonly notReported: (what: string, why: string) => string;
    readonly andOthers: (names: string, others: number) => string;
  };
  readonly scrapped: string;
  readonly parameters: Readonly<Record<string, string>>;
  /** Stands where a parameter has a value for each variant and none besides. */
  readonly perVariant: string;
  readonly range: (from: string, to: string) => string;
  readonly rangeMostly: (from: string, to: string, mostly: string) => string;
  readonly average: (mean: string) => string;
  /** How long somebody who is missing stays away. */
  readonly inARow: (shifts: string) => string;
  readonly weibull: (scale: string, shape: string) => string;
  readonly eventBefore: string;
  readonly eventAfter: string;
  readonly stopsAndWaits: string;
  readonly play: string;
  readonly pause: string;
  readonly speed: string;
  readonly time: string;
  readonly toLight: string;
  readonly toDark: string;
  readonly present: string;
  readonly leave: string;
  readonly otherLanguage: string;
  /** In that language. */
  readonly otherLanguageName: string;
  readonly keys: string;
  readonly close: string;
  /** Before and while the page measures itself. */
  readonly beforeMeasuring: string;
  readonly startMeasuring: string;
  readonly measuring: (done: number, of: number) => string;
  readonly notMeasured: (why: string) => string;
  readonly copy: string;
  readonly copied: string;
  /** What to press or do, and what it does. */
  readonly keyList: readonly (readonly [string, string])[];
  readonly movedBy: (to: string) => string;
  readonly goBack: string;
  readonly stay: string;
  readonly putBack: string;
  readonly putAllBack: string;
  readonly howToMove: string;
  readonly layoutNotRead: (file: string) => string;
  readonly shapesNotRead: (file: string) => string;
  readonly notSaved: (why: string) => string;
  readonly layoutChanged: string;
  readonly waitingForRun: string;
  readonly waitingForMoment: (time: string) => string;
  readonly runEnds: (time: string) => string;
  readonly runEndsBefore: (time: string) => string;
  readonly doesNotLoad: (file: string) => string;
  /** So many warnings about the model. */
  readonly warnings: (count: number) => string;
  readonly lastDrawing: string;
  readonly runStopped: (file: string, time: string) => string;
  readonly cannotRun: (file: string) => string;
  readonly inLine: (number: number) => string;
  readonly found: (what: string) => string;
  readonly allowed: (what: string) => string;
  readonly example: (what: string) => string;
  readonly atTime: (time: string) => string;
  readonly fix: (steps: readonly string[]) => string;
  readonly set: (path: string, value: string) => string;
  readonly remove: (path: string) => string;
  readonly connected: (file: string) => string;
  readonly serverGone: string;
  readonly notSeen: string;
  readonly unreadable: string;
  readonly noWebGl: string;
}

const DAYS = ['Sun', 'Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat'];
const MONTHS = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec'];

export const english: Words = {
  language: 'en',
  number: (value, digits) => value.toFixed(digits),
  date: (weekday, day, month, year) =>
    `${DAYS[weekday]!} ${String(day)} ${MONTHS[month]!}${year === null ? '' : ` ${String(year)}`}`,
  sinceStart: 'since start',
  station: {
    idle: 'idle',
    busy: 'working',
    blocked: 'stuck: next station full',
    starved: 'waiting for parts',
    unattended: 'waiting for people',
    unequipped: 'waiting for equipment',
    down: 'broken down',
    setup: 'changing over',
    stopped: 'in a planned stop',
    off: 'planned time off',
    waiting: 'releasing parts',
    held: 'waiting for the line to move',
    advance: 'waiting for the line to move',
    lineEmpty: 'waiting for the line to run empty before the changeover',
    lineChangeover: 'waiting for the line to change over',
  },
  line: {
    empty: 'empty',
    running: 'running',
    overrun: 'waiting for a late station',
    blocked: 'stuck: next station full',
    down: 'broken down',
    setup: 'changing over together',
    stopped: 'in a planned stop',
    off: 'planned time off',
  },
  calendar: {
    working: 'working time',
    break: 'on a break',
    off: 'planned time off',
    planned_stop: 'in a planned stop',
  },
  short: { lineEmpty: 'waiting for the changeover', lineChangeover: 'waiting for the changeover' },
  onLine: { blocked: 'stuck or waiting for its line', starved: 'waiting for parts or its line' },
  stationDoes: {
    idle: (name) => `${name} has nothing to do right now.`,
    busy: (name) => `${name} is still working.`,
    blocked: (name) => `${name} cannot pass its part on.`,
    starved: (name) => `${name} is waiting for parts.`,
    down: (name) => `${name} is broken down.`,
    unattended: (name) => `${name} is waiting for people.`,
    unequipped: (name) => `${name} is waiting for equipment.`,
    setup: (name) => `${name} is changing over.`,
    stopped: (name) => `${name} is in a planned stop.`,
    off: (name) => `${name} is off, as planned.`,
    waiting: (name) => `${name} has not released the next part yet.`,
    held: (name) => `${name} is waiting for the line to move.`,
    advance: (name) => `${name} is waiting for the line to move.`,
    lineEmpty: (name) => `${name} is waiting for the line to run empty before the changeover.`,
    lineChangeover: (name) => `${name} is waiting for the line to change over.`,
  },
  stationStops: {
    breakdown: (name, stop) => `${name} is broken down: ${stop}.`,
    planned: (name, stop) => `${name} is in a planned stop: ${stop}.`,
  },
  lineDoes: {
    empty: (name) => `${name} is empty.`,
    running: (name) => `${name} is running.`,
    overrun: (name) => `${name} is waiting for a late station.`,
    blocked: (name) => `${name} cannot pass its parts on.`,
    down: (name) => `${name} is broken down.`,
    setup: (name) => `${name} is changing over.`,
    stopped: (name) => `${name} is in a planned stop.`,
    off: (name) => `${name} is off, as planned.`,
  },
  holds: (name, count, capacity) =>
    count === 0
      ? `${name} is empty.`
      : count >= capacity
        ? `${name} is full.`
        : `${name} holds ${String(count)} of ${String(capacity)}.`,
  tasks: {
    repair: 'repair',
    changeover: 'changeover',
    load: 'loading',
    cycle: 'work by hand',
    unload: 'unloading',
  },
  freeOf: (free, people) => `${String(free)} of ${String(people)} free`,
  group: {
    busy: (count) => `${String(count)} at a station`,
    walking: (count) => `${String(count)} on the way`,
    free: (count) => `${String(count)} free`,
    missing: (count) => `${String(count)} missing`,
    off: (count) => `${String(count)} off`,
  },
  comes: (name, count) => `${name}: ${String(count)} on the way or there.`,
  groupDoes: (name, { busy, walking, free, missing, off }) =>
    (busy + walking + free === 0
      ? `${name}: nobody is at work.`
      : free > 0
        ? `${name}: ${String(free)} of ${String(busy + walking + free + missing + off)} free, but more are needed or another task comes first.`
        : `${name}: ${busy + walking === 1 ? 'the only one at work is' : `all ${String(busy + walking)} at work are`} busy at another station.`) +
    (missing > 0 ? ` ${String(missing)} missing.` : ''),
  personDoes: {
    busy: (station, task) => `at ${station}: ${task}`,
    walking: (station, task) => `walks to ${station}: ${task}`,
    free: () => 'free',
    missing: () => 'missing',
    off: () => 'off',
  },
  here: { busy: (task) => `here: ${task}`, walking: (task) => `on the way: ${task}` },
  people: 'People',
  peopleHere: 'People here',
  peopleShares: 'Time of the people so far',
  peopleShare: { busy: 'at a station', walking: 'on the way', free: 'free', missing: 'missing', off: 'off' },
  pieces: {
    held: (count) => `${String(count)} in use`,
    returning: (count) => `${String(count)} on the way back`,
    free: (count) => `${String(count)} free`,
  },
  piecesAt: (count, place) => `${String(count)} at ${place}`,
  gearDoes: (name, { held, returning, free }, places) => {
    const does = [
      ...(held === 0 ? [] : [`${String(held)} in use${places === '' ? '' : ` (${places})`}`]),
      ...(returning === 0 ? [] : [`${String(returning)} on the way back`]),
      ...(free === 0 ? [] : [`${String(free)} free`]),
    ];
    return `${name}: ${does.join(', ')}.`;
  },
  pieceDoes: {
    held: (place, duration) => `at ${place}, with its unit for ${duration}`,
    returning: (_, duration) => `on the way back, for ${duration}`,
    free: (_, duration) => `free, for ${duration}`,
  },
  pieceHere: (duration) => `with its unit for ${duration}`,
  equipment: 'Equipment',
  equipmentHere: 'Equipment here',
  wantIt: 'Waiting for one',
  pieceShares: 'Time of the pieces so far',
  pieceShare: { held: 'in use', returning: 'on the way back', free: 'free' },
  by: (who) => `by ${who}`,
  clearedBy: (who) => `cleared by ${who}`,
  byNumber: (people, who) => `${String(people)} of ${who}`,
  or: ' or ',
  nextAdvance: 'The next part enters with the next takt.',
  andMore: (others) => `And ${String(others)} more.`,
  oneRun: (seed) => (seed === null ? 'one run' : `one run, seed ${String(seed)}`),
  delivered: 'delivered so far',
  perHour: (rate) => `${rate} per hour so far, in one run`,
  onTheLine: 'units on the line',
  brokenDown: 'stations broken down',
  stations: 'Stations',
  noErrorBar: 'One run, so these numbers have no error bar. For one: taktsim run <model> --seed 1..20',
  wholeLine: 'Whole line',
  working: (share) => `${share} working`,
  since: (state, duration) => `${state}, for ${duration}`,
  over: (duration) => `over ${duration}`,
  workingOn: (unit, percent) => `Working on ${unit}, ${percent} done.`,
  unit: 'a unit',
  variant: (name) => `variant ${name}`,
  order: (name) => `order ${name}`,
  unitsOf: (count, capacity) => `${String(count)} of ${String(capacity)}`,
  nextToLeave: 'In it, next to leave first',
  byArrival: 'In it, longest there first',
  byPriority: 'The one of the highest priority leaves next. Priorities are not shown.',
  nothingInside: 'Nothing at the moment.',
  needs: (product) => `On its trays, for one ${product}`,
  has: (count, needed) => `${String(count)}, needs ${String(needed)}`,
  waitingInFront: 'Waiting in front',
  timeSoFar: 'Time so far',
  fromTheModel: 'From the model',
  kindsOfStop: 'Its stops, from the model',
  kindOfStop: (planned, after, lasts) => `${planned ? 'planned' : 'breakdown'}, after ${after}, takes ${lasts}`,
  stopAfter: {
    calendar_time: (count) => `${count} by the calendar`,
    running_time: (count) => `${count} while it works`,
    cycles: (count) => (count === '1' ? 'each cycle' : `${count} cycles`),
  },
  takt: 'Takt',
  first: {
    title: 'What to change first',
    goal: (more, what) => `For ${more ? 'more' : 'less'} ${what}`,
    metrics: {
      throughput: 'parts per hour',
      delivered: 'finished parts',
      lead_time: 'time from start to finish',
      wip: 'work in the line',
      scrapped: 'scrap',
      oee: 'OEE',
    },
    one: 'The first brings most of all that was tried.',
    several: (changes) => `One of ${String(changes)} brings most, but they cannot be told apart. More runs would tell.`,
    none: 'No change is shown to help.',
    oneRun: 'Nothing can be said from one run. Explain an experiment with --seed 1..20.',
    notJudged: 'No change is judged better than another.',
    sameGain:
      'What gains here gains the same in every run, or is known from too few, so how sure it is cannot be said.',
    step: (runs) =>
      `Each is one small step, tried in ${runs === 1 ? 'one run' : `${String(runs)} runs`}. What it costs is not counted.`,
    fromTo: (from, to) => `from ${from} to ${to}`,
    tenthLess: '10 % less',
    stops: 'Stops',
    places: 'Places',
    triedHere: 'Tried here, and what it gains',
    shows: (runs) => (runs === 1 ? 'What the run shows of it' : `What ${String(runs)} runs show of it`),
    evidence: {
      stop_share: 'stopped',
      stops: 'number of stops',
      setup_share: 'changing over',
      setups: 'number of changeovers',
      scrap: 'scrap',
      rework: 'rework',
    },
    worse: (gain) => `${gain}, worse`,
    noDifference: 'no difference',
    mayBeChance: (gain) => `${gain}, may be chance`,
    unjudged: (gain) => `${gain}, not judged`,
    failed: 'its run failed',
    noValue: 'no value',
  },
  orders: {
    title: 'Orders at the end of the run',
    wholeRun:
      'Over the whole run, not up to the moment shown. A click on a complete order goes to the moment its last part left the line.',
    onTime: 'On time',
    inFull: 'On time and in full',
    ofDue: (kept, due, share) => `${String(kept)} of ${String(due)} due (${share})`,
    noneDue: 'None is due before the run ends.',
    states: {
      late: (count) => `Late (${String(count)})`,
      open: (count) => `Still open (${String(count)})`,
      on_time: (count) => `On time (${String(count)})`,
      not_due: (count) => `Not due yet (${String(count)})`,
    },
    lateBy: (time) => `${time} late`,
    lateSoFar: (time) => `${time} late so far`,
    earlyBy: (time) => `${time} early`,
    justOnTime: 'on time',
    due: (date) => `due ${date}`,
    complete: (moment) => `complete ${moment}`,
    left: (parts) => `${parts === 1 ? '1 part' : `${String(parts)} parts`} left, in the line or not yet released`,
    nothingLeft: 'all its parts were scrapped',
    scrapped: (parts) => (parts === 1 ? '1 part scrapped' : `${String(parts)} parts scrapped`),
  },
  more: (rows) => `Show ${String(rows)} more`,
  results: {
    title: 'Results at the end of the run',
    wholeRun: 'Over the whole run, not up to the moment shown.',
    after: (from, to, how) =>
      `From ${from} to ${to} of the run, not up to the moment shown. What came before is the warm-up, ${how}, and left out.`,
    foundInRun: 'found in this run',
    asStated: 'as the model says',
    tooShort: 'The run is too short to show its warm-up, so these have no value.',
    mayBeLonger: 'The warm-up may be longer than the run could show: try a longer horizon.',
    exact: 'The model draws no random numbers, so every run gives these numbers.',
    time: 'Time from start to finish, on average',
    timeTo: (sink) => `Time from start to finish at ${sink}, on average`,
    stations: 'OEE of each station',
    factors: { availability: 'availability', performance: 'performance', quality: 'quality' },
    stops: 'Its stops in the run, as a share of planned time',
    lineStops: 'What stopped the line, as a share of planned time',
    all: 'all together',
    count: 'number of stops',
    average: 'average length',
    noValue: 'no value',
    noValueAs: (why) => `no value: ${why}`,
    nothingToMeasure: 'nothing happened that it could measure',
    neverCame: 'no value: it never came',
    noneEnded: 'no value: none ended in this time',
    shifts: (calendar) => `Shifts of ${calendar}`,
    inPart: (date) => `${date}, in part`,
    metrics: {
      throughput: 'parts per hour',
      lead_time: 'time from start to finish',
      wip: 'parts inside',
      setup_share: 'changing over',
      stop_share: 'stopped',
      stops: 'number of stops',
      stop_length: 'average length of a stop',
    },
    longestStop: 'longest stop',
    stoppedBy: (station) => `stopped by ${station}`,
    statistics: {
      median: 'median',
      within: (share) => `${share} % of parts within`,
      longest: 'longest',
      shortest: 'shortest',
    },
    inside: (parts, time) =>
      `${time}: leaves out ${parts === 1 ? 'the 1 part' : `the ${String(parts)} parts`} still inside at the end.`,
    unjudged: (stations) => `Quality leaves out the parts not yet inspected at the end: ${stations}.`,
    ownAverage: (stations) =>
      `No ideal cycle time is stated for ${stations}. So performance is measured against the station’s own average time: about 100 % by construction, with no speed losses counted. State ideal_cycle_time to count them.`,
    notReported: (what, why) => `Not reported: ${what}: ${why}.`,
    andOthers: (names, others) => `${names} and ${String(others)} others`,
  },
  scrapped: 'scrapped so far',
  parameters: {
    cycle_time: 'Cycle time',
    cycle_by: 'Worked by',
    inspection_time: 'Inspection time',
    inspect_by: 'Inspected by',
    load: 'Loading',
    unload: 'Unloading',
    interarrival: 'Time between arrivals',
    mtbf: 'Time between failures',
    mttr: 'Repair time',
    repair_by: 'Repaired by',
    people: 'People',
    walking_time: 'Walk to a station',
    missing: 'Missing by chance',
    count: 'Pieces',
    return_time: 'Way back',
    uses: 'Uses while it works',
    attaches: 'Gives each unit',
    releases: 'Takes back',
    setup: 'Changeover',
    capacity: 'Units at once',
    scrap_rate: 'Scrap',
    rework_rate: 'Rework',
  },
  perVariant: 'per variant',
  range: (from, to) => `${from} to ${to}`,
  rangeMostly: (from, to, mostly) => `${from} to ${to}, mostly ${mostly}`,
  average: (mean) => `${mean} on average`,
  inARow: (shifts) => `${shifts} shifts in a row on average`,
  weibull: (scale, shape) => `Weibull, scale ${scale}, shape ${shape}`,
  eventBefore: 'To the event before; with Shift, to the stop before',
  eventAfter: 'To the event after; with Shift, to the stop after',
  stopsAndWaits: 'Stops and waits',
  play: 'Play',
  pause: 'Pause',
  speed: 'Speed',
  time: 'Time in the run',
  toLight: 'Light',
  toDark: 'Dark',
  present: 'Present',
  leave: 'Leave (Esc)',
  otherLanguage: 'DE',
  otherLanguageName: 'Sprache: Deutsch',
  keys: 'Keys and clicks',
  close: 'Close',
  keyList: [
    ['Click', 'select a station or a buffer'],
    ['Double click, Enter', 'go to it'],
    ['Esc, empty floor', 'clear, then the whole line'],
    ['Drag what is selected', 'move it'],
    ['Drag, wheel, pinch', 'move and zoom'],
    ['Space', 'play or pause'],
    ['Arrow left, right', 'event before, event after'],
    ['Shift with an arrow', 'breakdown, changeover or planned stop before, after'],
    ['+ −', 'faster, slower'],
    ['Tab', 'next station'],
    ['Ctrl with an arrow', 'move what is selected'],
    ['Ctrl Z', 'take back a move'],
    ['F', 'whole line'],
    ['P', 'presentation'],
    ['?', 'this list'],
  ],
  beforeMeasuring:
    'Measures for a minute how smooth this page is here.\nMake the window as large as the screen, then keep your hands off.',
  startMeasuring: 'Measure',
  measuring: (done, of) => `Measuring: ${String(done)} of ${String(of)} done. Please leave the page alone.`,
  notMeasured: (why) => `The measurement has failed. Please try again.\n${why}`,
  copy: 'Copy',
  copied: 'Copied',
  movedBy: (to) => `taktsim view focus has brought you to ${to}.`,
  goBack: 'Back to where I was',
  stay: 'Stay here',
  putBack: 'Put it back',
  putAllBack: 'Put all back',
  howToMove: 'Drag it to move it.',
  layoutNotRead: (file) =>
    `Where the stations stand is not read from ${file}: it does not load. Until it does, nothing can be moved.`,
  shapesNotRead: (file) => `${file} does not load. You see the last shapes that did.`,
  notSaved: (why) => `The move is not saved: ${why}`,
  layoutChanged: 'The move is not saved: the file with the positions has changed meanwhile. You see the file.',
  waitingForRun: 'Waiting for the run…',
  waitingForMoment: (time) => `The run has not reached ${time} yet.`,
  runEnds: (time) => `The run ends here, at ${time}.`,
  runEndsBefore: (time) => `The run ends at ${time}, before the moment you wanted to see.`,
  warnings: (count) => (count === 1 ? '1 warning about the model' : `${String(count)} warnings about the model`),
  doesNotLoad: (file) => `${file} does not load.`,
  lastDrawing: 'You see the last version that did.',
  runStopped: (file, time) => `The run of ${file} stopped at ${time}.`,
  cannotRun: (file) => `${file} cannot be run.`,
  inLine: (number) => `line ${String(number)}`,
  found: (what) => `Found: ${what}.`,
  allowed: (what) => `Allowed: ${what}.`,
  example: (what) => `Example: ${what}`,
  atTime: (time) => `At ${time} of the run.`,
  fix: (steps) => `Fix: ${steps.join(', then ')}`,
  set: (path, value) => `set ${path} to ${value}`,
  remove: (path) => `remove ${path}`,
  connected: (file) => `follows ${file}`,
  unreadable: 'this page cannot read what taktsim view sends: reload it',
  serverGone: 'taktsim view is no longer running',
  notSeen: 'changes to the file are not seen',
  noWebGl: 'This browser cannot draw the line: WebGL2 is switched off or not supported.',
};
