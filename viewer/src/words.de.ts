// The page in German. Names from the model, and an error's own sentence, stay as they are.
import type { Words } from './words.ts';

const DAYS = ['So', 'Mo', 'Di', 'Mi', 'Do', 'Fr', 'Sa'];
const werte = (n: number): string => (n === 1 ? '1 Wert' : `${String(n)} Werten`);
const zeitraeume = (n: number, shifts: boolean): string =>
  shifts ? (n === 1 ? '1 Schicht' : `${String(n)} Schichten`) : n === 1 ? '1 Zeitraum' : `${String(n)} Zeiträume`;
const two = (x: number): string => String(x).padStart(2, '0');

/** `Stillstand 4`, or `die Stillstände 4, 5 und 7`. */
function stillstaende(stops: readonly number[]): string {
  const last = String(stops.at(-1) ?? '');
  return stops.length < 2 ? `Stillstand ${last}` : `die Stillstände ${stops.slice(0, -1).join(', ')} und ${last}`;
}

const wieViele = (n: number): string => (n === 1 ? '1 Stillstand' : `${String(n)} Stillstände`);

export const german: Words = {
  language: 'de',
  number: (value, digits) => value.toFixed(digits).replace('.', ','),
  date: (weekday, day, month, year) =>
    `${DAYS[weekday]!} ${two(day)}.${two(month + 1)}.${year === null ? '' : String(year)}`,
  days: (from, to) => {
    const last = `${two(to.day)}.${two(to.month + 1)}.${String(to.year)}`;
    if (from.year !== to.year) return `${two(from.day)}.${two(from.month + 1)}.${String(from.year)} bis ${last}`;
    if (from.month !== to.month) return `${two(from.day)}.${two(from.month + 1)}. bis ${last}`;
    return from.day === to.day ? last : `${two(from.day)}. bis ${last}`;
  },
  sinceStart: 'seit Start',
  station: {
    idle: 'frei',
    busy: 'arbeitet',
    blocked: 'steht: nächste Station voll',
    starved: 'wartet auf Teile',
    unattended: 'wartet auf Personal',
    unequipped: 'wartet auf Betriebsmittel',
    down: 'gestört',
    setup: 'rüstet um',
    stopped: 'in einem geplanten Halt',
    off: 'planmäßig aus',
    waiting: 'gibt Teile frei',
    held: 'wartet, bis die Linie weiterrückt',
    advance: 'wartet, bis die Linie weiterrückt',
    lineEmpty: 'wartet, bis die Linie vor dem Umrüsten leer ist',
    lineChangeover: 'wartet, bis die Linie umgerüstet ist',
  },
  line: {
    empty: 'leer',
    running: 'läuft',
    overrun: 'wartet auf eine späte Station',
    blocked: 'steht: nächste Station voll',
    down: 'gestört',
    setup: 'rüstet gemeinsam um',
    stopped: 'in einem geplanten Halt',
    off: 'planmäßig aus',
  },
  calendar: {
    working: 'Arbeitszeit',
    break: 'Pause',
    off: 'planmäßig aus',
    planned_stop: 'geplanter Halt',
  },
  short: { lineEmpty: 'wartet auf das Umrüsten', lineChangeover: 'wartet auf das Umrüsten' },
  onLine: { blocked: 'steht oder wartet auf die Linie', starved: 'wartet auf Teile oder die Linie' },
  stationDoes: {
    idle: (name) => `${name} hat gerade nichts zu tun.`,
    busy: (name) => `${name} arbeitet noch.`,
    blocked: (name) => `${name} kann sein Teil nicht weitergeben.`,
    starved: (name) => `${name} wartet auf Teile.`,
    down: (name) => `${name} ist gestört.`,
    unattended: (name) => `${name} wartet auf Personal.`,
    unequipped: (name) => `${name} wartet auf Betriebsmittel.`,
    setup: (name) => `${name} rüstet um.`,
    stopped: (name) => `${name} ist in einem geplanten Halt.`,
    off: (name) => `${name} ist planmäßig aus.`,
    waiting: (name) => `${name} hat das nächste Teil noch nicht freigegeben.`,
    held: (name) => `${name} wartet, bis die Linie weiterrückt.`,
    advance: (name) => `${name} wartet, bis die Linie weiterrückt.`,
    lineEmpty: (name) => `${name} wartet, bis die Linie vor dem Umrüsten leer ist.`,
    lineChangeover: (name) => `${name} wartet, bis die Linie umgerüstet ist.`,
  },
  stationStops: {
    breakdown: (name, stop) => `${name} ist gestört: ${stop}.`,
    planned: (name, stop) => `${name} ist in einem geplanten Halt: ${stop}.`,
  },
  lineDoes: {
    empty: (name) => `${name} ist leer.`,
    running: (name) => `${name} läuft.`,
    overrun: (name) => `${name} wartet auf eine späte Station.`,
    blocked: (name) => `${name} kann ihre Teile nicht weitergeben.`,
    down: (name) => `${name} ist gestört.`,
    setup: (name) => `${name} rüstet um.`,
    stopped: (name) => `${name} ist in einem geplanten Halt.`,
    off: (name) => `${name} ist planmäßig aus.`,
  },
  holds: (name, count, capacity) =>
    count === 0
      ? `${name} ist leer.`
      : count >= capacity
        ? `${name} ist voll.`
        : `${name} hat ${String(count)} von ${String(capacity)}.`,
  tasks: {
    repair: 'Reparatur',
    changeover: 'Umrüsten',
    load: 'Beladen',
    cycle: 'Arbeit von Hand',
    unload: 'Entladen',
  },
  freeOf: (free, people) => `${String(free)} von ${String(people)} frei`,
  group: {
    busy: (count) => `${String(count)} an einer Station`,
    walking: (count) => `${String(count)} unterwegs`,
    free: (count) => `${String(count)} frei`,
    missing: (count) => `${String(count)} ${count === 1 ? 'fehlt' : 'fehlen'}`,
    off: (count) => `${String(count)} nicht da`,
  },
  comes: (name, count) => `${name}: ${String(count)} unterwegs oder schon da.`,
  groupDoes: (name, { busy, walking, free, missing, off }) =>
    (busy + walking + free === 0
      ? `${name}: niemand ist da.`
      : free > 0
        ? `${name}: ${String(free)} von ${String(busy + walking + free + missing + off)} frei, aber es braucht mehr, oder eine andere Aufgabe ist vorher dran.`
        : `${name}: ${busy + walking === 1 ? 'die einzige Person, die da ist, ist' : `alle ${String(busy + walking)}, die da sind, sind`} an einer anderen Station.`) +
    (missing > 0 ? ` ${String(missing)} ${missing === 1 ? 'fehlt' : 'fehlen'}.` : ''),
  personDoes: {
    busy: (station, task) => `an ${station}: ${task}`,
    walking: (station, task) => `geht zu ${station}: ${task}`,
    free: () => 'frei',
    missing: () => 'fehlt',
    off: () => 'nicht da',
  },
  here: { busy: (task) => `hier: ${task}`, walking: (task) => `unterwegs: ${task}` },
  people: 'Personal',
  peopleHere: 'Personal hier',
  peopleShares: 'Zeit der Personen bisher',
  peopleShare: { busy: 'an einer Station', walking: 'unterwegs', free: 'frei', missing: 'fehlt', off: 'nicht da' },
  pieces: {
    held: (count) => `${String(count)} in Benutzung`,
    returning: (count) => `${String(count)} auf dem Rückweg`,
    free: (count) => `${String(count)} frei`,
  },
  piecesAt: (count, place) => `${String(count)} an ${place}`,
  gearDoes: (name, { held, returning, free }, places) => {
    const does = [
      ...(held === 0 ? [] : [`${String(held)} in Benutzung${places === '' ? '' : ` (${places})`}`]),
      ...(returning === 0 ? [] : [`${String(returning)} auf dem Rückweg`]),
      ...(free === 0 ? [] : [`${String(free)} frei`]),
    ];
    return `${name}: ${does.join(', ')}.`;
  },
  pieceDoes: {
    held: (place, duration) => `an ${place}, seit ${duration} bei seinem Teil`,
    returning: (_, duration) => `auf dem Rückweg, seit ${duration}`,
    free: (_, duration) => `frei, seit ${duration}`,
  },
  pieceHere: (duration) => `seit ${duration} bei seinem Teil`,
  equipment: 'Betriebsmittel',
  equipmentHere: 'Betriebsmittel hier',
  wantIt: 'Warten auf ein Stück',
  pieceShares: 'Zeit der Stücke bisher',
  pieceShare: { held: 'in Benutzung', returning: 'auf dem Rückweg', free: 'frei' },
  by: (who) => `von ${who}`,
  clearedBy: (who) => `behoben von ${who}`,
  byNumber: (people, who) => `${String(people)} aus ${who}`,
  or: ' oder ',
  nextAdvance: 'Das nächste Teil kommt mit dem nächsten Takt.',
  andMore: (others) => (others === 1 ? 'Und 1 weitere.' : `Und ${String(others)} weitere.`),
  oneRun: (seed) => (seed === null ? 'ein Lauf' : `ein Lauf, Seed ${String(seed)}`),
  delivered: 'bisher geliefert',
  perHour: (rate) => `${rate} pro Stunde bisher, in einem Lauf`,
  onTheLine: 'Teile auf der Linie',
  brokenDown: 'Stationen gestört',
  stations: 'Stationen',
  noErrorBar: 'Ein einzelner Lauf, deshalb ohne Fehlerbalken. Mit Fehlerbalken: taktsim run <model> --seed 1..20',
  wholeLine: 'Ganze Linie',
  working: (share) => `arbeitet ${share}`,
  since: (state, duration) => `${state}, seit ${duration}`,
  over: (duration) => `über ${duration}`,
  workingOn: (unit, percent) => `Bearbeitet ${unit}, zu ${percent} fertig.`,
  unit: 'ein Teil',
  variant: (name) => `Variante ${name}`,
  order: (name) => `Auftrag ${name}`,
  unitsOf: (count, capacity) => `${String(count)} von ${String(capacity)}`,
  nextToLeave: 'Darin, das nächste zuerst',
  byArrival: 'Darin, am längsten hier zuerst',
  byPriority: 'Als nächstes geht das Teil mit der höchsten Priorität. Prioritäten sind hier nicht zu sehen.',
  nothingInside: 'Im Moment nichts.',
  needs: (product) => `In den Ablagen, für eine Einheit ${product}`,
  has: (count, needed) => `${String(count)}, nötig ${String(needed)}`,
  waitingInFront: 'Wartet davor',
  timeSoFar: 'Zeit bisher',
  fromTheModel: 'Aus dem Modell',
  kindsOfStop: 'Ihre Stillstände, aus dem Modell',
  kindOfStop: (planned, after, lasts) => `${planned ? 'geplant' : 'Störung'}, nach ${after}, dauert ${lasts}`,
  stopAfter: {
    calendar_time: (count) => `${count} Kalenderzeit`,
    running_time: (count) => `${count} Arbeit`,
    cycles: (count) => (count === '1' ? 'jeder Bearbeitung' : `${count} Bearbeitungen`),
  },
  takt: 'Takt',
  first: {
    title: 'Was zuerst ändern',
    goal: (more, what) => `Für ${more ? 'mehr' : 'weniger'} ${what}`,
    metrics: {
      throughput: 'Teile pro Stunde',
      delivered: 'fertige Teile',
      lead_time: 'Durchlaufzeit',
      wip: 'Bestand in der Linie',
      scrapped: 'Ausschuss',
      oee: 'Gesamtanlageneffektivität (OEE)',
    },
    one: 'Die erste bringt am meisten von allem, was versucht wurde.',
    several: (changes) =>
      `Eine von ${String(changes)} bringt am meisten, aber sie sind nicht zu unterscheiden. Mehr Läufe würden es zeigen.`,
    none: 'Keine Änderung hilft nachweislich.',
    oneRun: 'Aus einem Lauf lässt sich nichts sagen. Nimm ein Experiment mit --seed 1..20.',
    notJudged: 'Keine Änderung ist als besser beurteilt.',
    sameGain:
      'Was hier hilft, bringt in jedem Lauf gleich viel oder ist aus zu wenigen bekannt. Wie sicher es ist, lässt sich deshalb nicht sagen.',
    step: (runs) =>
      `Jede ist ein kleiner Schritt, versucht in ${runs === 1 ? 'einem Lauf' : `${String(runs)} Läufen`}. Die Kosten sind nicht berücksichtigt.`,
    fromTo: (from, to) => `von ${from} auf ${to}`,
    tenthLess: '10 % weniger',
    stops: 'Halte',
    places: 'Plätze',
    triedHere: 'Hier versucht, und was es bringt',
    shows: (runs) => (runs === 1 ? 'Was der Lauf davon zeigt' : `Was ${String(runs)} Läufe davon zeigen`),
    evidence: {
      stop_share: 'angehalten',
      stops: 'Anzahl der Halte',
      setup_share: 'rüstet um',
      setups: 'Anzahl der Umrüstungen',
      scrap: 'Ausschussanteil',
      rework: 'Nacharbeit',
    },
    worse: (gain) => `${gain}, schlechter`,
    noDifference: 'kein Unterschied',
    mayBeChance: (gain) => `${gain}, kann Zufall sein`,
    unjudged: (gain) => `${gain}, nicht beurteilt`,
    failed: 'der Lauf ist gescheitert',
    noValue: 'kein Wert',
  },
  fit: {
    title: 'Verglichen mit den Messdaten',
    otherLine:
      'Das Dokument gehört zu einer anderen Linie als der gezeigten, deshalb stehen seine Werte nicht hier. Vergleiche oder kalibriere diese Linie und öffne sie mit ihrem Dokument.',
    nothingHere: (component) => `Von ${component} wurde kein gemessener Wert verglichen.`,
    simulated: 'Simuliert',
    measured: 'Gemessen',
    gap: 'Abweichung',
    allowed: 'Erlaubte Abweichung',
    ofMeasured: (share) => `${share} des Messwerts`,
    both: (simulated, measured) => `Simuliert ${simulated}, gemessen ${measured}`,
    verdicts: {
      differs: 'passt nicht',
      not_judged: 'nicht geprüft',
      cannot_tell_yet: 'noch nicht zu sagen',
      agrees: 'passt',
    },
    gapTooLarge: 'Abweichung größer als erlaubt',
    reasons: {
      no_spread: 'keine Streuung, an der man messen kann: mehr Seeds rechnen oder mehr Zeiträume vergleichen',
      undefined_in_run: 'das Modell hat in manchen Läufen keinen Wert',
      no_measured_value: 'die Daten haben in keinem Zeitraum einen Wert',
      readings_fall_short: 'die Daten hören zu früh auf oder fangen zu spät an',
      too_few_readings: 'zu wenige Messungen',
      too_few_runs: 'zu wenige Läufe des Modells',
      matching_entity: 'die Daten haben keine passende Zeile',
      matching_start: 'die Daten sind aus einer anderen Zeit als der Lauf',
      longer_run: 'nicht fertig, bevor der Lauf endet',
      varying_times: 'keine Streuung, an der man messen kann: die Zeiten des Modells sind immer gleich',
    },
    or: ' oder ',
    finished: (order) => `Auftrag ${order} fertig nach`,
    data: (entity, signal) => `Daten: ${entity} ${signal}`,
    parts: {
      held_out: (periods, shifts) => `Für die Prüfung zurückgehalten, ${zeitraeume(periods, shifts)}`,
      fitted: (periods, shifts) => `Daran angepasst, ${zeitraeume(periods, shifts)}`,
      compared: (periods, shifts) => `Verglichen, ${zeitraeume(periods, shifts)}`,
    },
    misses: (misses, values) => `${String(misses)} von ${String(values)} ${misses === 1 ? 'passt' : 'passen'} nicht`,
    calibration: {
      calibrated:
        'Kalibriert: Das angepasste Modell passt bei jedem Wert zu den Daten, auch zu denen, die es nicht kannte.',
      partially_calibrated:
        'Teilweise kalibriert: Nichts in den Daten widerspricht dem angepassten Modell, aber es sind zu wenige, um jeden Wert zu bestätigen. Es kann noch danebenliegen.',
      rejected:
        'Abgelehnt: Das angepasste Modell passt nicht zu den Daten. Andere Zahlen für die angepassten Werte reichen nicht, um das Gemessene zu erklären.',
      cannot_tell_yet:
        'Noch nicht zu sagen: Die Daten reichen nicht, um das angepasste Modell bei jedem Wert zu prüfen.',
    },
    rejectedLater:
      'Abgelehnt: Das Modell passt zu den Zeiträumen, an die es angepasst wurde, aber nicht zu den späteren. Hat sich dazwischen in der Fabrik etwas geändert?',
    reachesLimit:
      'Teilweise kalibriert: Nichts in den Daten widerspricht dem angepassten Modell, aber ein angepasster Wert kann jenseits seiner Grenzen liegen. Es kann noch danebenliegen.',
    atLimit: (paths, values) =>
      `${paths} ${values === 1 ? 'ging' : 'gingen'} bis an die Grenze von \`within\`. Setze sie weiter, wenn eine größere Änderung plausibel ist. Sonst fehlt etwas im Modell.`,
    differ: (values, all) => `Bei ${String(values)} von ${werte(all)} passt das Modell nicht zu den Daten.`,
    unchecked: (values, all) => `${String(values)} von ${werte(all)} ließen sich nicht prüfen.`,
    untold: (values, all) =>
      `Nichts in den Daten widerspricht dem Modell, aber ${String(values)} von ${werte(all)} sind noch nicht zu beurteilen.`,
    match: (all) =>
      `Das Modell passt zu den Daten, bei ${all === 1 ? 'dem einen geprüften Wert' : `allen ${String(all)} geprüften Werten`}.`,
    about: (runs) =>
      `Simuliert ist ${runs === 1 ? 'der Wert aus einem Lauf' : `das Mittel aus ${String(runs)} Läufen`}, nicht aus dem gezeigten Lauf. Ein Wert passt nicht, wenn er stärker abweicht, als erlaubt ist und der Zufall erklärt.`,
    marked: 'In der Zeichnung steht ≠, wo ein Wert nicht passt.',
    doubts: (faults) =>
      `Die Daten haben vielleicht Lücken oder Fehler, die nur die Fabrik beurteilen kann (${String(faults)}): taktsim check-data nennt jede Stelle.`,
    madeWith: (version) => `Geprüft mit taktsim ${version}, einer anderen Version als der, die es zeigt.`,
  },
  stops: {
    title: (day) => `Was jeder Stillstand gekostet hat, ${day}`,
    delivered: 'an diesem Tag bisher fertig',
    made: (counted, replayed) =>
      [
        counted === null
          ? 'Die Daten zählen nicht, was die Linie gemacht hat.'
          : `Die Linie hat ${counted} Teile gemacht.`,
        ...(replayed === null ? [] : [`Mit denselben Stillständen macht das Modell ${replayed}.`]),
      ].join(' '),
    missing: (parts) =>
      `Es fehlen ${parts} Teile, die kein Stillstand erklärt, mehr als sonst. Suche zuerst nach einem Stillstand, den niemand notiert hat, dann nach langsameren Takten und fehlenden Leuten.`,
    more: (parts) =>
      `Die Linie hat ${parts} Teile mehr gemacht, als die Stillstände und ein üblicher Tag erklären. Suche zuerst nach einem Stillstand, der kürzer war als notiert.`,
    explained: (parts, more) =>
      `Diese Stillstände erklären den Tag. Daneben hat die Linie ${parts} Teile ${more ? 'mehr' : 'weniger'} gemacht als sonst, was Zufall sein kann.`,
    usually: (parts, more) => `Sonst macht sie ${parts} ${more ? 'mehr' : 'weniger'} als das Modell.`,
    cannotTell: {
      too_few_days: (days) =>
        `Was die Stillstände gekostet haben, ist noch nicht zu sagen: Dafür braucht es mindestens 10 gewöhnliche Tage davor, und die Daten haben ${String(days)}.`,
      differs: () =>
        'Was die Stillstände gekostet haben, ist nicht zu sagen: An den gewöhnlichen Tagen davor passt das Modell nicht zur Linie. Kalibriere es zuerst.',
      not_shown_within: () =>
        'Was die Stillstände gekostet haben, ist noch nicht zu sagen: Die gewöhnlichen Tage davor sind zu wenige, um zu zeigen, dass das Modell zur Linie passt.',
      no_orders: () =>
        'Das Modell hat an diesem Tag keinen Auftrag: Die bis dahin freigegebenen waren vorher fertig. Hatte die Linie einen, trage ihn ein.',
      no_count: () => 'Ohne eine Zählung der Teile ist nicht zu sagen, ob welche fehlen.',
      max_seconds: () => 'Die Zeit war um, bevor der Tag gespielt war. Gib mit --max-seconds mehr.',
    },
    noAnswer: 'Was die Stillstände gekostet haben, ist nicht zu sagen.',
    none: 'In der Arbeitszeit dieses Tages ist kein Stillstand notiert.',
    fromBefore: (station, reason, time) =>
      `An ${station} begann ${reason} vor diesem Tag, ${time}, und ging in ihn hinein. Das wird mitgespielt, ist aber weder in den Kosten noch in ihrer Summe.`,
    list: (stops, costs) => `${wieViele(stops)}${costs ? ' und die Teile, die jeder gekostet hat' : ''}`,
    howTo:
      'Nimm das Häkchen weg, um den Tag ohne einen Stillstand zu sehen. Ein Klick auf einen Stillstand geht zu seiner Station, als er begann.',
    has: (stop) => `Der Tag hat Stillstand ${String(stop)}`,
    at: (time) => `${time} Uhr`,
    notTried: 'nicht geprüft',
    whyNotTried: {
      max_stops: (stops) =>
        `Nicht geprüft: ${wieViele(stops)}, denn die anderen dauerten länger. Mit --max-stops werden mehr geprüft.`,
      max_seconds: (stops) => `Nicht geprüft: ${wieViele(stops)}, denn die Zeit war um. Gib mit --max-seconds mehr.`,
    },
    refused: 'Der Tag bleibt, wie er war: taktsim hat die Änderung nicht angenommen.',
    ifWaiting: (parts, waited) =>
      `oder ${parts}, wenn ${stillstaende(waited)} auf seine Leute gewartet ${waited.length === 1 ? 'hat' : 'haben'}`,
    trying: (stops) => `Der Tag läuft ohne ${stillstaende(stops)}. Wie viel er mehr macht, wird noch gerechnet …`,
    notKnown: (stops) => `Der Tag läuft ohne ${stillstaende(stops)}. Wie viel er mehr macht, ließ sich nicht rechnen.`,
    without: (stops, parts) => `Ohne ${stillstaende(stops)} macht der Tag ${parts} Teile mehr.`,
    all: (parts) => `Alle Stillstände zusammen haben ${parts} Teile gekostet.`,
    hid: (sum) => `Einzeln ergeben sie ${sum}: Ein Stillstand war hinter einem anderen versteckt.`,
    wonTwice: (sum) => `Einzeln ergeben sie ${sum}: Ohne den einen oder den anderen gewinnt die Linie dieselben Teile.`,
    putAllBack: 'Alle Stillstände wie gewesen',
    tooHigh: (runs) =>
      `Gezeigt wird ein Lauf. Die Kosten sind, was der Tag ohne den Stillstand mehr macht${runs > 1 ? `, im Mittel über ${String(runs)} Läufe` : ''}, alle anderen wie notiert. Sie sind zu hoch, denn ohne ihn wäre die Linie länger gelaufen und hätte öfter gestanden.`,
    stillDrawn: (stations) =>
      `Nicht jeder Stillstand dieses Tages ist bekannt: Manche von ${stations} sind ausgelost, wie an jedem anderen Tag.`,
    unused: (names) =>
      `Die Daten des Tages haben auch ${names}, was keine Prüfung verwendet. Wenn das ein Grund für einen Stillstand ist, trage es in die Prüfungen ein.`,
  },
  orders: {
    title: 'Aufträge am Ende des Laufs',
    wholeRun:
      'Über den ganzen Lauf, nicht bis zum gezeigten Moment. Ein Klick auf einen fertigen Auftrag führt zu dem Moment, in dem sein letztes Teil die Linie verlassen hat.',
    onTime: 'Pünktlich',
    inFull: 'Pünktlich und vollständig',
    ofDue: (kept, due, share) => `${String(kept)} von ${String(due)} fälligen (${share})`,
    noneDue: 'Keiner ist vor dem Ende des Laufs fällig.',
    states: {
      late: (count) => `Verspätet (${String(count)})`,
      open: (count) => `Noch offen (${String(count)})`,
      on_time: (count) => `Pünktlich (${String(count)})`,
      not_due: (count) => `Noch nicht fällig (${String(count)})`,
    },
    lateBy: (time) => `${time} zu spät`,
    lateSoFar: (time) => `bisher ${time} zu spät`,
    earlyBy: (time) => `${time} vor Termin`,
    justOnTime: 'pünktlich',
    due: (date) => `fällig ${date}`,
    complete: (moment) => `fertig ${moment}`,
    left: (parts) =>
      `${parts === 1 ? '1 Teil fehlt' : `${String(parts)} Teile fehlen`} noch, in der Linie oder nicht freigegeben`,
    nothingLeft: 'alle Teile waren Ausschuss',
    scrapped: (parts) => (parts === 1 ? '1 Teil Ausschuss' : `${String(parts)} Teile Ausschuss`),
  },
  more: (rows) => `${String(rows)} weitere zeigen`,
  results: {
    title: 'Ergebnisse am Ende des Laufs',
    wholeRun: 'Über den ganzen Lauf, nicht bis zum gezeigten Moment.',
    after: (from, to, how) =>
      `Von ${from} bis ${to} des Laufs, nicht bis zum gezeigten Moment. Was davor liegt, ist die Einlaufzeit, ${how}, und zählt nicht mit.`,
    foundInRun: 'in diesem Lauf gefunden',
    asStated: 'wie im Modell angegeben',
    tooShort: 'Der Lauf ist zu kurz, um seine Einlaufzeit zu zeigen, deshalb gibt es hier keine Werte.',
    mayBeLonger:
      'Die Einlaufzeit kann länger sein, als der Lauf zeigen konnte: Versuche einen längeren Lauf (horizon).',
    exact: 'Das Modell zieht keine Zufallszahlen, deshalb ergibt jeder Lauf diese Zahlen.',
    time: 'Durchlaufzeit im Mittel',
    timeTo: (sink) => `Durchlaufzeit bis ${sink} im Mittel`,
    stations: 'OEE jeder Station',
    factors: { availability: 'Verfügbarkeit', performance: 'Leistung', quality: 'Qualität' },
    noKind: 'ohne Art',
    stops: 'Ihre Stillstände im Lauf, als Anteil der geplanten Zeit',
    lineStops: 'Was die Linie angehalten hat, als Anteil der geplanten Zeit',
    all: 'alle zusammen',
    count: 'Anzahl',
    average: 'mittlere Dauer',
    noValue: 'kein Wert',
    noValueAs: (why) => `kein Wert: ${why}`,
    nothingToMeasure: 'es gab nichts zu messen',
    neverCame: 'kein Wert: kam nie vor',
    noneEnded: 'kein Wert: in dieser Zeit ging keiner zu Ende',
    shifts: (calendar) => `Schichten von ${calendar}`,
    inPart: (date) => `${date}, nur zum Teil`,
    metrics: {
      throughput: 'Teile pro Stunde',
      lead_time: 'Durchlaufzeit',
      wip: 'Teile darin',
      setup_share: 'rüstet um',
      stop_share: 'angehalten',
      stops: 'Anzahl der Stillstände',
      stop_length: 'mittlere Dauer eines Stillstands',
    },
    longestStop: 'längster Stillstand',
    stoppedBy: (station) => `angehalten von ${station}`,
    statistics: {
      median: 'Median',
      within: (share) => `${share} % der Teile innerhalb von`,
      longest: 'Maximum',
      shortest: 'Minimum',
    },
    inside: (parts, time) =>
      `${time}: ohne ${parts === 1 ? 'das eine Teil, das' : `die ${String(parts)} Teile, die`} am Ende noch darin ${parts === 1 ? 'war' : 'waren'}.`,
    unjudged: (stations) =>
      `Die Qualität zählt die Teile nicht mit, die am Ende noch nicht geprüft waren: ${stations}.`,
    ownAverage: (stations) =>
      `Für ${stations} ist keine ideale Bearbeitungszeit angegeben. Die Leistung ist deshalb am eigenen Mittel der Station gemessen: von selbst etwa 100 %, ohne Verluste durch langsames Arbeiten. Mit ideal_cycle_time im Modell zählen sie mit.`,
    notReported: (what, why) => `Ohne Ergebnis: ${what}: ${why}.`,
    andOthers: (names, others) => `${names} und ${String(others)} weitere`,
  },
  scrapped: 'bisher Ausschuss',
  parameters: {
    cycle_time: 'Bearbeitungszeit',
    cycle_by: 'Bearbeitet von',
    inspection_time: 'Prüfzeit',
    inspect_by: 'Geprüft von',
    load: 'Beladen',
    unload: 'Entladen',
    interarrival: 'Zeit zwischen Ankünften',
    mtbf: 'Zeit zwischen Störungen',
    mttr: 'Reparaturzeit',
    repair_by: 'Repariert von',
    people: 'Personen',
    walking_time: 'Weg zu einer Station',
    missing: 'Fehlen zufällig',
    count: 'Stücke',
    return_time: 'Rückweg',
    uses: 'Benutzt bei der Arbeit',
    attaches: 'Gibt jedem Teil mit',
    releases: 'Nimmt zurück',
    setup: 'Umrüsten',
    capacity: 'Teile zugleich',
    scrap_rate: 'Ausschuss',
    rework_rate: 'Nacharbeit',
  },
  perVariant: 'je Variante',
  range: (from, to) => `${from} bis ${to}`,
  rangeMostly: (from, to, mostly) => `${from} bis ${to}, meist ${mostly}`,
  average: (mean) => `im Mittel ${mean}`,
  inARow: (shifts) => `im Mittel ${shifts} Schichten am Stück`,
  weibull: (scale, shape) => `Weibull, Skala ${scale}, Form ${shape}`,
  eventBefore: 'Zum Ereignis davor; mit Umschalt zum Stillstand davor',
  eventAfter: 'Zum Ereignis danach; mit Umschalt zum Stillstand danach',
  toStopBefore: 'Zum Stillstand davor',
  toStopAfter: 'Zum Stillstand danach',
  stopsAndWaits: 'Stillstände und Wartezeiten',
  play: 'Abspielen',
  pause: 'Anhalten',
  speed: 'Geschwindigkeit',
  time: 'Zeit im Lauf',
  toLight: 'Hell',
  toDark: 'Dunkel',
  present: 'Präsentieren',
  leave: 'Beenden (Esc)',
  otherLanguage: 'EN',
  otherLanguageName: 'Language: English',
  keys: 'Tasten und Klicks',
  close: 'Schließen',
  keyList: [
    ['Klick', 'Station oder Puffer auswählen'],
    ['Doppelklick, Enter', 'hinfahren'],
    ['Esc, leerer Boden', 'Auswahl weg, dann ganze Linie'],
    ['Ausgewähltes ziehen', 'es verschieben'],
    ['Ziehen, Rad, zwei Finger', 'verschieben und zoomen'],
    ['Leertaste', 'abspielen oder anhalten'],
    ['Pfeil links, rechts', 'Ereignis davor, danach'],
    ['Umschalt mit Pfeil', 'Störung, Umrüsten oder geplanter Halt davor, danach'],
    ['+ −', 'schneller, langsamer'],
    ['Tab', 'nächste Station'],
    ['Strg mit Pfeil', 'Ausgewähltes verschieben'],
    ['Strg Z', 'Verschieben zurücknehmen'],
    ['F', 'ganze Linie'],
    ['P', 'Präsentation'],
    ['?', 'diese Liste'],
  ],
  beforeMeasuring:
    'Misst eine Minute lang, wie flüssig diese Seite hier läuft.\nBitte das Fenster so groß wie den Bildschirm machen und die Seite dann in Ruhe lassen.',
  startMeasuring: 'Messen',
  measuring: (done, of) => `Misst: ${String(done)} von ${String(of)} fertig. Bitte die Seite in Ruhe lassen.`,
  notMeasured: (why) => `Die Messung ist gescheitert. Bitte noch einmal versuchen.\n${why}`,
  copy: 'Kopieren',
  copied: 'Kopiert',
  movedBy: (to) => `taktsim view focus hat die Ansicht bewegt: ${to}.`,
  goBack: 'Zurück, wo ich war',
  stay: 'Hier bleiben',
  putBack: 'Zurückstellen',
  putAllBack: 'Alles zurückstellen',
  howToMove: 'Zum Verschieben ziehen.',
  layoutNotRead: (file) =>
    `Wo die Stationen stehen, wird nicht aus ${file} gelesen: Die Datei lässt sich nicht laden. So lange lässt sich nichts verschieben.`,
  shapesNotRead: (file) => `${file} lässt sich nicht laden. Zu sehen sind die letzten Formen, die sich laden ließen.`,
  notSaved: (why) => `Die neue Stelle ist nicht gespeichert: ${why}`,
  layoutChanged:
    'Die neue Stelle ist nicht gespeichert: Die Datei mit den Stellen hat sich inzwischen geändert. Zu sehen ist der Stand der Datei.',
  waitingForRun: 'Wartet auf den Lauf…',
  waitingForMoment: (time) => `Der Lauf ist noch nicht bei ${time}.`,
  runEnds: (time) => `Hier endet der Lauf, bei ${time}.`,
  runEndsBeforeDay: (time) =>
    `Die Aufnahme endete bei ${time}, vor diesem Tag, darum ist der Tag nicht zu sehen. Was seine Stillstände gekostet haben, steht trotzdem fest.`,
  runEndsBefore: (time) => `Der Lauf endet bei ${time}, vor dem gesuchten Moment.`,
  warnings: (count) => (count === 1 ? '1 Warnung zum Modell' : `${String(count)} Warnungen zum Modell`),
  doesNotLoad: (file) => `${file} lässt sich nicht laden.`,
  lastDrawing: 'Zu sehen ist die letzte Fassung, die sich laden ließ.',
  runStopped: (file, time) => `Der Lauf von ${file} ist bei ${time} stehen geblieben.`,
  cannotRun: (file) => `${file} lässt sich nicht ausführen.`,
  inLine: (number) => `Zeile ${String(number)}`,
  found: (what) => `Gefunden: ${what}.`,
  allowed: (what) => `Erlaubt: ${what}.`,
  example: (what) => `Beispiel: ${what}`,
  atTime: (time) => `Bei ${time} im Lauf.`,
  fix: (steps) => `Abhilfe: ${steps.join(', dann ')}`,
  set: (path, value) => `${path} auf ${value} setzen`,
  remove: (path) => `${path} entfernen`,
  connected: (file) => `folgt ${file}`,
  unreadable: 'diese Seite kann nicht lesen, was taktsim view sendet: neu laden',
  serverGone: 'taktsim view läuft nicht mehr',
  notSeen: 'Änderungen an der Datei sind nicht zu sehen',
  noWebGl: 'Dieser Browser kann die Linie nicht zeichnen: WebGL2 ist ausgeschaltet oder fehlt.',
};
