// Builds the page of `taktsim view` into the program's crate, and runs its tests. The same sources give the same bytes.
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import type { Plugin } from 'vite';
import { defineConfig } from 'vitest/config';

const here = (path: string): string => fileURLToPath(new URL(path, import.meta.url));

interface Tokens {
  color: Record<string, { dark: string; light: string }>;
  font: Record<string, string>;
}

/** The colours and fonts of the design, as the variables of the stylesheet. */
function variables(): string {
  const tokens = JSON.parse(readFileSync(here('../website/theme/tokens.json'), 'utf8')) as Tokens;
  const lines = (values: Record<string, string>): string =>
    Object.entries(values)
      .map(([name, value]) => `  --${name}: ${value};\n`)
      .join('');
  const colours = (theme: 'dark' | 'light'): string =>
    `  color-scheme: ${theme};\n` +
    lines(Object.fromEntries(Object.entries(tokens.color).map(([name, value]) => [name, value[theme]])));
  return `:root {\n${colours('dark')}${lines(tokens.font)}}\n:root[data-taktsim-theme='light'] {\n${colours('light')}}`;
}

/** The variables go where the stylesheet has this line. */
const PLACE = '/* tokens */';

function tokens(): Plugin {
  return {
    name: 'tokens',
    enforce: 'pre',
    transform: {
      filter: { id: /\/src\/viewer\.css$/ },
      handler(css) {
        if (css.split(PLACE).length !== 2)
          this.error(`src/viewer.css needs the line ${PLACE} once: the colours go there`);
        this.addWatchFile(here('../website/theme/tokens.json'));
        return { code: css.replace(PLACE, () => variables()), map: null };
      },
    },
  };
}

/** What is in the page that others wrote, and the licence that has to be beside it. */
const LICENCES: Readonly<Record<string, string>> = {
  'LICENSE-three.txt': 'node_modules/three/LICENSE',
  'LICENSE-inter.txt': '../website/theme/fonts/LICENSE-inter.txt',
  'LICENSE-jetbrains-mono.txt': '../website/theme/fonts/LICENSE-jetbrains-mono.txt',
};

function licences(): Plugin {
  return {
    name: 'licences',
    generateBundle(_, bundle) {
      for (const file of Object.values(bundle)) {
        if (file.type !== 'chunk') continue;
        for (const id of file.moduleIds) {
          const name = /.*\/node_modules\/((?:@[^/]+\/)?[^/]+)\//.exec(id.replaceAll('\\', '/'))?.[1];
          if (name !== undefined && LICENCES[`LICENSE-${name}.txt`] === undefined)
            this.error(`${name} is in the page, but its licence is not: add it to LICENCES in vite.config.ts`);
        }
      }
      for (const [fileName, path] of Object.entries(LICENCES))
        this.emitFile({ type: 'asset', fileName, source: readFileSync(here(path)) });
    },
  };
}

export default defineConfig({
  // The program serves the page from its own address, and the files are named in Rust: names without a hash.
  root: here('.'),
  base: './',
  publicDir: false,
  plugins: [tokens(), licences()],
  build: {
    outDir: here('../crates/taktsim-cli/viewer'),
    emptyOutDir: true,
    target: 'es2023',
    assetsInlineLimit: 0,
    modulePreload: false,
    reportCompressedSize: false,
    // three.js alone is most of it, and it comes from the same computer.
    chunkSizeWarningLimit: 1000,
    rolldownOptions: {
      output: {
        entryFileNames: 'viewer.js',
        assetFileNames: ({ names: [name = ''] }) => (name.endsWith('.css') ? 'viewer.css' : '[name][extname]'),
        codeSplitting: false,
        // three.js asks that its notice stays in every copy.
        comments: { legal: true },
      },
    },
  },
  test: { include: ['test/**/*.test.ts'] },
});
