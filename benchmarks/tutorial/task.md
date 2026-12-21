# The task: model the packing line

This file is the task an AI agent is given to do the work of the agent tutorial
(`docs/tutorial.md`) on its own, without reading the tutorial. To try it, as
`docs/try-it.md` does in its step "Hand the task to an AI agent": copy this file
and the three beside it into an empty folder, start an agent there with
`taktsim` on its path, and give it everything below the `---` line.

---

You have a command-line tool, `taktsim`, for simulating production lines. You
have nothing else about it: no documentation and no examples. Start with
`taktsim describe`, which lists every command with an example, and then
`taktsim describe <command>`, which prints one with its arguments, input schemas
and exit codes. Every command takes `--format json`, and `--format json-summary`
for the short form.

In this directory:

- `line.md`: a packing line as its production engineer describes it, and what
  the two CSV files hold;
- `fit-weeks.csv`: two weeks of the line's measurements, 2 to 13 March 2026;
- `check-weeks.csv`: the next two weeks, 16 to 27 March 2026.

Do this:

1. Build a model of the line from `line.md`. Check that it is valid, and draw
   its flow for the engineer to confirm.
2. Run it, with enough replications that every result states its accuracy.
3. Compare it with `fit-weeks.csv`. Where it does not agree, find out from the
   data what is wrong, and fix the model as a new version (keep the first).
   Change a value only for a reason the data give, not by trying values until
   the comparison passes.
4. Compare the fitted model with `check-weeks.csv`, which you did not fit on.
5. Answer the engineer's question in `line.md`: would a rack of 16 places
   instead of 8 pack more parts?

Report:

- the model files, the first and the fitted one, and what you changed and why;
- each comparison's verdict, with the values that differed or that the data
  could not show to be within their thresholds;
- the answer to the question, as a difference with its accuracy, and what it
  rests on;
- where `taktsim` stopped you or misled you: an error you could not act on, a
  flag or name you had to guess, an output you misread.
