# The task: model the packing line

This is what an agent is given to do the tutorial's work on its own, without the
tutorial (ADR-0044 §5). The owner's Try it session (`docs/try-it.md`, the step
"Hand the task to an AI agent") gives this file to a new agent session. A nightly run with a real model, once
the owner sets a key and a budget, will give it the same file and keep the
transcript. Copy the three files beside this one into an empty directory and
start the agent there.

---

You have a command-line tool, `taktsim`, for simulating production lines. You
have nothing else about it: no documentation and no examples. Start with
`taktsim describe`, which prints every command with its arguments, input
schemas, exit codes and an example. Every command takes `--format json`.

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
