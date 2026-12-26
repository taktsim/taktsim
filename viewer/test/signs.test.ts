// No state is told by colour alone (spec §14, "States").
import assert from 'node:assert/strict';
import { test } from 'vitest';
import { PATHS } from '../src/icons.ts';
import type { Sign } from '../src/icons.ts';
import { LOOK_OF } from '../src/recording/overview.ts';
import type { CalendarState, LineState, StationState } from '../src/run.ts';
import { english } from '../src/words.ts';

/** What one component can be in. A new state does not compile until it has its place here. */
const source: Readonly<Record<'waiting' | 'blocked' | 'stopped' | 'off', true>> = {
  waiting: true,
  blocked: true,
  stopped: true,
  off: true,
};
const station: Readonly<Record<Exclude<StationState, 'waiting'>, true>> = {
  idle: true,
  busy: true,
  blocked: true,
  starved: true,
  unattended: true,
  unequipped: true,
  down: true,
  setup: true,
  stopped: true,
  off: true,
  held: true,
};
const line: Readonly<Record<LineState, true>> = {
  empty: true,
  running: true,
  overrun: true,
  blocked: true,
  down: true,
  setup: true,
  stopped: true,
  off: true,
};
const calendar: Readonly<Record<CalendarState, true>> = { working: true, break: true, off: true, planned_stop: true };

/** The only state of each that goes without a sign: the one in which it simply works. */
type State = Exclude<Sign, 'crew' | 'gear'>;
const KINDS: readonly (readonly [string, object, State, Readonly<Record<string, string>>])[] = [
  ['Source', source, 'waiting', english.station],
  ['station', station, 'busy', english.station],
  ['Line', line, 'running', english.line],
  ['ShiftCalendar', calendar, 'working', english.calendar],
];

for (const [name, states, works, words] of KINDS) {
  const all = Object.keys(states) as State[];

  test(`${name}: every state has a sign of its own, and only work has none`, () => {
    assert.deepEqual(
      all.filter((state) => PATHS[state] === ''),
      [works],
    );
    assert.equal(new Set(all.map((state) => PATHS[state])).size, all.length);
  });

  test(`${name}: every state has a word of its own`, () => {
    assert.equal(new Set(all.map((state) => words[state])).size, all.length);
  });

  test(`${name}: what holds it up looks like nothing else on the strip`, () => {
    // Having nothing to do is one look there: the empty row.
    const looks = all.map((state) => LOOK_OF[state]).filter((look) => look !== 'dark');
    assert.equal(new Set(looks).size, looks.length);
  });
}
