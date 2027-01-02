# 14. From model to reality

<p class="ts-lede">A model is only as good as the data in it and the checks it passed. Measure, fit, then compare the model with the real line before you trust it.</p>

<div class="ts-panel">
<span class="ts-label">You will learn</span>

- What data a model of a line needs, and where it comes from.
- How to fit a distribution to measured times, and how to tell a good fit
  from a bad one.
- How to validate a model against the real line, and what taktsim's
  calibration will add.

</div>

**Builds on:** [4. Variability](04-variability.md),
[13. Simulation you can trust](13-trustworthy-results.md)

## Intuition

A weather forecast is checked against the weather. A forecaster who
predicted sun every day for a year and never looked out of the window would
not be trusted, however clever the method. A model of a line is a forecast
too: before anyone decides on a new buffer or a WIP cap from it, someone has
to check that it gets today's line right.

## The data a model needs

Every number on the earlier pages has a real counterpart on the shop floor:

- **Cycle times** per station, from machine logs, the manufacturing
  execution system (MES) or a stopwatch. Take them only from periods when
  the station was actually working; a cycle that includes a failure or a
  break is not a cycle time.
- **Failures and repairs**: when each stop began and ended, from the
  controller's state log or the maintenance system.
- **Setups, scrap and rework**: how often and how long, from the same logs
  and from quality records.
- **Output and WIP** over time: the numbers the model will be checked
  against.

taktsim reads such data from CSV files (ADR-0017); Parquet, OPC UA and MQTT
come later (spec §8). Adapters only read from production systems; nothing
ever writes to a controller.

## Fitting a distribution

The running example is welding. 300 measured welding times have a mean of
45.2 s and a CV of 0.61. (The data here are made up: they were drawn from a
lognormal with mean 45 s and sigma 0.6, so that we know the right answer.)

The simplest fit, the method of moments, uses just those two numbers: pick a
distribution and give it the same mean and, where it can, the same CV.
Three candidates:

- **Constant**: 45.2 s every time. Ignores variability.
- **Exponential** with mean 45.2 s. Its CV is always 1.
- **Lognormal** with mean 45.2 s and sigma 0.56, the value that gives a CV
  of 0.61.

The fit finds sigma 0.56, not the true 0.6, whose CV is 0.66. That is no
error in the method. The 300 measurements are a
[sample](04-variability.md#a-distribution-and-a-sample), and a sample's CV
differs from its distribution's by chance. Every fit carries this
uncertainty; more measurements make it smaller.

<figure class="ts-figure">
<div class="ts-label">Figure 14.1</div>
<div class="ts-figure-title">The lognormal follows the data; the exponential does not</div>
<div class="ts-plot">
{{#include img/14-fit.svg}}
</div>
<figcaption>Histogram of the 300 measured welding times with the fitted lognormal (dashed) and exponential (dotted) curves. Both curves have the data's mean (the highlighted line), so the mean cannot tell them apart; the shape can. The exponential expects the most welds near 0 s, where there are almost none.</figcaption>
</figure>

One number for how well a distribution fits is the Kolmogorov–Smirnov
distance. For every value, compare the share of measured times below it
with the share the distribution predicts; the distance is the largest gap.
0 is a perfect fit. Such a number is called a goodness-of-fit measure.

Even the true distribution does not reach 0 on a sample, so how large is
too large? For a distribution chosen in advance, with 300 measurements,
chance alone rarely produces a distance above about
$1.36 / \sqrt{300} \approx 0.08$. But here the mean and CV were fitted to
the same 300 times, which pulls the distribution towards them, so the
honest threshold is lower, roughly 0.05. The exponential, at 0.23, and the
constant, at 0.63, clearly fail. The lognormal, at 0.05, is borderline by
this number alone, which is one more reason for the next step.

## Validating the model

A good fit is not yet the test. The test is whether the model, with the
fitted times, behaves like the real line. Here the "real" line is line A
with the true welding times, watched for 20 shifts, and each model is
simulated 30 times:

{{#include tables/14-validation.md}}

The constant model is too optimistic by 7 parts per shift: it leaves out
welding's variability, so the two stations wait for each other less than
they really do. The exponential model is too
pessimistic by 29: it invents far more variability than there is. Only the
lognormal model agrees with the observed output within the confidence
intervals. Both sides need intervals, because the 20 observed shifts are a
sample too.

The rule behind "agrees" and "differs": the uncertainty of a difference
combines both ± values, as

$$\sqrt{h_\text{model}^2 + h_\text{observed}^2}$$

where each $h$ is a half-width. A gap within that is what chance alone
could explain. For the lognormal, $\sqrt{4.8^2 + 5.7^2} \approx 7.5$, more
than its gap of 5.3: it agrees. For the constant model,
$\sqrt{1.2^2 + 5.7^2} \approx 5.8$, less than its gap of 7.4: it differs.
"Differs" means the gap is larger than chance explains, not merely that
the numbers are not equal.

`taktsim compare` uses the same idea written with standard errors, at a
level corrected for the number of values it judges at once (ADR-0036 §7),
and adds the tolerance you declare. How much data that needs, measured on
the benchmark line of ADR-0036 §14 with no tolerance: one week of shifts
finds a bottleneck 20 % slower than the model says about two times in three.

Agreement on one number is necessary, not sufficient. Check several:
output, but also how often each station is starved or blocked, and how full
the buffers are. And check on data the model was not fitted to.

## Calibration in taktsim

Fitting each input by hand works for a two-station line. For a real plant,
taktsim's calibration (spec §6, the v0.6 tier) will close the loop
automatically. It simulates the measured days with many seeds and scores
the gap of each metric. It then adjusts the numbers you declared free,
within their bounds, and stops when another step would change nothing that
chance does not hide, or when the budget is spent. The last days are kept out
of the fit and judge it: a model that only repeats the days it was fitted to
has not been tested.

The result is a report: each number before and after with its error bound, the
gap of each metric before and after, the runs and seeds, and a verdict. The
verdict is calibrated, partially calibrated or rejected, or it says that it
cannot tell yet, for example because two numbers have the same effect on
everything you measured. The model itself is never silently changed;
calibration returns a new version.

## Rule of thumb

<div class="ts-panel ts-rule">
<span class="ts-label">Rule of thumb</span>

Fit the mean and the variability, not just the mean. Then compare the
model with the real line on several numbers, each with its confidence
interval, before you use it to decide anything.

</div>

## Try it yourself

- Take 30 of your own measured times of a repeated task and compute their
  mean and CV. Which of the three candidates would you choose?
- In the table, the constant model is closer to the observed output than
  the exponential one, yet both fail. Which would mislead you more if you
  used it to size a buffer? (The constant model. It sees too little
  variability and overestimates output, 630.8 against 623.4 parts per
  shift, so it suggests a smaller buffer than the real line needs.)

## Further reading

- Averill M. Law, *Simulation Modeling and Analysis*, chapter 5 ("Building
  Valid, Credible, and Appropriately Detailed Simulation Models") and
  chapter 6 ("Selecting Input Probability Distributions").
- Spec §6, "Calibration and self-optimization", and
  [ADR-0017](../adr/0017-csv-adapter-and-observation-table.md), the CSV
  adapter.

This is the end of the learning path. The [glossary](glossary.md) collects
every term, with the page that introduces it.
