# The viewer

The page of `taktsim view`: it draws a line and plays a recording of a run (spec §14, ADR-0061, ADR-0062).
It calculates nothing about the run; that is Rust's part.

Needs Node 22.18 or later.

```sh
npm ci --ignore-scripts
npm run check    # types, Oxlint, Oxfmt, and that src/generated is fresh
npm test         # Vitest
npm run build    # writes the page into crates/taktsim-cli/viewer, which is committed
npm run types    # writes src/generated/model.ts again after a change of schemas/model
```

The built page is committed, so that `cargo build` needs no Node. Run `npm run build` in every change of `src/`.

| Part                               | What it does                                                                                  |
| ---------------------------------- | --------------------------------------------------------------------------------------------- |
| `src/run.ts`                       | the contract: what the drawing knows about a run                                              |
| `src/recording/`                   | reads the blocks of a recording into it                                                       |
| `src/strip.ts`, `src/events.ts`    | the strip of the run (its data: `src/recording/overview.ts`), and the moments worth a jump    |
| `src/tracks.ts`                    | finds a moment in it: states, shares, units                                                   |
| `src/model.ts`, `src/layout.ts`    | the model, and where its components stand                                                     |
| `src/positions.ts`                 | where a person put them, and keeping it in the file beside the model                          |
| `src/scene.ts`                     | everything drawn at a moment, as plain arrays of boxes                                        |
| `src/draw.ts`, `src/shaders.ts`    | the only part that knows three.js                                                             |
| `src/labels.ts`, `src/panel.ts`    | the names and the panel                                                                       |
| `src/words.ts`, `src/words.de.ts`  | every text of the page, in English and in German                                              |
| `src/settings.ts`                  | the language and the theme the person chose, kept by the browser                              |
| `src/playback.ts`, `src/notice.ts` | the clock, the change to a new version of the model, what is wrong, and the lines that say so |
| `src/connection.ts`                | the open answer of the local server                                                           |
| `src/app.ts`                       | the page itself: pictures, hands, and what the parts above say                                |

Colours and fonts come from `website/theme`.
