// The colours of the drawing, from the design tokens the website uses too.
import tokens from '../../website/theme/tokens.json' with { type: 'json' };
import type { Colour, FloorColours } from './draw.ts';

export type ThemeName = 'dark' | 'light';

export interface Theme extends FloorColours {
  readonly name: ThemeName;
  readonly muted: Colour;
  /** The edges of everything that does not work. */
  readonly line: Colour;
  readonly signal: Colour;
  /** How bright the empty floor is near the line. */
  readonly floor: number;
}

const colour = (hex: string): Colour => {
  const part = (i: number): number => Number.parseInt(hex.slice(i, i + 2), 16) / 255;
  return [part(1), part(3), part(5)];
};

function theme(name: ThemeName, own: { line: string; top: string; front: string; side: string; floor: number }): Theme {
  const token = tokens.color;
  return {
    name,
    ground: colour(token.ground[name]),
    ink: colour(token.ink[name]),
    muted: colour(token['ink-muted'][name]),
    signal: colour(token.signal[name]),
    acid: colour(token.acid[name]),
    line: colour(own.line),
    top: colour(own.top),
    front: colour(own.front),
    side: colour(own.side),
    floor: own.floor,
  };
}

/** A box has three faces to tell apart, which the design tokens do not know. */
export const THEMES: Readonly<Record<ThemeName, Theme>> = {
  dark: theme('dark', { line: '#4a4a47', top: '#1d1d1c', front: '#131313', side: '#0e0e0e', floor: 0.1 }),
  light: theme('light', { line: '#a3a39b', top: '#ffffff', front: '#ecece7', side: '#dfdfd8', floor: 0.07 }),
};
