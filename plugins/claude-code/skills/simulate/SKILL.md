---
name: simulate
description: Simulates a production line with the taktsim command. Use when someone asks how many parts a line, cell or plant will make, what holds it back, how big a buffer should be, what a breakdown, changeover, shift plan, scrap, rework or another machine costs or gains, whether orders will be on time, or whether a model matches measured plant data; and when they mention taktsim, a `.taktsim` folder, or a YAML model with `components` and `flow`. Use it instead of an estimate from averages or a simulation script of your own.
---

# Simulate a production line with taktsim

taktsim plays out a line, described in a text file, part by part, and says what
comes out and how sure each number is. The `taktsim` command describes itself.
This page only says how to begin and what to watch for: names of commands, flags,
model keys and results come from the program, which may be newer than anything you
remember.

## 1. Is it there?

```sh
taktsim --version
```

If the command is not found, read [install.md](install.md) in this folder, and ask
the person before you install anything.

## 2. Let it tell you how it works

```sh
taktsim describe
taktsim describe run
taktsim schema model
taktsim schema Machine
```

`describe` lists the commands and what each exit code means; `describe <command>`
gives one command's flags, inputs, results and warnings. `schema model` is the
format of a model file, and `schema <type>` one kind of component. The first is long: if
your shell cuts it, read it in parts. Read what you
need before you write a model or a command, and don't guess a name.
If `describe run` is refused, the program is older than 0.3.0: offer to update it.

## 3. From the question to an answer

1. **Collect the facts of the line:** the stations in order, the time per part and
   how much it varies, the places where parts wait and how many fit, breakdowns,
   shifts, and how parts arrive. Look in the person's files first, then ask for
   what is missing and matters. Where you assume a value, say so in the answer.
2. **Write the model** as a file in the person's project, and check it with
   `taktsim validate`. An error names the place and the fix. `taktsim render`
   draws the line, so the person can say whether it is theirs.
3. **Run it over several seeds,** such as `--seed 1..20`. One seed is one day's
   luck. If the model draws nothing at random, every seed gives the same answer: say
   so, and ask how much the times vary.
4. **Check it against measurements** with `taktsim compare`, if there are any.
   Take a value from the data; don't try values until the comparison passes.
5. **For a change,** run the model again with `--set` on the same seeds, or a second
   file if a station or a path is added. Then compare the two runs with
   `taktsim what-if`: it gives the difference with its own range and says whether it is
   more than luck. Don't judge that yourself from the two ranges.
   For "how many" or "how large", try one value at several settings with
   `taktsim sweep`: it says which is best and which can't be told from the best. If
   `describe sweep` is refused, the program is older than 0.5.0.
6. **For "what should we improve first?"** run the model over 20 seeds and give that
   experiment's id to `taktsim explain`: it tries a small improvement of each station,
   person, buffer and piece of equipment, and ranks them. The busiest station is often
   not the answer. If it says that several cannot be told apart, say so too, and also what
   it did not try. It judges all changes together, which is stricter than `sweep` or
   `what-if`. Where one of these finds a gain that `explain` says may be chance, give both
   and this reason. To show the first ones on the line, run `taktsim explain <id> --view`;
   it stays open as `taktsim view` does. If `describe explain` is refused, the program is
   older than 0.5.0.

## When the person wants to see the line

`taktsim view <model>` plays one run in the browser and follows the file while it is
edited. It stays open until it is stopped, so start it in the background, or give the
person the command. Machines and products can look like the real ones: for `line.yaml`,
write `line.shapes.yaml` beside it, by what `taktsim schema shapes` says, and check it
with `taktsim shapes line.yaml`. If `describe view` is refused, the program is older than
0.4.0.

## Reading what it prints

- The plain text of a run is short and answers most questions. `--format json-summary` has
  every value to read by name, and is long for a large line; `--format json` is everything.
  Keep stdout and stderr apart: merged with `2>&1` they are not valid JSON.
- An exit code other than 0 is not always a failure. `taktsim describe` says what
  each means: a model that doesn't match its data has one of its own.
- Warnings, and a value it can't tell yet, belong in the answer.

## Answering the person

- Begin with the answer in plain words, then the number with its range and unit.
  Never give a number without its range, or without saying that it is one run.
- If seeing it would help, offer to show the line moving: the skill
  [view](../view/SKILL.md) says how.
- Say what the model leaves out and which values you assumed. A model that was not
  compared with measurements shows what the description implies, not what the plant
  does.
- If taktsim can't describe something about the line, say so. Don't leave it out in
  silence.

## Care with files

- Keep the person's model as it is: use `--set`, or write a new file beside it.
- Runs are kept in a `.taktsim` folder, which can grow large. It doesn't belong in
  version control. `explain` keeps the runs of every change it tries; with `--no-traces`
  they take little room, but keep the traces of a run in steady state: `explain` may need
  them to count all changes from one time on. `taktsim store list` shows what removing a
  run would free; ask before you remove one.
