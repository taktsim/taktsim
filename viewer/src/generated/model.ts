// Generated from schemas/model/1.0.json by `npm run types`. Do not edit.

/**
 * A component: `id`, `type` and the parameters of that type.
 */
export type Component = ({
/**
 * From 1 to 65535 parts.
 */
capacity?: string
/**
 * The time one unit takes, drawn when its cycle starts. A bare duration is a constant.
 */
cycle_time: (string | {
dist: "exponential"
mean: Duration
} | {
dist: "normal"
mean: Duration
sd: Duration
} | {
dist: "lognormal"
mean: Duration
sigma: number
} | {
dist: "uniform"
max: Duration
min: Duration
} | {
dist: "triangular"
max: Duration
min: Duration
mode: Duration
} | {
cv: number
dist: "gamma"
mean: Duration
} | {
dist: "erlang"
k: number
mean: Duration
} | {
dist: "weibull"
scale: Duration
shape: number
})
/**
 * The time one unit of a variant takes, instead of `cycle_time`, from the same stream. Each is a variant some Source declares, and not a constant 0s.
 */
cycle_time_by_variant?: {
/**
 * The time one unit takes, drawn when its cycle starts. A bare duration is a constant.
 */
[k: string]: string | {
dist: "exponential"
mean: Duration
} | {
dist: "normal"
mean: Duration
sd: Duration
} | {
dist: "lognormal"
mean: Duration
sigma: number
} | {
dist: "uniform"
max: Duration
min: Duration
} | {
dist: "triangular"
max: Duration
min: Duration
mode: Duration
} | {
cv: number
dist: "gamma"
mean: Duration
} | {
dist: "erlang"
k: number
mean: Duration
} | {
dist: "weibull"
scale: Duration
shape: number
}
}
id: ComponentId
/**
 * A duration: a number and one of the units d, h, min, s, ms, with at most one space; exact to the nanosecond.
 */
ideal_cycle_time?: string
/**
 * The ideal time of one unit of a variant, instead of `ideal_cycle_time`. Each is a variant some Source declares; a variant not listed takes `ideal_cycle_time`, or else its own mean cycle time. Not above the variant's mean cycle time.
 */
ideal_cycle_time_by_variant?: {
/**
 * A duration: a number and one of the units d, h, min, s, ms, with at most one space; exact to the nanosecond.
 */
[k: string]: string
}
/**
 * The up time from the end of a repair (or time zero) to the next failure, in calendar time: it counts all the time the machine is up, whatever it does, so a failure can strike while it works, waits, is blocked or changes over, and it never counts the time it is down. A bare duration is a constant: the machine fails on a fixed schedule, so name a distribution unless regular failures are meant. Comes with `mttr`.
 */
mtbf?: (string | {
dist: "exponential"
mean: Duration
} | {
dist: "normal"
mean: Duration
sd: Duration
} | {
dist: "lognormal"
mean: Duration
sigma: number
} | {
dist: "uniform"
max: Duration
min: Duration
} | {
dist: "triangular"
max: Duration
min: Duration
mode: Duration
} | {
cv: number
dist: "gamma"
mean: Duration
} | {
dist: "erlang"
k: number
mean: Duration
} | {
dist: "weibull"
scale: Duration
shape: number
})
/**
 * The time a repair takes, drawn at each failure. While down the machine starts nothing, takes nothing in and passes nothing on; each unit in its cycle pauses and, once repaired, resumes with the time it had left, so nothing is lost or restarted. A bare duration is a constant. Comes with `mtbf`.
 */
mttr?: (string | {
dist: "exponential"
mean: Duration
} | {
dist: "normal"
mean: Duration
sd: Duration
} | {
dist: "lognormal"
mean: Duration
sigma: number
} | {
dist: "uniform"
max: Duration
min: Duration
} | {
dist: "triangular"
max: Duration
min: Duration
mode: Duration
} | {
cv: number
dist: "gamma"
mean: Duration
} | {
dist: "erlang"
k: number
mean: Duration
} | {
dist: "weibull"
scale: Duration
shape: number
})
/**
 * A component id: letters, digits and `_`, starting with a letter or `_`, optionally joined by single `-`.
 */
produces: string
/**
 * Changeover times. The first unit costs none; a unit of another variant takes the `matrix` entry for that change, otherwise `per_variant`, otherwise none. A failure pauses a changeover under way, which resumes with the time it had left once repaired.
 */
setup?: ({
[k: string]: unknown
} & {
/**
 * The changeover time of each listed change of variant. `0s` means the change costs nothing: no timer, no `setup` state.
 * 
 * @minItems 1
 */
matrix?: [{
/**
 * A component id: letters, digits and `_`, starting with a letter or `_`, optionally joined by single `-`.
 */
from: string
time: Distribution
/**
 * A component id: letters, digits and `_`, starting with a letter or `_`, optionally joined by single `-`.
 */
to: string
}, ...({
/**
 * A component id: letters, digits and `_`, starting with a letter or `_`, optionally joined by single `-`.
 */
from: string
time: Distribution
/**
 * A component id: letters, digits and `_`, starting with a letter or `_`, optionally joined by single `-`.
 */
to: string
})[]]
/**
 * A duration (a constant), or a distribution named by `dist` with named parameters.
 */
per_variant?: (string | {
dist: "exponential"
mean: Duration
} | {
dist: "normal"
mean: Duration
sd: Duration
} | {
dist: "lognormal"
mean: Duration
sigma: number
} | {
dist: "uniform"
max: Duration
min: Duration
} | {
dist: "triangular"
max: Duration
min: Duration
mode: Duration
} | {
cv: number
dist: "gamma"
mean: Duration
} | {
dist: "erlang"
k: number
mean: Duration
} | {
dist: "weibull"
scale: Duration
shape: number
})
})
type: "Assembly"
} | {
/**
 * The places of the buffer, at least 1. A buffer of no places is a direct edge. The buffers an on-demand Source reaches through buffers alone hold at most 65535 places together.
 */
capacity: string
/**
 * Which part leaves first: first into the buffer, last into it, or highest priority, then first into it. Default fifo.
 */
discipline?: ("fifo" | "lifo" | "priority")
id: ComponentId
type: "Buffer"
} | {
/**
 * From 1 to 65535 parts.
 */
capacity?: string
id: ComponentId
/**
 * A duration: a number and one of the units d, h, min, s, ms, with at most one space; exact to the nanosecond.
 */
ideal_inspection_time?: string
/**
 * The ideal time of one inspection of a variant, instead of `ideal_inspection_time`. Each is a variant some Source declares; a variant not listed takes `ideal_inspection_time`, or else its own mean inspection time. Not above the variant's mean inspection time.
 */
ideal_inspection_time_by_variant?: {
/**
 * A duration: a number and one of the units d, h, min, s, ms, with at most one space; exact to the nanosecond.
 */
[k: string]: string
}
/**
 * A duration (a constant), or a distribution named by `dist` with named parameters.
 */
inspection_time: (string | {
dist: "exponential"
mean: Duration
} | {
dist: "normal"
mean: Duration
sd: Duration
} | {
dist: "lognormal"
mean: Duration
sigma: number
} | {
dist: "uniform"
max: Duration
min: Duration
} | {
dist: "triangular"
max: Duration
min: Duration
mode: Duration
} | {
cv: number
dist: "gamma"
mean: Duration
} | {
dist: "erlang"
k: number
mean: Duration
} | {
dist: "weibull"
scale: Duration
shape: number
})
/**
 * The time one inspection of a variant takes, instead of `inspection_time`, from the same stream. Each is a variant some Source declares, and not a constant 0s.
 */
inspection_time_by_variant?: {
/**
 * A duration (a constant), or a distribution named by `dist` with named parameters.
 */
[k: string]: string | {
dist: "exponential"
mean: Duration
} | {
dist: "normal"
mean: Duration
sd: Duration
} | {
dist: "lognormal"
mean: Duration
sigma: number
} | {
dist: "uniform"
max: Duration
min: Duration
} | {
dist: "triangular"
max: Duration
min: Duration
mode: Duration
} | {
cv: number
dist: "gamma"
mean: Duration
} | {
dist: "erlang"
k: number
mean: Duration
} | {
dist: "weibull"
scale: Duration
shape: number
}
}
/**
 * The most times a part may be sent to rework in its life, by any Inspection: a part sent that often that fails again is scrapped. Absent: no limit.
 */
max_reworks?: number
/**
 * A duration (a constant), or a distribution named by `dist` with named parameters.
 */
mtbf?: (string | {
dist: "exponential"
mean: Duration
} | {
dist: "normal"
mean: Duration
sd: Duration
} | {
dist: "lognormal"
mean: Duration
sigma: number
} | {
dist: "uniform"
max: Duration
min: Duration
} | {
dist: "triangular"
max: Duration
min: Duration
mode: Duration
} | {
cv: number
dist: "gamma"
mean: Duration
} | {
dist: "erlang"
k: number
mean: Duration
} | {
dist: "weibull"
scale: Duration
shape: number
})
/**
 * A duration (a constant), or a distribution named by `dist` with named parameters.
 */
mttr?: (string | {
dist: "exponential"
mean: Duration
} | {
dist: "normal"
mean: Duration
sd: Duration
} | {
dist: "lognormal"
mean: Duration
sigma: number
} | {
dist: "uniform"
max: Duration
min: Duration
} | {
dist: "triangular"
max: Duration
min: Duration
mode: Duration
} | {
cv: number
dist: "gamma"
mean: Duration
} | {
dist: "erlang"
k: number
mean: Duration
} | {
dist: "weibull"
scale: Duration
shape: number
})
/**
 * The rates for a part whose last inspection sent it to rework, at whichever Inspection it reaches next. Both keys; `{scrap_rate: 0%, rework_rate: 0%}`: a repaired part always passes. Absent: the first rates apply to every inspection.
 */
retest?: {
/**
 * The chance that an inspection ends so, from 0% to 100%, written with its unit.
 */
rework_rate: string
/**
 * The chance that an inspection ends so, from 0% to 100%, written with its unit.
 */
scrap_rate: string
}
/**
 * The chance that an inspection ends so, from 0% to 100%, written with its unit.
 */
rework_rate?: string
/**
 * The rework rate of a variant, instead of `rework_rate`, which must be written too: a variant not listed takes it. Each is a variant some Source declares. With the variant's scrap rate at most 100% together.
 */
rework_rate_by_variant?: {
/**
 * The chance that an inspection ends so, from 0% to 100%, written with its unit.
 */
[k: string]: string
}
rework_to?: ComponentId
/**
 * The chance that an inspection ends so, from 0% to 100%, written with its unit.
 */
scrap_rate?: string
/**
 * The scrap rate of a variant, instead of `scrap_rate`, which must be written too: a variant not listed takes it. Each is a variant some Source declares. With the variant's rework rate at most 100% together.
 */
scrap_rate_by_variant?: {
/**
 * The chance that an inspection ends so, from 0% to 100%, written with its unit.
 */
[k: string]: string
}
type: "Inspection"
} | (({
takt: {
[k: string]: unknown
}
[k: string]: unknown
} | {
setup: {
[k: string]: unknown
}
[k: string]: unknown
}) & {
id: ComponentId
/**
 * A changeover all stations make together. Before the first unit of another variant is worked, the line runs empty; then every Machine and Assembly of it changes over from the same instant, for one time drawn for the line: the `matrix` entry for that change, otherwise `per_variant`, otherwise none. The first unit costs none. The stations have no `setup` of their own. A failure pauses that station's changeover, and work starts when the last is done.
 */
setup?: ({
[k: string]: unknown
} & {
/**
 * The changeover time of each listed change of variant. `0s` means the change costs nothing: no timer, no `setup` state.
 * 
 * @minItems 1
 */
matrix?: [{
/**
 * A component id: letters, digits and `_`, starting with a letter or `_`, optionally joined by single `-`.
 */
from: string
time: Distribution
/**
 * A component id: letters, digits and `_`, starting with a letter or `_`, optionally joined by single `-`.
 */
to: string
}, ...({
/**
 * A component id: letters, digits and `_`, starting with a letter or `_`, optionally joined by single `-`.
 */
from: string
time: Distribution
/**
 * A component id: letters, digits and `_`, starting with a letter or `_`, optionally joined by single `-`.
 */
to: string
})[]]
/**
 * A duration (a constant), or a distribution named by `dist` with named parameters.
 */
per_variant?: (string | {
dist: "exponential"
mean: Duration
} | {
dist: "normal"
mean: Duration
sd: Duration
} | {
dist: "lognormal"
mean: Duration
sigma: number
} | {
dist: "uniform"
max: Duration
min: Duration
} | {
dist: "triangular"
max: Duration
min: Duration
mode: Duration
} | {
cv: number
dist: "gamma"
mean: Duration
} | {
dist: "erlang"
k: number
mean: Duration
} | {
dist: "weibull"
scale: Duration
shape: number
})
})
/**
 * Its stations, at least two, in the order of the flow, each with one edge to the next: Machines and Assemblies with room for one unit, which pass their units on together. In a line without a `takt`, of any `capacity`, and Buffers and Inspections behind the first.
 * 
 * @minItems 2
 */
stations: [ComponentId, ComponentId, ...(ComponentId)[]]
/**
 * A duration: a number and one of the units d, h, min, s, ms, with at most one space; exact to the nanosecond.
 */
takt?: string
type: "Line"
}) | (({
cycle_time: {
[k: string]: unknown
}
[k: string]: unknown
} | {
cycle_time_by_variant: {
[k: string]: unknown
}
[k: string]: unknown
}) & {
/**
 * From 1 to 65535 parts.
 */
capacity?: string
/**
 * A duration (a constant), or a distribution named by `dist` with named parameters.
 */
cycle_time?: (string | {
dist: "exponential"
mean: Duration
} | {
dist: "normal"
mean: Duration
sd: Duration
} | {
dist: "lognormal"
mean: Duration
sigma: number
} | {
dist: "uniform"
max: Duration
min: Duration
} | {
dist: "triangular"
max: Duration
min: Duration
mode: Duration
} | {
cv: number
dist: "gamma"
mean: Duration
} | {
dist: "erlang"
k: number
mean: Duration
} | {
dist: "weibull"
scale: Duration
shape: number
})
/**
 * The time one unit of a variant takes, instead of `cycle_time`, from the same stream. Each is a variant some Source declares, and not a constant 0s.
 */
cycle_time_by_variant?: {
/**
 * A duration (a constant), or a distribution named by `dist` with named parameters.
 */
[k: string]: string | {
dist: "exponential"
mean: Duration
} | {
dist: "normal"
mean: Duration
sd: Duration
} | {
dist: "lognormal"
mean: Duration
sigma: number
} | {
dist: "uniform"
max: Duration
min: Duration
} | {
dist: "triangular"
max: Duration
min: Duration
mode: Duration
} | {
cv: number
dist: "gamma"
mean: Duration
} | {
dist: "erlang"
k: number
mean: Duration
} | {
dist: "weibull"
scale: Duration
shape: number
}
}
id: ComponentId
/**
 * A duration: a number and one of the units d, h, min, s, ms, with at most one space; exact to the nanosecond.
 */
ideal_cycle_time?: string
/**
 * The ideal time of one unit of a variant, instead of `ideal_cycle_time`. Each is a variant some Source declares; a variant not listed takes `ideal_cycle_time`, or else its own mean cycle time. Not above the variant's mean cycle time.
 */
ideal_cycle_time_by_variant?: {
/**
 * A duration: a number and one of the units d, h, min, s, ms, with at most one space; exact to the nanosecond.
 */
[k: string]: string
}
/**
 * A duration (a constant), or a distribution named by `dist` with named parameters.
 */
mtbf?: (string | {
dist: "exponential"
mean: Duration
} | {
dist: "normal"
mean: Duration
sd: Duration
} | {
dist: "lognormal"
mean: Duration
sigma: number
} | {
dist: "uniform"
max: Duration
min: Duration
} | {
dist: "triangular"
max: Duration
min: Duration
mode: Duration
} | {
cv: number
dist: "gamma"
mean: Duration
} | {
dist: "erlang"
k: number
mean: Duration
} | {
dist: "weibull"
scale: Duration
shape: number
})
/**
 * A duration (a constant), or a distribution named by `dist` with named parameters.
 */
mttr?: (string | {
dist: "exponential"
mean: Duration
} | {
dist: "normal"
mean: Duration
sd: Duration
} | {
dist: "lognormal"
mean: Duration
sigma: number
} | {
dist: "uniform"
max: Duration
min: Duration
} | {
dist: "triangular"
max: Duration
min: Duration
mode: Duration
} | {
cv: number
dist: "gamma"
mean: Duration
} | {
dist: "erlang"
k: number
mean: Duration
} | {
dist: "weibull"
scale: Duration
shape: number
})
/**
 * Changeover times. The first unit costs none; a unit of another variant takes the `matrix` entry for that change, otherwise `per_variant`, otherwise none. A failure pauses a changeover under way, which resumes with the time it had left once repaired.
 */
setup?: ({
[k: string]: unknown
} & {
/**
 * The changeover time of each listed change of variant. `0s` means the change costs nothing: no timer, no `setup` state.
 * 
 * @minItems 1
 */
matrix?: [{
/**
 * A component id: letters, digits and `_`, starting with a letter or `_`, optionally joined by single `-`.
 */
from: string
time: Distribution
/**
 * A component id: letters, digits and `_`, starting with a letter or `_`, optionally joined by single `-`.
 */
to: string
}, ...({
/**
 * A component id: letters, digits and `_`, starting with a letter or `_`, optionally joined by single `-`.
 */
from: string
time: Distribution
/**
 * A component id: letters, digits and `_`, starting with a letter or `_`, optionally joined by single `-`.
 */
to: string
})[]]
/**
 * A duration (a constant), or a distribution named by `dist` with named parameters.
 */
per_variant?: (string | {
dist: "exponential"
mean: Duration
} | {
dist: "normal"
mean: Duration
sd: Duration
} | {
dist: "lognormal"
mean: Duration
sigma: number
} | {
dist: "uniform"
max: Duration
min: Duration
} | {
dist: "triangular"
max: Duration
min: Duration
mode: Duration
} | {
cv: number
dist: "gamma"
mean: Duration
} | {
dist: "erlang"
k: number
mean: Duration
} | {
dist: "weibull"
scale: Duration
shape: number
})
})
type: "Machine"
}) | {
/**
 * Local dates on which no shift starts: a shift begun the day before runs in full.
 */
holidays?: string[]
id: ComponentId
/**
 * @minItems 1
 */
pattern: [ShiftPatternEntry, ...(ShiftPatternEntry)[]]
type: "ShiftCalendar"
} | {
id: ComponentId
type: "Sink"
} | {
/**
 * From 1 to 65535 parts.
 */
batch?: string
/**
 * A duration (a constant), or a distribution named by `dist` with named parameters.
 */
due_in?: (string | {
dist: "exponential"
mean: Duration
} | {
dist: "normal"
mean: Duration
sd: Duration
} | {
dist: "lognormal"
mean: Duration
sigma: number
} | {
dist: "uniform"
max: Duration
min: Duration
} | {
dist: "triangular"
max: Duration
min: Duration
mode: Duration
} | {
cv: number
dist: "gamma"
mean: Duration
} | {
dist: "erlang"
k: number
mean: Duration
} | {
dist: "weibull"
scale: Duration
shape: number
})
id: ComponentId
/**
 * A duration (a constant), or a distribution named by `dist` with named parameters.
 */
interarrival?: (string | {
dist: "exponential"
mean: Duration
} | {
dist: "normal"
mean: Duration
sd: Duration
} | {
dist: "lognormal"
mean: Duration
sigma: number
} | {
dist: "uniform"
max: Duration
min: Duration
} | {
dist: "triangular"
max: Duration
min: Duration
mode: Duration
} | {
cv: number
dist: "gamma"
mean: Duration
} | {
dist: "erlang"
k: number
mean: Duration
} | {
dist: "weibull"
scale: Duration
shape: number
})
/**
 * A component id: letters, digits and `_`, starting with a letter or `_`, optionally joined by single `-`.
 */
material?: string
/**
 * The priority of its parts in a buffer with the `priority` discipline: higher goes first, default 0.
 */
priority?: number
/**
 * The share of each priority, instead of `priority`, each above 0 %, summing to 100 %. One priority per batch.
 * 
 * @minItems 2
 */
priority_mix?: [{
/**
 * The priority of its parts in a buffer with the `priority` discipline: higher goes first, default 0.
 */
priority: number
share: Ratio
}, {
/**
 * The priority of its parts in a buffer with the `priority` discipline: higher goes first, default 0.
 */
priority: number
share: Ratio
}, ...({
/**
 * The priority of its parts in a buffer with the `priority` discipline: higher goes first, default 0.
 */
priority: number
share: Ratio
})[]]
/**
 * Which order starts next, of those whose release date has come: the earliest release date, or the highest `priority`, then the earliest release date; then the order of the list. An order that has started is given out in full first. Needs `releases: orders`. Default release_date.
 */
release_rule?: ("release_date" | "priority")
/**
 * Take its parts from the section `orders`: exactly as many as are ordered, by release date, then in the order of the list (or by `release_rule`), each order in full before the next and none before its release date. They carry their order's variant, priority and due date, so `interarrival`, `batch`, `sequence`, `priority`, `priority_mix` and `due_in` do not go with it.
 */
releases?: "orders"
/**
 * The order the Source releases its variants in, instead of `variants`: one part per name, `count` parts per run, from the first entry in every replication, starting again after the last. Nothing is drawn: the order is written out, not spread from counts. Not with `batch`; at most 65535 entries and 4294967295 parts in one pass.
 * 
 * @minItems 1
 */
sequence?: [(string | {
/**
 * From 1 to 4294967295 parts.
 */
count: string
/**
 * A component id: letters, digits and `_`, starting with a letter or `_`, optionally joined by single `-`.
 */
variant: string
}), ...((string | {
/**
 * From 1 to 4294967295 parts.
 */
count: string
/**
 * A component id: letters, digits and `_`, starting with a letter or `_`, optionally joined by single `-`.
 */
variant: string
}))[]]
type: "Source"
variants?: ({
[k: string]: Ratio
} | [string, ...(string)[]])
} | {
/**
 * From 1 to 65535 parts.
 */
capacity?: string
/**
 * A duration (a constant), or a distribution named by `dist` with named parameters.
 */
cycle_time: (string | {
dist: "exponential"
mean: Duration
} | {
dist: "normal"
mean: Duration
sd: Duration
} | {
dist: "lognormal"
mean: Duration
sigma: number
} | {
dist: "uniform"
max: Duration
min: Duration
} | {
dist: "triangular"
max: Duration
min: Duration
mode: Duration
} | {
cv: number
dist: "gamma"
mean: Duration
} | {
dist: "erlang"
k: number
mean: Duration
} | {
dist: "weibull"
scale: Duration
shape: number
})
/**
 * The time one unit of a variant takes, instead of `cycle_time`, from the same stream. Each is a variant some Source declares, and not a constant 0s.
 */
cycle_time_by_variant?: {
/**
 * A duration (a constant), or a distribution named by `dist` with named parameters.
 */
[k: string]: string | {
dist: "exponential"
mean: Duration
} | {
dist: "normal"
mean: Duration
sd: Duration
} | {
dist: "lognormal"
mean: Duration
sigma: number
} | {
dist: "uniform"
max: Duration
min: Duration
} | {
dist: "triangular"
max: Duration
min: Duration
mode: Duration
} | {
cv: number
dist: "gamma"
mean: Duration
} | {
dist: "erlang"
k: number
mean: Duration
} | {
dist: "weibull"
scale: Duration
shape: number
}
}
/**
 * What one unit becomes, each material once, at most 65535 parts in all. It may be left out where `takes` is a product: then a unit gives back its parts list.
 * 
 * @minItems 1
 */
gives?: [GivenLine, ...(GivenLine)[]]
id: ComponentId
/**
 * A duration: a number and one of the units d, h, min, s, ms, with at most one space; exact to the nanosecond.
 */
ideal_cycle_time?: string
/**
 * The ideal time of one unit of a variant, instead of `ideal_cycle_time`. Each is a variant some Source declares; a variant not listed takes `ideal_cycle_time`, or else its own mean cycle time. Not above the variant's mean cycle time.
 */
ideal_cycle_time_by_variant?: {
/**
 * A duration: a number and one of the units d, h, min, s, ms, with at most one space; exact to the nanosecond.
 */
[k: string]: string
}
/**
 * A duration (a constant), or a distribution named by `dist` with named parameters.
 */
mtbf?: (string | {
dist: "exponential"
mean: Duration
} | {
dist: "normal"
mean: Duration
sd: Duration
} | {
dist: "lognormal"
mean: Duration
sigma: number
} | {
dist: "uniform"
max: Duration
min: Duration
} | {
dist: "triangular"
max: Duration
min: Duration
mode: Duration
} | {
cv: number
dist: "gamma"
mean: Duration
} | {
dist: "erlang"
k: number
mean: Duration
} | {
dist: "weibull"
scale: Duration
shape: number
})
/**
 * A duration (a constant), or a distribution named by `dist` with named parameters.
 */
mttr?: (string | {
dist: "exponential"
mean: Duration
} | {
dist: "normal"
mean: Duration
sd: Duration
} | {
dist: "lognormal"
mean: Duration
sigma: number
} | {
dist: "uniform"
max: Duration
min: Duration
} | {
dist: "triangular"
max: Duration
min: Duration
mode: Duration
} | {
cv: number
dist: "gamma"
mean: Duration
} | {
dist: "erlang"
k: number
mean: Duration
} | {
dist: "weibull"
scale: Duration
shape: number
})
/**
 * Changeover times. The first unit costs none; a unit of another variant takes the `matrix` entry for that change, otherwise `per_variant`, otherwise none. A failure pauses a changeover under way, which resumes with the time it had left once repaired.
 */
setup?: ({
[k: string]: unknown
} & {
/**
 * The changeover time of each listed change of variant. `0s` means the change costs nothing: no timer, no `setup` state.
 * 
 * @minItems 1
 */
matrix?: [{
/**
 * A component id: letters, digits and `_`, starting with a letter or `_`, optionally joined by single `-`.
 */
from: string
time: Distribution
/**
 * A component id: letters, digits and `_`, starting with a letter or `_`, optionally joined by single `-`.
 */
to: string
}, ...({
/**
 * A component id: letters, digits and `_`, starting with a letter or `_`, optionally joined by single `-`.
 */
from: string
time: Distribution
/**
 * A component id: letters, digits and `_`, starting with a letter or `_`, optionally joined by single `-`.
 */
to: string
})[]]
/**
 * A duration (a constant), or a distribution named by `dist` with named parameters.
 */
per_variant?: (string | {
dist: "exponential"
mean: Duration
} | {
dist: "normal"
mean: Duration
sd: Duration
} | {
dist: "lognormal"
mean: Duration
sigma: number
} | {
dist: "uniform"
max: Duration
min: Duration
} | {
dist: "triangular"
max: Duration
min: Duration
mode: Duration
} | {
cv: number
dist: "gamma"
mean: Duration
} | {
dist: "erlang"
k: number
mean: Duration
} | {
dist: "weibull"
scale: Duration
shape: number
})
})
/**
 * A component id: letters, digits and `_`, starting with a letter or `_`, optionally joined by single `-`.
 */
takes: string
type: "Split"
})
/**
 * A duration: a number and one of the units d, h, min, s, ms, with at most one space; exact to the nanosecond.
 */
export type Duration = string
/**
 * A component id: letters, digits and `_`, starting with a letter or `_`, optionally joined by single `-`.
 */
export type ComponentId = string
/**
 * A duration (a constant), or a distribution named by `dist` with named parameters.
 */
export type Distribution = (string | {
dist: "exponential"
mean: Duration
} | {
dist: "normal"
mean: Duration
sd: Duration
} | {
dist: "lognormal"
mean: Duration
sigma: number
} | {
dist: "uniform"
max: Duration
min: Duration
} | {
dist: "triangular"
max: Duration
min: Duration
mode: Duration
} | {
cv: number
dist: "gamma"
mean: Duration
} | {
dist: "erlang"
k: number
mean: Duration
} | {
dist: "weibull"
scale: Duration
shape: number
})
/**
 * A percentage.
 */
export type Ratio = string
/**
 * A material, and how many pieces of it one unit gives.
 */
export type GivenLine = ({
/**
 * A component id: letters, digits and `_`, starting with a letter or `_`, optionally joined by single `-`.
 */
material: string
/**
 * How many pieces, from 0 to 65535 parts.
 */
qty?: string
/**
 * How many a unit of a variant gives, instead of `qty`. Each is a variant some Source declares.
 */
qty_by_variant?: {
/**
 * How many pieces, from 0 to 65535 parts.
 */
[k: string]: string
}
/**
 * The share of each count, instead of `qty`, each above 0 %, summing to 100 %: a yield drawn for each unit.
 * 
 * @minItems 2
 */
qty_mix?: [{
/**
 * How many pieces, from 0 to 65535 parts.
 */
qty: string
share: Ratio
}, {
/**
 * How many pieces, from 0 to 65535 parts.
 */
qty: string
share: Ratio
}, ...({
/**
 * How many pieces, from 0 to 65535 parts.
 */
qty: string
share: Ratio
})[]]
} & {
/**
 * A component id: letters, digits and `_`, starting with a letter or `_`, optionally joined by single `-`.
 */
material: string
/**
 * How many pieces, from 0 to 65535 parts.
 */
qty?: string
/**
 * How many a unit of a variant gives, instead of `qty`. Each is a variant some Source declares.
 */
qty_by_variant?: {
/**
 * How many pieces, from 0 to 65535 parts.
 */
[k: string]: string
}
/**
 * The share of each count, instead of `qty`, each above 0 %, summing to 100 %: a yield drawn for each unit.
 * 
 * @minItems 2
 */
qty_mix?: [{
/**
 * How many pieces, from 0 to 65535 parts.
 */
qty: string
share: Ratio
}, {
/**
 * How many pieces, from 0 to 65535 parts.
 */
qty: string
share: Ratio
}, ...({
/**
 * How many pieces, from 0 to 65535 parts.
 */
qty: string
share: Ratio
})[]]
})
/**
 * Which waiting unit the station takes next.
 */
export type DispatchRule = ("fifo" | "earliest_due_date" | "shortest_processing_time" | "minimum_setup" | "priority_class")
/**
 * How the model is run: a terminating or a steady-state experiment over `horizon`, a steady-state one with its warm-up rule, with optional relative precision targets per observable, and optionally the calendar instant its simulation time zero stands for (`start`).
 */
export type Experiment = {
horizon: Duration
offset_changes?: OffsetChange[]
precision?: {
[k: string]: Ratio
}
start?: Start
type: ("terminating" | "steady_state")
/**
 * The warm-up a steady-state experiment leaves out of its statistics: a fixed length shorter than the horizon, or `{detect: mser5}`.
 */
warm_up?: (Duration | {
detect: "mser5"
})
}
/**
 * The instant from which local time has the offset written with it: an RFC 3339 date-time with `Z` or `±hh:mm`.
 */
export type OffsetChange = string
/**
 * The calendar instant simulation time zero stands for: an RFC 3339 date-time with `Z` or a UTC offset `±hh:mm`, between 1677 and 2262, such as "2026-03-02T06:00:00+01:00". Not `-00:00`, no leap second. Quote it in YAML.
 */
export type Start = string
/**
 * A chain of at least two components, or an edge from one or several components to one or several components (branch, merge). What may connect to what, loops included, is decided by the catalog's check, not by this schema.
 */
export type FlowEntry = ([ComponentId, ComponentId, ...(ComponentId)[]] | ({
choose?: ChoiceRule
from: EdgeEnd
to: EdgeEnd
/**
 * A boolean expression over the part's attributes. A part takes the first edge whose condition holds, in the order written, and the last edge leaving a component has none. The loader checks its type.
 */
when?: string
} | {
from: EdgeEnd
/**
 * The share of each target, each above 0 %, summing to 100 %. A part takes one target by one draw and waits for it when it is full.
 */
split: {
[k: string]: Ratio
}
/**
 * A boolean expression over the part's attributes. A part takes the first edge whose condition holds, in the order written, and the last edge leaving a component has none. The loader checks its type.
 */
when?: string
}))
/**
 * How a part chooses among the targets of an edge, the list being the preference. Default first_free.
 */
export type ChoiceRule = ("first_free" | "shortest_queue" | "lowest_utilization" | "preferred")
/**
 * A component id, or a list of different ones.
 */
export type EdgeEnd = (ComponentId | [ComponentId, ...(ComponentId)[]])
/**
 * A file whose components, flow and observables come before the model's own; optionally pinned to the SHA-256 of its content.
 */
export type Include = (string | {
/**
 * A path relative to the model file, with `/` separators, in its directory or below, to a .yaml, .yml or .json file.
 */
path: string
sha256?: string
})
/**
 * What the line buys. In a model with `materials` or `products`, every Source names its `material`. An id is unique across both.
 */
export type Materials = Material[]
/**
 * An observable: a call of held, inspected, lead_time, oee, order_completion, order_lateness, order_lead_time, order_on_time, order_on_time_in_full, order_scrapped, order_status, outcome_shares, setup_share, setups, state_shares, stop_share, throughput, utilization, wip on component ids, e.g. `held(<id>)`. The loader checks its arguments and type.
 */
export type Observable = string
/**
 * What is ordered, released by a Source with `releases: orders`: by release date, then in the order of this list. At most 65,535. Needs `experiment.start`, and a terminating experiment.
 */
export type Orders = ([Order, ...(Order)[]] | {
/**
 * A path relative to the model file, with `/` separators, in its directory or below, to a CSV file with commas, whose first line names the columns: `id`, `quantity`, `release` and `due`, and any of `product`, `variant` and `priority`. A whole number in `quantity` counts parts.
 */
from: string
sha256?: string
})
/**
 * Something the line makes: an Assembly names it in `produces`. Its parts list (`bom`) may name another product, which another Assembly makes.
 */
export type Product = ({
bom?: {
[k: string]: unknown
}
[k: string]: unknown
} & {
/**
 * The parts list of one unit, each material once, at most 65535 parts in all. The first line is the main part: the new unit takes over its variant, priority, due date and release time.
 */
bom: BomLine[]
/**
 * The id of a material or a product, of the form of a component id.
 */
id: string
})
/**
 * What the line makes, each with its parts list.
 */
export type Products = Product[]
/**
 * The components that follow a calendar, and what they do when working time ends: `work` where a component does work, `repairs` and `failures` where one can fail.
 */
export type ShiftRule = ({
applies_to?: {
[k: string]: unknown
}
[k: string]: unknown
} & {
applies_to: ComponentId[]
calendar: ComponentId
/**
 * A repair or the up-time clock while the resource is off: `pause` stands it still, `continue` lets it run.
 */
failures?: ("pause" | "continue")
/**
 * A repair or the up-time clock while the resource is off: `pause` stands it still, `continue` lets it run.
 */
repairs?: ("pause" | "continue")
/**
 * A cycle or changeover under way when working time ends: `pause` stops its timer until working time begins again, `finish` runs it to its end.
 */
work?: ("pause" | "finish")
})
/**
 * Which components follow which shift calendar, and what they do when working time ends.
 */
export type Shifts = ShiftRule[]

/**
 * A taktsim model of the standard production catalog: Assembly, Buffer, Inspection, Line, Machine, ShiftCalendar, Sink, Source, Split. Generated from the Rust types; do not edit.
 */
export interface ModelDocument {
components?: Component[]
control?: Control
experiment: Experiment
flow?: FlowEntry[]
/**
 * The format version; quote it.
 */
format: "1.0"
include?: Include[]
materials?: Materials
model: Model
/**
 * Values the result must state, such as `throughput(sink)`; one it cannot state is listed in the result's `unreported`. The functions are in `$defs.Observable`; `experiment.precision` takes the same.
 */
observe?: Observable[]
orders?: Orders
products?: Products
shifts?: Shifts
}
/**
 * One shift of the week: the days it starts on, its local start and end (an end at or before the start is the next day) and its breaks.
 */
export interface ShiftPatternEntry {
breaks?: {
/**
 * A local time of day, 00:00 to 23:59; midnight at a shift's end is "00:00".
 */
from: string
/**
 * A local time of day, 00:00 to 23:59; midnight at a shift's end is "00:00".
 */
to: string
}[]
/**
 * The local days the shift starts on, each once.
 * 
 * @minItems 1
 */
days: [("mon" | "tue" | "wed" | "thu" | "fri" | "sat" | "sun"), ...(("mon" | "tue" | "wed" | "thu" | "fri" | "sat" | "sun"))[]]
/**
 * A local time of day, 00:00 to 23:59; midnight at a shift's end is "00:00".
 */
from: string
/**
 * Planned stops at varying times in this shift, each at most once per occurrence, in the order written.
 * 
 * @minItems 1
 */
planned_stops?: [PlannedStop, ...(PlannedStop)[]]
/**
 * A component id: letters, digits and `_`, starting with a letter or `_`, optionally joined by single `-`.
 */
shift: string
/**
 * A local time of day, 00:00 to 23:59; midnight at a shift's end is "00:00".
 */
to: string
}
/**
 * A planned stop at a varying time: in each occurrence of its shift it happens with `chance`, begins `after` the start of its `window` (uniform over the window when absent; a constant, `uniform` or `triangular`), lasts `duration`, cut at the shift's end, and counts in OEE as `counts_as` says.
 */
export interface PlannedStop {
/**
 * When in its window the stop begins, from the window's start: a constant, or a `uniform` or `triangular` distribution, at most the window's length. Absent, uniform over the whole window.
 */
after?: (Duration | {
dist: "uniform"
max: Duration
min: Duration
} | {
dist: "triangular"
max: Duration
min: Duration
mode: Duration
})
/**
 * The share of the shift's occurrences in which the stop happens, above 0% and at most 100%, written with its unit. Absent, 100%.
 */
chance?: string
/**
 * How the stop counts in OEE: `planned_downtime` (the default), outside planned time like a break, its followers `off`; or `loss`, inside planned time, its followers `stopped`.
 */
counts_as?: ("planned_downtime" | "loss")
duration: Distribution
/**
 * A component id: letters, digits and `_`, starting with a letter or `_`, optionally joined by single `-`.
 */
stop: string
window: {
/**
 * A local time of day, 00:00 to 23:59; midnight at a shift's end is "00:00".
 */
from: string
/**
 * A local time of day, 00:00 to 23:59; midnight at a shift's end is "00:00".
 */
to: string
}
}
/**
 * Control logic: the dispatching rule of each station.
 */
export interface Control {
dispatch?: {
[k: string]: DispatchRule
}
}
/**
 * Something the line buys. A Source names it in `material`.
 */
export interface Material {
/**
 * The id of a material or a product, of the form of a component id.
 */
id: string
/**
 * What it is counted in.
 */
unit: "parts"
}
/**
 * The model's name and defaults.
 */
export interface Model {
name: string
seed?: number
time_unit?: ("d" | "h" | "min" | "s" | "ms")
}
/**
 * How many of what is ordered, from when it may start and when it is due. Exactly that many are released; a scrapped one is not replaced.
 */
export interface Order {
/**
 * The local date by which it is to be complete, `YYYY-MM-DD` for the end of the day or `YYYY-MM-DDTHH:MM`. Not before `release`.
 */
due: string
/**
 * The id of an order: letters, digits and `_`, optionally joined by single `-`. Each once, ignoring case.
 */
id: string
/**
 * Higher goes first: the order where the Source says `release_rule: priority`, and its parts where a station or a buffer goes by priority. Default 0.
 */
priority?: number
/**
 * A component id: letters, digits and `_`, starting with a letter or `_`, optionally joined by single `-`.
 */
product?: string
/**
 * How many are ordered, from 1 to 4294967295 parts: of the `product`, where the model has products.
 */
quantity: string
/**
 * The local date before which none of it is released, `YYYY-MM-DD` for the start of the day or `YYYY-MM-DDTHH:MM`.
 */
release: string
/**
 * A component id: letters, digits and `_`, starting with a letter or `_`, optionally joined by single `-`.
 */
variant?: string
}
/**
 * A material, or another product, and how many of it one unit takes.
 */
export interface BomLine {
/**
 * The id of a material or a product, of the form of a component id.
 */
material: string
/**
 * How many one unit takes, from 1 to 65535 parts. `0 parts` is allowed where another variant takes some, but not for the first material of the list.
 */
qty: string
/**
 * How many a unit of a variant takes, instead of `qty`. Each is a variant some Source declares.
 */
qty_by_variant?: {
/**
 * How many one unit takes, from 1 to 65535 parts. `0 parts` is allowed where another variant takes some, but not for the first material of the list.
 */
[k: string]: string
}
}
