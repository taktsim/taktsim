// Builds the page into one folder: `node scripts/build.ts [folder]`. The same sources give the same bytes.
import { copyFileSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { build } from 'esbuild';

const here = (path: string): string => fileURLToPath(new URL(path, import.meta.url));
const target = process.argv[2] ?? here('../../crates/taktsim-cli/viewer');
mkdirSync(target, { recursive: true });

await build({
  entryPoints: [here('../src/main.ts')],
  outfile: `${target}/viewer.js`,
  bundle: true,
  minify: true,
  format: 'esm',
  target: 'es2023',
  charset: 'utf8',
  legalComments: 'inline',
  absWorkingDir: here('..'),
});

interface Tokens {
  color: Record<string, { dark: string; light: string }>;
  font: Record<string, string>;
}
const tokens = JSON.parse(readFileSync(here('../../website/theme/tokens.json'), 'utf8')) as Tokens;
const colours = (theme: 'dark' | 'light'): string =>
  Object.entries(tokens.color)
    .map(([name, value]) => `  --${name}: ${value[theme]};\n`)
    .join('');
const fonts = Object.entries(tokens.font)
  .map(([name, value]) => `  --${name}: ${value};\n`)
  .join('');
const source = readFileSync(here('../src/viewer.css'), 'utf8');
const PLACE = '/* tokens */';
if (source.split(PLACE).length !== 2)
  throw new Error(`src/viewer.css needs the line ${PLACE} once: the colours go there`);
const css = source.replace(
  PLACE,
  `:root {\n  color-scheme: dark;\n${colours('dark')}${fonts}}\n:root[data-theme='light'] {\n  color-scheme: light;\n${colours('light')}}`,
);
writeFileSync(`${target}/viewer.css`, css);
copyFileSync(here('../src/index.html'), `${target}/index.html`);
for (const font of [
  'inter-latin-wght-normal.woff2',
  'jetbrains-mono-latin-wght-normal.woff2',
  'LICENSE-inter.txt',
  'LICENSE-jetbrains-mono.txt',
])
  copyFileSync(here(`../../website/theme/fonts/${font}`), `${target}/${font}`);
// The bundle keeps only three.js's copyright line; its licence asks for the whole text.
copyFileSync(here('../node_modules/three/LICENSE'), `${target}/LICENSE-three.txt`);
