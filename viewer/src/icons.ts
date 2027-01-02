// A small sign for each state, so that no state is told by colour alone.
import type { CalendarState, LineState, StationState } from './run.ts';

export type Sign = StationState | LineState | CalendarState | 'crew' | 'gear';

const DASH = 'M3 7h8';
const FULL = 'M1 7h8M6 4l3 3-3 3M12 2v10';
const CROSS = 'M2 2l10 10M12 2L2 12';
const TURN = 'M2 6a5 5 0 0 1 9-2M11 1v3H8M12 8a5 5 0 0 1-9 2M3 13v-3h3';
const BARS = 'M4 2v10M10 2v10';
const MOON = 'M9 2a5.5 5.5 0 1 0 3 8A5 5 0 0 1 9 2z';
const DOTS = 'M2 7h2M6 7h2M10 7h2';
const PERSON = 'M7 1.5a2.4 2.4 0 1 0 .01 0M2.5 13c0-6 9-6 9 0';
/** A person, and a mark that asks for one. */
const MISSING = 'M5 2a2 2 0 1 0 .01 0M1 12.5c0-5.5 8-5.5 8 0M12 2v5M12 9.5v1.5';
/** A pallet, and the same with a mark that asks for one. */
const PALLET = 'M1 5h12v3H1zM2.5 8v3M7 8v3M11.5 8v3';
const NO_PALLET = 'M1 7h8v2H1zM2 9v3M8 9v3M12 2v5M12 9.5v1.5';
const CUP = 'M2 4h7v5a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2zM9 5h2v3H9';

/** The outline of each sign on a square of 14; none for what simply works. */
export const PATHS: Readonly<Record<Sign, string>> = {
  idle: DASH,
  busy: '',
  blocked: FULL,
  starved: 'M1 7h7M5 4l3 3-3 3M12 2v2M12 6v2M12 10v2',
  unattended: MISSING,
  unequipped: NO_PALLET,
  down: CROSS,
  setup: TURN,
  stopped: BARS,
  off: MOON,
  waiting: '',
  held: DOTS,
  empty: DASH,
  running: '',
  overrun: DOTS,
  working: '',
  break: CUP,
  planned_stop: BARS,
  crew: PERSON,
  gear: PALLET,
};

/** The hands of the clock: to play, to pause, and to step to the event or the stop before and after. */
const HANDS = {
  play: 'M3 1l9 6-9 6z',
  pause: 'M3 1h3v12H3zM8 1h3v12H8z',
  back: 'M10 2L4 7l6 5zM2 2h1v10H2z',
  on: 'M4 2l6 5-6 5zM11 2h1v10h-1z',
  'stop-back': 'M7 2L2 7l5 5zM12 2L7 7l5 5z',
  'stop-on': 'M2 2l5 5-5 5zM7 2l5 5-5 5z',
};
export type Hand = keyof typeof HANDS;

const SVG = 'http://www.w3.org/2000/svg';

/** An empty sign; `setSign` says which. */
export function makeSign(): SVGSVGElement {
  const svg = document.createElementNS(SVG, 'svg');
  svg.setAttribute('viewBox', '0 0 14 14');
  svg.setAttribute('class', 'sign');
  svg.setAttribute('aria-hidden', 'true');
  svg.append(document.createElementNS(SVG, 'path'));
  return svg;
}

export function setSign(svg: SVGSVGElement, sign: Sign | null): void {
  const path = sign === null ? '' : PATHS[sign];
  if (svg.dataset['path'] === path) return;
  svg.dataset['path'] = path;
  svg.firstElementChild!.setAttribute('d', path);
  svg.classList.toggle('none', path === '');
}

/** The text with each `≠` drawn, as the page's own fonts have no such letter; `name` is what a screen reader says. */
export function withDrawn(text: string, name: string): (string | SVGSVGElement)[] {
  return text.split('≠').flatMap((piece, i) => (i === 0 ? [piece] : [unequal(name), piece]));
}

function unequal(name: string): SVGSVGElement {
  const svg = document.createElementNS(SVG, 'svg');
  const path = document.createElementNS(SVG, 'path');
  svg.setAttribute('viewBox', '0 0 14 14');
  svg.setAttribute('class', 'unequal');
  svg.setAttribute('role', 'img');
  svg.setAttribute('aria-label', name);
  path.setAttribute('d', 'M2 5h10M2 9h10M10 1.5l-6 11');
  svg.append(path);
  return svg;
}

export function hand(which: Hand): SVGSVGElement {
  const svg = makeSign();
  svg.setAttribute('class', 'hand');
  svg.firstElementChild!.setAttribute('d', HANDS[which]);
  return svg;
}
