// A small sign for each state, so that no state is told by colour alone.
import type { CalendarState, LineState, StationState } from './run.ts';

export type Sign = StationState | LineState | CalendarState;

const DASH = 'M3 7h8';
const FULL = 'M1 7h8M6 4l3 3-3 3M12 2v10';
const CROSS = 'M2 2l10 10M12 2L2 12';
const TURN = 'M2 6a5 5 0 0 1 9-2M11 1v3H8M12 8a5 5 0 0 1-9 2M3 13v-3h3';
const BARS = 'M4 2v10M10 2v10';
const MOON = 'M9 2a5.5 5.5 0 1 0 3 8A5 5 0 0 1 9 2z';
const DOTS = 'M2 7h2M6 7h2M10 7h2';
const CUP = 'M2 4h7v5a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2zM9 5h2v3H9';

/** The outline of each sign on a square of 14; none for what simply works. */
const PATHS: Readonly<Record<Sign, string>> = {
  idle: DASH,
  busy: '',
  blocked: FULL,
  starved: 'M1 7h7M5 4l3 3-3 3M12 2v2M12 6v2M12 10v2',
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
};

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
