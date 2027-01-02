# What taktsim can do

taktsim answers questions about a production line before anyone changes the real one.
You describe the line in a text file, the model; taktsim plays out shifts of it, part
by part, and tells you what came out and how sure each number is.

Below, each thing it can do today comes with the question it answers and an example
from the step of [Try it](try-it.md) that shows it.

## The line in every example

The tour uses one small line: two machines with a buffer, a place where parts wait,
between them.

```text
  source ----> cut ----> buffer ----> weld ----> sink
    |           |          |            |          |
    |           |          |            |          '- counts the finished parts
    |           |          |            '- about 45 s a part; breaks down about
    |           |          |               every 2 hours, for 10 minutes
    |           |          '- up to 5 parts wait here
    |           '- 40 s a part
    '- a part arrives about every 50 s
```

`source` is where parts come in, `sink` the end of the line. A shift is eight hours.

## 1. Describe a line, and have mistakes caught before it runs

**The question:** "Have I described my line correctly?"

The line above takes eleven lines of text, a file you can keep and share. taktsim
reads it before running anything, and refuses a misspelt word, a missing value or a
number without its unit, saying where the mistake is and what to write instead.

**Try it, step 2:** with `cycle_tme` typed instead of `cycle_time`, taktsim answers
"unknown key `cycle_tme` (did you mean `cycle_time`?)", on line 6 of the file.

## 2. Simulate a shift: how many parts, and where the time went

**The question:** "How many parts will this line make in a shift, and what is each
machine doing all day?"

**Try it, step 2:** one shift made 438 parts, 54.8 an hour. The welder worked 69 % of
the time, waited for parts 23 % and was broken down 8 %. The cutter stood idle 35 % of
the time, because parts arrive more slowly than it cuts them.

## 3. Watch the line run

**The question:** "What does it look like when a machine breaks down, and what happens
to the ones around it?"

`taktsim view` shows the line in your browser and plays the shift: parts move, buffers
fill, a machine that breaks down lights up in red and with a sign of its own. You can
pause, change the speed, jump to any moment or to the next breakdown. It follows the
file: save a change, and the page shows the changed line at the same moment. There is a
view without controls for a meeting, a light and a dark look, and German and English.
When the run has ended, the page also shows the OEE of each station, the time lost to each
kind of stop, and what each shift made. With `--fit` it shows at each station what the model says
beside what you measured, and marks where the two don't match.
The page comes from your own computer and nothing leaves it.

With `taktsim view line.yaml --save line.html` you get one run as one web page. It opens on
your phone, or for a colleague who doesn't have taktsim. The file holds the whole model, so
give it only to people who may see that.

Your machines can look like yours: a second file describes them, and your products, as
simple solids that move as they work: a press waits, strikes and lifts, a robot reaches with
its arm. You can have an AI agent write it from a few
sentences about each machine. This is a trial, and a later version may change the file's
format ([Explore more](try-it-more.md), step 18).

**Try it, step 3:** the welder breaks down 38 minutes into the shift. The buffer behind
the cutter fills, and just under six minutes later the cutter stands still too.

## 4. Say how sure a number is

**The question:** "How much can I trust 438?"

One shift is one sample, like one day at the plant: when parts arrive and when the
welder breaks down are a matter of luck. taktsim plays many shifts, each with
different luck, and gives the average with a range. The same command gives the same
numbers again, on any computer.

**Try it, step 4:** over twenty shifts, 437 ± 7 parts: over many shifts, the average
per shift lies between 430 and 444 parts, 95 % sure. Single shifts vary more than
that.

## 5. Check the model against what the plant measured

**The question:** "Does my model behave like the real line?"

You give taktsim a file of what was measured on the line (a table, as a spreadsheet
saves it) and a short file saying what to compare and how close is close enough. For
each value it answers "matches", "doesn't match", or "can't tell yet" when there is
too little data to decide. One of the things to compare is when each order was
finished, against the plant's own list.

**Try it, step 5:** against a week of measurements, one value doesn't match: the
welder waits for parts 24 % of the time in the model, 9 % on the line. The real welder
is slower. With 55 seconds instead of 45, nothing contradicts the model, but five of
seven values still say "can't tell yet": one week cannot prove the model right.
With `--details`, a score says how far the model is off: 5.9 before the change, 1 after
it. About 1 is what chance alone makes.

**And are the data themselves right?** `taktsim check-data` names the rows that are wrong, such as
a count that is missing, a value that cannot be or a counter that falls, and those to look at, such as
rows that are there twice or a signal that stood still. Explore more, step 28, has a day with such mistakes.

**And who finds the right numbers?** `taktsim calibrate` does: you say which times may change, and it
fits them to some of the days and judges the model on the others. It says how sure each time is, and
gives no model where the data cannot tell. Explore more, step 30, finds the welder's time that way.

**And what did yesterday's stops cost?** With a model that fits and the plant's list of stops,
`taktsim stop-costs` plays the day again with just these stops and without each of them. It says how many
parts each one cost, and how many are missing that no stop in the list explains. In Explore more, step 32,
that leads to a stop of 24 minutes that nobody had counted. With `--view` you see that day in the browser,
strike a stop out there, and watch the day without it.

## 6. Try a change, and see whether it really helps

**The question:** "If we make the buffer bigger, or a machine faster, will the line
make more, or is the difference only luck?"

taktsim runs the line with and without the change, on the same luck (the same
arrivals and breakdowns), and says whether the difference is more than chance.

**Try it, step 6:** a buffer of 40 parts instead of 5: "Higher with the change: sink
parts per hour, 54.6 → 56.8, by 2.2 ± 0.5." A shift reached 450 parts in 2 of 20
runs before, and in 13 of 20 after. Whether 2.2 parts an hour is worth 35 more places
is your call.

## 7. Shifts, breaks and planned stops

**The question:** "What does a week on two shifts deliver, with breaks, nights and
weekends off, and a cleaning stop at a different time each morning?"

A shift calendar in the model says when the line works; taktsim gives each shift's
output.

**Try it, step 7:** on the first Monday, the early shift made 54.9 parts an hour and
the late shift 58.5.

## 8. OEE, and the plant's own figure

**The question:** "Does the model agree with the OEE our plant reports?"

OEE, overall equipment effectiveness, is the share of planned time in which a machine
made good parts at full speed. taktsim gives it for every machine, and checks it
against the plant's own figure.

**Try it, step 8:** the welder's OEE is 68 % in the model and 61 % at the plant, which
counts its speed against a rated 40 seconds a part. Told that rated time, the model
says 61 % too.

## 9. Hand the work to an AI agent

**The question:** "Can an AI agent do this for me?"

An agent uses the same commands and reads the same answers as you.

**Try it, step 9:** give an agent an engineer's description of a packing line and its
measurements, and see where it gets stuck on the way to a model that matches.

## 10. Lines that do more than pass a part along

The line in the examples is a simple one. These are in [Explore more](try-it-more.md),
each with a small line of its own:

- **"Will this week's orders be on time?"** You give a list of orders with their dates.
  taktsim names the ones that finish late, in how many of the runs and by how much. In the
  example, 78 % are on time, and with a second welder all of them. You can also say which
  order goes first, and go in the viewer to the moment an order was complete (step 15).
- **"Are there enough bolts?"** A station joins parts by a parts list, such as a frame and
  six bolts, and waits when one of them is missing (step 13).
- **"The saw is fast, so why does it wait?"** One part becomes many, such as a panel cut
  into eight boards (step 14).
- **"Can the repair bench keep up?"** Faulty parts leave the line, are repaired beside it
  and are tested again (step 6).
- **"Which station stops the line most?"** On a car line all stations move on together,
  and one that breaks down stops them all (step 16).
- **"Is it the jams or the tool changes?"** A machine can have several kinds of stop, each
  with its own times. taktsim says what each one costs, and checks how many there are and how
  long they last against the plant's list of stops (step 19).
- **"Do we need a second fitter?"** A model can say who clears a stop, repairs a machine or
  changes it over, and how far they walk. In the example the one fitter is free half of the
  time, and still each press waits for them 9 % of the shift (step 20).
- **"How many machines can one person run?"** A model can say who loads and unloads a machine
  that runs alone in between, and what is done by hand. In the example one person keeps three
  lathes and a bench going, and a second one brings a fifth more parts (step 21).
- **"How many pallets do we need?"** Pallets, fixtures and grippers exist in a limited number.
  taktsim tries one number after the other. In the example the fifth pallet still brings more
  parts, and from the seventh on they only wait longer (step 22).
- **"What should we change first?"** taktsim tries a small improvement of each thing in the line
  and puts them in order of what they bring. In the example that is one more pallet, and not a
  faster press, although the presses work most of the time (step 23).
- **"What does a week bring in which Friday ends at noon and a fitter is ill?"** A model can say
  what is different on one date, and how often people are missing on days that nobody knows
  beforehand (steps 25 and 26).
- **"How many parts go on the truck by ten?"** A run can start with the parts that are in the
  line. In the example 22 parts are there at six, and the shift makes 118 by ten and not 96
  (step 27).
- **"Bigger lots, or a faster changeover?"** The whole line runs empty and changes over
  as one (step 17).

Explore more also has parts sent different ways, variants in a planned order, and a line
of 499 machines.

## What it does not do yet

- **You can't build a line in the picture.** You write the line as text, and the picture
  follows it. `taktsim render` gives the line's flow as a diagram for a document.
- **The picture shows one run,** so its numbers have no range. `taktsim run` with many
  seeds gives that.
- **It does not repair a model by itself.** `calibrate` fits the numbers that you name, within
  limits that you set. If something is missing in the model, such as a kind of stop, you (or an
  agent) have to add it.
- **It does not search for the best settings of several values together,** such as buffers and
  people. You try one value at up to 20 settings.
- **It does not know what a change costs.** It says what each one brings.
- **It does not connect to machines.** It reads measurements from files, and never
  sends anything to a machine.
- **Some lines are out of reach:** transport between stations, maintenance plans, energy
  and cost.
