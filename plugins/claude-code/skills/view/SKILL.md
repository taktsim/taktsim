---
name: view
description: Shows a production line moving, in the browser pane of Claude Code Desktop or in the person's browser, takes the person to a station at a moment, or saves a run as one web page that opens on a phone, with the taktsim command. Use when someone wants to see, watch or play a taktsim model or a stored run, asks to be shown what holds the line up or where parts wait, or wants to follow the drawing while the model is changed.
---

# Show a line with taktsim view

`taktsim view` serves a page on this computer that plays the line, and draws it again
each time its files are saved. This page says how to bring it before the person. For
building a model or answering with numbers, use the skill
[simulate](../simulate/SKILL.md).

## 1. Can this taktsim do it?

```sh
taktsim describe view
taktsim describe view focus
```

They list the flags and what each result means. If they are refused, the program is
older than 0.4.0: offer to update it.

Then ask yourself where the person is. The page of steps 2 to 4 opens only on the
computer that the program runs on. If the person is on a phone, or the program runs in a
cloud or SSH session or from the container image, save the run as a page instead (step 5).

## 2. Start it

Run `taktsim view line.yaml --no-open --format json`, with the person's model, as a
background task, because it goes on until it is stopped. Its `view.ready` message, on
stderr, holds the page's `url`. The port is 8300, or another one if that is taken: use
the one it says. Read stderr for errors too: a model that doesn't load is named there. A
page started with one shows no line until the file is mended; if it breaks later, the last
line that loaded stays.

If you started a viewer for this model before and it still runs, use that one instead of
starting a second.

## 3. Open the page

- **You have tools for a browser pane,** as in a local session of Claude Code Desktop:
  open the `url` there. If your tool wants the name of a server instead, it needs the entry
  `{"name": "line", "url": "<url>"}` in the `configurations` of `.claude/launch.json`,
  without the `/` at the end of the address. That file belongs to the person's project, so
  ask before you change it, and keep what else is in it. With only a name and an address,
  the pane joins the page that runs already. The entry is of no use once the viewer has
  stopped or has another port: offer to remove or correct it then.
- **You have none, the person says no, or the pane stays empty:** give the person the
  `url` to open in their browser. In Claude Code Desktop they can open the pane themselves
  with the button **Browser**.

## 4. Take the person there

Run `taktsim view focus weld --at 2h`, with the component's `id` and the moment since the
start of the run. The page goes there and stops. Add `--port` if the port is not 8300,
and `--format json` to read `pages`: with 0, no open page got it, and the next one that
is opened or looked at goes there. Then say in a sentence what to look at, and ask what
they see: you know that the page was told, not what is on the screen.

To show what holds the line up, find it first with the skill simulate. The page plays
one run, so take the moment from that same run: find it with `taktsim trace query`, for
example the calls for a fitter with the filter `message == 'people_wanted'`. Then show that
run:

- **The file is still as it was run:** show the file, and set the seed of that run
  and what else was set for it, such as `taktsim view line.yaml --set model.seed=3`. The
  same happens in it, though its run id is another, and the machines keep the shapes that
  `line.shapes.yaml` gives them.
- **The file has changed since:** `taktsim view --run <run_id>`. A stored run stays as it was
  and doesn't follow the file, but it has no shapes: its machines are plain blocks.

To show how well the model fits what the plant measured, keep the answer of `compare` or
`calibrate` as JSON and give it to `view`: `taktsim view line.yaml --fit gap.json`. Each station
then shows its simulated and its measured values, and ≠ marks where they don't match. The line has
to be the one that was compared, with the same values set; after `calibrate` it is the fitted model
that it wrote. If `taktsim describe view` doesn't list the flag, the program is older than 0.6.0.

To show what each stop of a day cost, run
`taktsim stop-costs line.yaml march.csv --checks line.checks.yaml --day 2026-03-17 --view`: the page
plays that day, lists its stops with their cost, and plays the day again without those that the person
unticks. Like `taktsim view` it goes on until it is ended, so run it in the background. It needs
taktsim 0.6.0 as well.

## 5. Where that page can't be opened: save the run as a page

```sh
taktsim view line.yaml --save line.html
```

This saves one run as one web page, with the viewer and the shapes of the machines in it. It
opens in any browser, also on a phone and without taktsim, and the person can play it, zoom
and tap a station. Prefer it to a picture or a film of the viewer. It ends by itself, so no
background task is needed. If `taktsim describe view` doesn't list the flag, the program is
older than 0.5.0: offer to update it.

- **Open it at the right moment:** nobody can send this page anywhere later. Find the moment
  first, as in step 4, and add it: `taktsim view line.yaml --at 2h --save line.html`, with the
  seed set as there. A stored run goes with
  `taktsim view --run <run_id> --at 2h --save line.html`. Then say which station to tap.
- **Ask before it leaves this computer.** The file holds the whole model and the run, not only
  the picture. Before you give it to any service on the web, also as a private page that only
  the person can open, or to anybody else, say that it holds the whole model, name where it
  would go, and wait for a yes. To show or hand over the local file needs no question.
- **Bring it to the person** the way this client shows a web page: as a file they can open, or,
  after their yes, as a private page if you have a tool for that. If a tool wants files of its
  own kind, give it this one unchanged. If you have neither, say where the file is.
- **It doesn't follow the file,** and stations can't be moved in it. After a change, save it
  again under a new name: a file that is there is never replaced.

## Care

- One run is one example. What the person sees at a moment explains an answer; the answer
  itself comes from several seeds.
- When the page shows a model file and the person moves a station, its place is kept in a
  layout file beside the model. That file is theirs: leave it, and let it go into
  version control.
- Leave the viewer running while the person looks. Stop only one that you started.
