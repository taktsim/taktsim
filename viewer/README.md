# The viewer

The page of `taktsim view`: it draws a line and plays a recording of a run (spec §14, ADR-0061, ADR-0062).
It calculates nothing about the run; that is Rust's part.

Needs Node 22.18 or later.

```sh
npm ci --ignore-scripts
npm run check    # types, Oxlint, Oxfmt, and that src/generated is fresh
npm test         # Vitest
npm run compare  # what the page reads of every reference model against the engine; needs cargo; `-- --whole` takes about 40 min
npm run pictures # the page of every reference model against pictures/; needs cargo build -p taktsim-cli
npm run build    # writes the page into crates/taktsim-cli/viewer, which is committed
npm run types    # writes src/generated/model.ts again after a change of schemas/model
```

The built page is committed, so that `cargo build` needs no Node. Run `npm run build` in every change of `src/`.

| Part                               | What it does                                                                                  |
| ---------------------------------- | --------------------------------------------------------------------------------------------- |
| `src/waits.ts`                     | why a component waits at a moment                                                             |
| `src/run.ts`                       | the contract: what the drawing knows about a run                                              |
| `src/recording/`                   | reads the blocks of a recording into it                                                       |
| `src/strip.ts`, `src/events.ts`    | the strip of the run (its data: `src/recording/overview.ts`), and the moments worth a jump    |
| `src/tracks.ts`                    | finds a moment in it: states, shares, units                                                   |
| `src/model.ts`, `src/layout.ts`    | the model, and where its components stand                                                     |
| `src/positions.ts`                 | where a person put them, and keeping it in the file beside the model                          |
| `src/shapes.ts`                    | shapes of a person's own for stations and units, from the file beside the model, as triangles |
| `src/motion.ts`                    | how far out each of their motions is                                                          |
| `src/glow.ts`, `src/look.ts`       | the light of lit parts and of states, which never flashes too often in play                   |
| `src/scene.ts`                     | everything drawn at a moment, as plain arrays of boxes, and of copies of those shapes         |
| `src/draw.ts`, `src/shaders.ts`    | the only part that knows three.js                                                             |
| `src/quality.ts`, `src/timer.ts`   | less for the graphics chip before pictures are dropped, and what it says it needs             |
| `src/measure.ts`                   | the numbers of a page opened with `?measure`                                                  |
| `src/check.ts`                     | every target of spec §14 on this machine, for a page opened with `?measure=all`               |
| `src/labels.ts`, `src/panel.ts`    | the names and the panel                                                                       |
| `src/amount.ts`                    | a value with its `±`, rounded as the program prints it                                        |
| `src/first.ts`                     | what to change first, as `taktsim explain` tells it: which components get a number, in words  |
| `src/result.ts`, `src/orders.ts`   | reads the run's result document, and the orders in it: due, late, open, and when complete     |
| `src/fit.ts`                       | how well the line fits measured data, as `calibrate` or `compare` has it: names, signs, words |
| `src/stops.ts`                     | what each stop of a day cost, as `taktsim stop-costs` has it, and striking stops out          |
| `src/results.ts`                   | what of that document the page shows besides the orders: OEE, stops, shifts, and its notes    |
| `src/names.ts`                     | where a name goes that would cover a plate                                                    |
| `src/words.ts`, `src/words.de.ts`  | every text of the page, in English and in German                                              |
| `src/settings.ts`                  | the language and the theme the person chose, kept by the browser                              |
| `src/people.ts`                    | where each person of a group stands and walks                                                 |
| `src/playback.ts`, `src/notice.ts` | the clock, the change to a new version of the model, what is wrong, and the lines that say so |
| `src/connection.ts`                | the open answer of the local server                                                           |
| `src/error.ts`                     | an error as the program tells it                                                              |
| `src/app.ts`                       | the page itself: pictures, hands, and what the parts above say                                |

Colours and fonts come from `website/theme`.

## What may import what

Oxlint checks this, types included (`.oxlintrc.json`):

- No module imports another in a circle. So only `main.ts` can import `app.ts`, which imports nearly all the others.
- Only `draw.ts` imports three.js.
- What reads a run (`model.ts`, `run.ts`, `tracks.ts`, `waits.ts`, `events.ts` and `recording/`) imports only these, and no
  package: neither the drawing nor the words. A new file in `recording/` is added to the list in `.oxlintrc.json`.

## Pictures

`pictures/` holds the page with every reference model, 500 stations, a line with shapes of its own, the light theme,
German, a phone and the presentation, and in `work.txt` what drawing each one costs. CI takes them again, with the browser
that Playwright brings and without a graphics card. A picture that looks different fails, as does one that costs over 10 %
more. If a change means it:

```sh
npx playwright install chromium   # once
cargo build -p taktsim-cli        # after npm run build: the page is inside the program
npm run pictures -- --update      # writes only those that look different; look at each before you commit it
```

`npm run pace -- <folder>` compares the time of the page's script with another build of the page, such as that of `main`:
for a picture while a line plays, for a jump, and in long tasks while the run arrives. It fails where the page is over 10 %
slower and by more than anybody notices (`scripts/pace.ts` has the limits).

## The moving picture of the README

`scripts/clip.ts` makes it again when the page or the toaster line has changed; what each step needs is said there. Look
at the stills before you record, and at the whole recording before you commit what is made of it:

```sh
export TAKTSIM=../target/release/taktsim            # or a released one
node scripts/clip.ts preview /tmp/stills            # the scene without a screen, one still a second
SCREEN=eDP-1 node scripts/clip.ts record /tmp/take.mp4   # full screen for about a minute, on Linux
node scripts/clip.ts encode /tmp/take.mp4           # writes docs/assets/toaster-line*
```

## What drawing costs on a machine

`npm run measure` checks all targets of spec §14 at once, in your own browser and with 500 stations: open the address it
prints, press "Measure", leave the page alone for a minute and press "Copy". Do this with a build of the program that is
to be released (`cargo build --release -p taktsim-cli`, then `TAKTSIM=../target/release/taktsim npm run measure`). With
`-- --slow 4` it runs in Playwright's browser, with the processor four times slower and without drawing. The script edits
a copy of the model; your own page with `?measure=all` behind its address measures the same but for the edits, and
changes no file. Leave `?measure=edits` to the script: it moves a station of the model it is opened with.

To look at one line, open the page with `?measure` behind its address and let the line play: it shows the time between pictures, the time of
the script, and how long the graphics chip works on a picture. Chrome and Edge tell the last one; Firefox doesn't. On
Linux with an AMD chip, the load is also in a file, whatever the browser; this reads it for 30 seconds, and the other
programs on the screen count too:

```sh
for i in $(seq 300); do cat /sys/class/drm/card*/device/gpu_busy_percent; sleep 0.1; done | sort -n | awk '{ a[NR] = $1; s += $1 } END { print "mean", s / NR, "p95", a[int(NR * 0.95)] }'
```
