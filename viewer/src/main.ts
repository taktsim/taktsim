import { App } from './app.ts';
import { listen, replay } from './connection.ts';
import { firstLanguage } from './settings.ts';
import { german } from './words.de.ts';
import { english } from './words.ts';

// The mark of taktsim: sixteen steps, one of them fires.
const MARK = '1111011001100210';
document.getElementById('mark')?.replaceChildren(
  ...Array.from(MARK, (step, i) => {
    const rect = document.createElementNS('http://www.w3.org/2000/svg', 'rect');
    const place = { x: (i % 4) * 26, y: Math.floor(i / 4) * 26, width: 22, height: 22 };
    for (const [name, value] of Object.entries(place)) rect.setAttribute(name, String(value));
    rect.setAttribute('class', ['unlit', 'lit', 'fires'][Number(step)]!);
    return rect;
  }),
);

const words = firstLanguage(navigator.language) === 'de' ? german : english;
document.documentElement.lang = words.language;
const canvas = document.createElement('canvas');
if (canvas.getContext('webgl2') === null) {
  document.body.classList.add('bare');
  document.getElementById('waiting')!.textContent = words.noWebGl;
} else {
  // Only a page of `taktsim view --save` has it.
  const recording = document.getElementById('recording');
  const app = new App(words, recording !== null);
  void (recording === null ? listen('recording', app) : replay(recording.textContent, app));
}
