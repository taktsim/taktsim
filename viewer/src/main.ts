import { App } from './app.ts';
import { listen } from './connection.ts';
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

const canvas = document.createElement('canvas');
if (canvas.getContext('webgl2') === null) document.getElementById('waiting')!.textContent = english.noWebGl;
else void listen('recording', new App(english));
