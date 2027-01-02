// Generated from schemas/model/1.0.json by `npm run types`. Do not edit.

/** A material, or another product, and how many of it one unit takes. */
export type BomLine = {
  /** The id of a material or a product, of the form of a component id. */
  material: string;
  /** How many one unit takes, from 1 to 65535 parts. `0 parts` is allowed where another variant takes some, but not for the first material of the list. */
  qty: Count;
  /** How many a unit of a variant takes, instead of `qty`. Each is a variant some Source declares. */
  qty_by_variant?: {
    [name: string]: Count;
  };
};

/** Who does it: an Operator; several, of which the first that can go goes; or `{people: 2, of: fitters}` for a task that needs more than one person. The time of the task begins when they are there, and until then the station is `unattended`. So leave their way and the wait for them out of that time: a plant's records often have both in it, and they would count twice. Absent: the task needs nobody. */
export type By = ComponentId | [(ComponentId), ...(ComponentId)[]] | {
  of: ComponentId | [(ComponentId), ...(ComponentId)[]];
  /** How many people the task needs, all at once: it starts when the last one is there. */
  people: number;
};

/** How a part chooses among the targets of an edge, the list being the preference. Default first_free. */
export type ChoiceRule = "first_free" | "shortest_queue" | "lowest_utilization" | "preferred";

/** A component: `id`, `type` and the parameters of that type. */
export type Component = {
  /** An Equipment of which each unit gets a piece as its cycle starts here, such as a pallet, and keeps it over the next stations until one `releases` it. Until there is one the station is `unequipped`. A unit that still has one gets no second. At a station that also `uses` another, see there how long it can wait. Needs a `capacity` of 1. Absent: none. */
  attaches?: ComponentId;
  /** From 1 to 65535 parts. */
  capacity?: Count;
  /** Who does the work of `cycle_time` by hand: it goes on only while they are there. With a `load` or `unload`, each step is a task of its own, and in between its people may go to a station that has waited longer; for one visit without a break, put the times of both into `cycle_time`. Needs a `capacity` of 1. Absent: the station works alone. */
  cycle_by?: By;
  /** The time one unit takes, drawn when its cycle starts. A bare duration is a constant. */
  cycle_time: Distribution;
  /** The time one unit of a variant takes, instead of `cycle_time`, from the same stream. Each is a variant some Source declares, and not a constant 0s. */
  cycle_time_by_variant?: {
    [name: string]: Distribution;
  };
  id: ComponentId;
  /** The time one unit takes at the rated speed, a constant duration above zero: ISO 22400's planned run time per item, what performance is measured against. With `load` and `unload` in it, if the station has them. Absent: the mean time. Not above the mean time. */
  ideal_cycle_time?: Duration;
  /** The ideal time of one unit of a variant, instead of `ideal_cycle_time`. Each is a variant some Source declares; a variant not listed takes `ideal_cycle_time`, or else its own mean cycle time. Not above the variant's mean cycle time. */
  ideal_cycle_time_by_variant?: {
    [name: string]: Duration;
  };
  /** People put each unit in before the station works on it, which it then does alone. Needs a `capacity` of 1. Absent: loading takes no time, or is part of the time of the cycle. */
  load?: {
    by: By;
    /** The time it takes for one unit, from when its people are there, drawn when the cycle starts. Not in `cycle_time`: it comes on top. */
    time: Distribution;
  };
  /** The up time from the end of a repair (or time zero) to the next failure, in calendar time: it counts all the time the machine is up, whatever it does, so a failure can strike while it works, waits, is blocked or changes over, and it never counts the time it is down. A bare duration is a constant: the machine fails on a fixed schedule, so name a distribution unless regular failures are meant. Comes with `mttr`. */
  mtbf?: Distribution;
  /** The time a repair takes, drawn at each failure. While down the machine starts nothing, takes nothing in and passes nothing on; each unit in its cycle pauses and, once repaired, resumes with the time it had left, so nothing is lost or restarted. A bare duration is a constant. Comes with `mtbf`. */
  mttr?: Distribution;
  /** The product it makes, an id of `products`: its parts list says what one unit takes. */
  produces: ComponentId;
  /** The Equipment that a unit gives back as its cycle ends here, which a station before this one `attaches`. A unit that is scrapped or taken apart gives back all it has without this. Absent: none. */
  releases?: ComponentId;
  repair_by?: By;
  /** Changeover times. The first unit costs none; a unit of another variant takes the `matrix` entry for that change, otherwise `per_variant`, otherwise none. A failure pauses a changeover under way, which resumes with the time it had left once repaired. */
  setup?: {
    by?: By;
    /** The changeover time of each listed change of variant. `0s` means the change costs nothing: no timer, no `setup` state. */
    matrix?: [({
      /** A variant name, declared by some Source. */
      from: ComponentId;
      time: Distribution;
      /** A variant name, declared by some Source. */
      to: ComponentId;
    }), ...({
      /** A variant name, declared by some Source. */
      from: ComponentId;
      time: Distribution;
      /** A variant name, declared by some Source. */
      to: ComponentId;
    })[]];
    /** The changeover time of any change of variant the `matrix` does not list. */
    per_variant?: Distribution;
  };
  /** The kinds of stop of this station, each with its own name, count and length. Instead of `mtbf` and `mttr`, which are one kind without a name, counted in calendar time. One stop at a time: another that falls due meanwhile follows it. */
  stops?: [(StationStop), ...(StationStop)[]];
  type: "Assembly";
  /** People take each unit out once the station is done with it, and only then is it finished. The station waits for them with the unit in it. Needs a `capacity` of 1. Absent: unloading takes no time, or is part of the time of the cycle. */
  unload?: {
    by: By;
    /** The time it takes for one unit, from when its people are there, drawn when the cycle starts. Not in `cycle_time`: it comes on top. */
    time: Distribution;
  };
  /** An Equipment of which the station needs a piece for each cycle, such as a gripper: from the start of the cycle, with loading and unloading, to its end. Until it has one it is `unequipped`. A finished unit that waits for room keeps none. A station that also `attaches` another starts once both are free at the same time, and while others use either of them that can take very long. Needs a `capacity` of 1. Absent: none. */
  uses?: ComponentId;
} | {
  /** The places of the buffer, at least 1. A buffer of no places is a direct edge. The buffers an on-demand Source reaches through buffers alone hold at most 65535 places together. */
  capacity: Count;
  /** Which part leaves first: first into the buffer, last into it, or highest priority, then first into it. Default fifo. */
  discipline?: "fifo" | "lifo" | "priority";
  id: ComponentId;
  type: "Buffer";
} | {
  /** How many pieces there are, all alike. It is on no edge of `flow`: the stations name it, in `uses`, `attaches` and `releases`. */
  count: number;
  id: ComponentId;
  /** The time from when a piece is given back until a station can have it again: its way back, or being cleaned. Drawn for each time. A bare duration is a constant. Absent: no time. */
  return_time?: Distribution;
  type: "Equipment";
} | {
  /** An Equipment of which each unit gets a piece as its cycle starts here, such as a pallet, and keeps it over the next stations until one `releases` it. Until there is one the station is `unequipped`. A unit that still has one gets no second. At a station that also `uses` another, see there how long it can wait. Needs a `capacity` of 1. Absent: none. */
  attaches?: ComponentId;
  /** From 1 to 65535 parts. */
  capacity?: Count;
  id: ComponentId;
  /** The time one unit takes at the rated speed, a constant duration above zero: ISO 22400's planned run time per item, what performance is measured against. With `load` and `unload` in it, if the station has them. Absent: the mean time. Not above the mean time. */
  ideal_inspection_time?: Duration;
  /** The ideal time of one inspection of a variant, instead of `ideal_inspection_time`. Each is a variant some Source declares; a variant not listed takes `ideal_inspection_time`, or else its own mean inspection time. Not above the variant's mean inspection time. */
  ideal_inspection_time_by_variant?: {
    [name: string]: Duration;
  };
  /** Who does the work of `inspection_time` by hand: it goes on only while they are there. With a `load` or `unload`, each step is a task of its own, and in between its people may go to a station that has waited longer; for one visit without a break, put the times of both into `inspection_time`. Needs a `capacity` of 1. Absent: the station works alone. */
  inspect_by?: By;
  /** The time one inspection takes, per part, drawn when it starts. A bare duration is a constant; not a constant 0s. */
  inspection_time: Distribution;
  /** The time one inspection of a variant takes, instead of `inspection_time`, from the same stream. Each is a variant some Source declares, and not a constant 0s. */
  inspection_time_by_variant?: {
    [name: string]: Distribution;
  };
  /** People put each unit in before the station works on it, which it then does alone. Needs a `capacity` of 1. Absent: loading takes no time, or is part of the time of the cycle. */
  load?: {
    by: By;
    /** The time it takes for one unit, from when its people are there, drawn when the cycle starts. Not in `cycle_time`: it comes on top. */
    time: Distribution;
  };
  /** The most times a part may be sent to rework in its life, by any Inspection: a part sent that often that fails again is scrapped. Absent: no limit. */
  max_reworks?: number;
  /** The up time from the end of a repair (or time zero) to the next failure, in calendar time: it counts all the time the machine is up, whatever it does, so a failure can strike while it works, waits, is blocked or changes over, and it never counts the time it is down. A bare duration is a constant: the machine fails on a fixed schedule, so name a distribution unless regular failures are meant. Comes with `mttr`. */
  mtbf?: Distribution;
  /** The time a repair takes, drawn at each failure. While down the machine starts nothing, takes nothing in and passes nothing on; each unit in its cycle pauses and, once repaired, resumes with the time it had left, so nothing is lost or restarted. A bare duration is a constant. Comes with `mtbf`. */
  mttr?: Distribution;
  /** The Equipment that a unit gives back as its cycle ends here, which a station before this one `attaches`. A unit that is scrapped or taken apart gives back all it has without this. Absent: none. */
  releases?: ComponentId;
  repair_by?: By;
  /** The rates for a part whose last inspection sent it to rework, at whichever Inspection it reaches next. Both keys; `{scrap_rate: 0%, rework_rate: 0%}`: a repaired part always passes. Absent: the first rates apply to every inspection. */
  retest?: {
    /** The chance that an inspection ends so, from 0% to 100%, written with its unit. */
    rework_rate: Ratio;
    /** The chance that an inspection ends so, from 0% to 100%, written with its unit. */
    scrap_rate: Ratio;
  };
  /** The chance that an inspection ends so, from 0% to 100%, written with its unit. */
  rework_rate?: Ratio;
  /** The rework rate of a variant, instead of `rework_rate`, which must be written too: a variant not listed takes it. Each is a variant some Source declares. With the variant's scrap rate at most 100% together. */
  rework_rate_by_variant?: {
    [name: string]: Ratio;
  };
  rework_to?: ComponentId;
  /** The chance that an inspection ends so, from 0% to 100%, written with its unit. */
  scrap_rate?: Ratio;
  /** The scrap rate of a variant, instead of `scrap_rate`, which must be written too: a variant not listed takes it. Each is a variant some Source declares. With the variant's rework rate at most 100% together. */
  scrap_rate_by_variant?: {
    [name: string]: Ratio;
  };
  /** The kinds of stop of this station, each with its own name, count and length. Instead of `mtbf` and `mttr`, which are one kind without a name, counted in calendar time. One stop at a time: another that falls due meanwhile follows it. */
  stops?: [(StationStop), ...(StationStop)[]];
  type: "Inspection";
  /** People take each unit out once the station is done with it, and only then is it finished. The station waits for them with the unit in it. Needs a `capacity` of 1. Absent: unloading takes no time, or is part of the time of the cycle. */
  unload?: {
    by: By;
    /** The time it takes for one unit, from when its people are there, drawn when the cycle starts. Not in `cycle_time`: it comes on top. */
    time: Distribution;
  };
  /** An Equipment of which the station needs a piece for each cycle, such as a gripper: from the start of the cycle, with loading and unloading, to its end. Until it has one it is `unequipped`. A finished unit that waits for room keeps none. A station that also `attaches` another starts once both are free at the same time, and while others use either of them that can take very long. Needs a `capacity` of 1. Absent: none. */
  uses?: ComponentId;
} | {
  id: ComponentId;
  /** A changeover all stations make together. Before the first unit of another variant is worked, the line runs empty; then every Machine and Assembly of it changes over from the same instant, for one time drawn for the line: the `matrix` entry for that change, otherwise `per_variant`, otherwise none. The first unit costs none. The stations have no `setup` of their own. A failure pauses that station's changeover, and work starts when the last is done. */
  setup?: {
    by?: By;
    /** The changeover time of each listed change of variant. `0s` means the change costs nothing: no timer, no `setup` state. */
    matrix?: [({
      /** A variant name, declared by some Source. */
      from: ComponentId;
      time: Distribution;
      /** A variant name, declared by some Source. */
      to: ComponentId;
    }), ...({
      /** A variant name, declared by some Source. */
      from: ComponentId;
      time: Distribution;
      /** A variant name, declared by some Source. */
      to: ComponentId;
    })[]];
    /** The changeover time of any change of variant the `matrix` does not list. */
    per_variant?: Distribution;
  };
  /** Its stations, at least two, in the order of the flow, each with one edge to the next: Machines and Assemblies with room for one unit, which pass their units on together. In a line without a `takt`, of any `capacity`, and Buffers and Inspections behind the first. */
  stations: [(ComponentId), (ComponentId), ...(ComponentId)[]];
  /** The time from one advance of the line to the next, a constant duration above zero. It stands still while a station is down or outside its working time. A station that is not finished when it is over makes the line wait, and the next takt counts from then: lost time is not caught up. */
  takt?: Duration;
  type: "Line";
} | {
  /** An Equipment of which each unit gets a piece as its cycle starts here, such as a pallet, and keeps it over the next stations until one `releases` it. Until there is one the station is `unequipped`. A unit that still has one gets no second. At a station that also `uses` another, see there how long it can wait. Needs a `capacity` of 1. Absent: none. */
  attaches?: ComponentId;
  /** From 1 to 65535 parts. */
  capacity?: Count;
  /** Who does the work of `cycle_time` by hand: it goes on only while they are there. With a `load` or `unload`, each step is a task of its own, and in between its people may go to a station that has waited longer; for one visit without a break, put the times of both into `cycle_time`. Needs a `capacity` of 1. Absent: the station works alone. */
  cycle_by?: By;
  /** The time one unit takes, drawn when its cycle starts. A bare duration is a constant. */
  cycle_time?: Distribution;
  /** The time one unit of a variant takes, instead of `cycle_time`, from the same stream. Each is a variant some Source declares, and not a constant 0s. */
  cycle_time_by_variant?: {
    [name: string]: Distribution;
  };
  id: ComponentId;
  /** The time one unit takes at the rated speed, a constant duration above zero: ISO 22400's planned run time per item, what performance is measured against. With `load` and `unload` in it, if the station has them. Absent: the mean time. Not above the mean time. */
  ideal_cycle_time?: Duration;
  /** The ideal time of one unit of a variant, instead of `ideal_cycle_time`. Each is a variant some Source declares; a variant not listed takes `ideal_cycle_time`, or else its own mean cycle time. Not above the variant's mean cycle time. */
  ideal_cycle_time_by_variant?: {
    [name: string]: Duration;
  };
  /** People put each unit in before the station works on it, which it then does alone. Needs a `capacity` of 1. Absent: loading takes no time, or is part of the time of the cycle. */
  load?: {
    by: By;
    /** The time it takes for one unit, from when its people are there, drawn when the cycle starts. Not in `cycle_time`: it comes on top. */
    time: Distribution;
  };
  /** The up time from the end of a repair (or time zero) to the next failure, in calendar time: it counts all the time the machine is up, whatever it does, so a failure can strike while it works, waits, is blocked or changes over, and it never counts the time it is down. A bare duration is a constant: the machine fails on a fixed schedule, so name a distribution unless regular failures are meant. Comes with `mttr`. */
  mtbf?: Distribution;
  /** The time a repair takes, drawn at each failure. While down the machine starts nothing, takes nothing in and passes nothing on; each unit in its cycle pauses and, once repaired, resumes with the time it had left, so nothing is lost or restarted. A bare duration is a constant. Comes with `mtbf`. */
  mttr?: Distribution;
  /** The Equipment that a unit gives back as its cycle ends here, which a station before this one `attaches`. A unit that is scrapped or taken apart gives back all it has without this. Absent: none. */
  releases?: ComponentId;
  repair_by?: By;
  /** Changeover times. The first unit costs none; a unit of another variant takes the `matrix` entry for that change, otherwise `per_variant`, otherwise none. A failure pauses a changeover under way, which resumes with the time it had left once repaired. */
  setup?: {
    by?: By;
    /** The changeover time of each listed change of variant. `0s` means the change costs nothing: no timer, no `setup` state. */
    matrix?: [({
      /** A variant name, declared by some Source. */
      from: ComponentId;
      time: Distribution;
      /** A variant name, declared by some Source. */
      to: ComponentId;
    }), ...({
      /** A variant name, declared by some Source. */
      from: ComponentId;
      time: Distribution;
      /** A variant name, declared by some Source. */
      to: ComponentId;
    })[]];
    /** The changeover time of any change of variant the `matrix` does not list. */
    per_variant?: Distribution;
  };
  /** The kinds of stop of this station, each with its own name, count and length. Instead of `mtbf` and `mttr`, which are one kind without a name, counted in calendar time. One stop at a time: another that falls due meanwhile follows it. */
  stops?: [(StationStop), ...(StationStop)[]];
  type: "Machine";
  /** People take each unit out once the station is done with it, and only then is it finished. The station waits for them with the unit in it. Needs a `capacity` of 1. Absent: unloading takes no time, or is part of the time of the cycle. */
  unload?: {
    by: By;
    /** The time it takes for one unit, from when its people are there, drawn when the cycle starts. Not in `cycle_time`: it comes on top. */
    time: Distribution;
  };
  /** An Equipment of which the station needs a piece for each cycle, such as a gripper: from the start of the cycle, with loading and unloading, to its end. Until it has one it is `unequipped`. A finished unit that waits for room keeps none. A station that also `attaches` another starts once both are free at the same time, and while others use either of them that can take very long. Needs a `capacity` of 1. Absent: none. */
  uses?: ComponentId;
} | {
  id: ComponentId;
  missing?: Missing;
  /** How many people the group has. Each does one task at a time, and any of them can do what the group does. A group is on no edge of `flow`: the tasks name it, in `by`, `cycle_by`, `inspect_by` and `repair_by`. */
  people: number;
  type: "Operator";
  /** The time one of them takes to the station of the next task, drawn for each way, also from one task to the next. The task begins as they arrive. A bare duration is a constant. Absent: no time. */
  walking_time?: Distribution;
} | {
  /** Local dates on which no shift starts: a shift begun the day before runs in full. */
  holidays?: (string)[];
  id: ComponentId;
  pattern: [(ShiftPatternEntry), ...(ShiftPatternEntry)[]];
  type: "ShiftCalendar";
} | {
  id: ComponentId;
  type: "Sink";
} | {
  /** From 1 to 65535 parts. */
  batch?: Count;
  /** The due date of its parts, from creation. Needs `interarrival`: an on-demand part is created when it is accepted, so a rule would rank it by a date it does not yet have. Absent, or a date past the end of the clock (about 584 years): no due date. */
  due_in?: Distribution;
  id: ComponentId;
  /** The time between batches, counted from the last part of the batch leaving. Absent: the Source makes a part whenever the next component takes one. A bare duration is a constant. */
  interarrival?: Distribution;
  /** What its parts are: an id of `materials` or `products`. Required in a model with one of these sections, refused without. */
  material?: ComponentId;
  /** The priority of its parts in a buffer with the `priority` discipline: higher goes first, default 0. */
  priority?: number;
  /** The share of each priority, instead of `priority`, each above 0 %, summing to 100 %. One priority per batch. */
  priority_mix?: [({
    /** The priority of its parts in a buffer with the `priority` discipline: higher goes first, default 0. */
    priority: number;
    share: Ratio;
  }), ({
    /** The priority of its parts in a buffer with the `priority` discipline: higher goes first, default 0. */
    priority: number;
    share: Ratio;
  }), ...({
    /** The priority of its parts in a buffer with the `priority` discipline: higher goes first, default 0. */
    priority: number;
    share: Ratio;
  })[]];
  /** Which order starts next, of those whose release date has come: the earliest release date, or the highest `priority`, then the earliest release date; then the order of the list. An order that has started is given out in full first. Needs `releases: orders`. Default release_date. */
  release_rule?: "release_date" | "priority";
  /** Take its parts from the section `orders`: exactly as many as are ordered, by release date, then in the order of the list (or by `release_rule`), each order in full before the next and none before its release date. They carry their order's variant, priority and due date, so `interarrival`, `batch`, `sequence`, `priority`, `priority_mix` and `due_in` do not go with it. */
  releases?: "orders";
  /** The order the Source releases its variants in, instead of `variants`: one part per name, `count` parts per run, from the first entry in every replication, starting again after the last. Nothing is drawn: the order is written out, not spread from counts. Not with `batch`; at most 65535 entries and 4294967295 parts in one pass. */
  sequence?: [(ComponentId | {
    /** From 1 to 4294967295 parts. */
    count: Count;
    /** One part of this variant. */
    variant: ComponentId;
  }), ...(ComponentId | {
    /** From 1 to 4294967295 parts. */
    count: Count;
    /** One part of this variant. */
    variant: ComponentId;
  })[]];
  type: "Source";
  variants?: {
    [name: string]: Ratio;
  } | [(ComponentId), ...(ComponentId)[]];
} | {
  /** An Equipment of which each unit gets a piece as its cycle starts here, such as a pallet, and keeps it over the next stations until one `releases` it. Until there is one the station is `unequipped`. A unit that still has one gets no second. At a station that also `uses` another, see there how long it can wait. Needs a `capacity` of 1. Absent: none. */
  attaches?: ComponentId;
  /** From 1 to 65535 parts. */
  capacity?: Count;
  /** Who does the work of `cycle_time` by hand: it goes on only while they are there. With a `load` or `unload`, each step is a task of its own, and in between its people may go to a station that has waited longer; for one visit without a break, put the times of both into `cycle_time`. Needs a `capacity` of 1. Absent: the station works alone. */
  cycle_by?: By;
  /** The time one unit takes, drawn when its cycle starts. A bare duration is a constant. */
  cycle_time: Distribution;
  /** The time one unit of a variant takes, instead of `cycle_time`, from the same stream. Each is a variant some Source declares, and not a constant 0s. */
  cycle_time_by_variant?: {
    [name: string]: Distribution;
  };
  /** What one unit becomes, each material once, at most 65535 parts in all. It may be left out where `takes` is a product: then a unit gives back its parts list. */
  gives?: [(GivenLine), ...(GivenLine)[]];
  id: ComponentId;
  /** The time one unit takes at the rated speed, a constant duration above zero: ISO 22400's planned run time per item, what performance is measured against. With `load` and `unload` in it, if the station has them. Absent: the mean time. Not above the mean time. */
  ideal_cycle_time?: Duration;
  /** The ideal time of one unit of a variant, instead of `ideal_cycle_time`. Each is a variant some Source declares; a variant not listed takes `ideal_cycle_time`, or else its own mean cycle time. Not above the variant's mean cycle time. */
  ideal_cycle_time_by_variant?: {
    [name: string]: Duration;
  };
  /** People put each unit in before the station works on it, which it then does alone. Needs a `capacity` of 1. Absent: loading takes no time, or is part of the time of the cycle. */
  load?: {
    by: By;
    /** The time it takes for one unit, from when its people are there, drawn when the cycle starts. Not in `cycle_time`: it comes on top. */
    time: Distribution;
  };
  /** The up time from the end of a repair (or time zero) to the next failure, in calendar time: it counts all the time the machine is up, whatever it does, so a failure can strike while it works, waits, is blocked or changes over, and it never counts the time it is down. A bare duration is a constant: the machine fails on a fixed schedule, so name a distribution unless regular failures are meant. Comes with `mttr`. */
  mtbf?: Distribution;
  /** The time a repair takes, drawn at each failure. While down the machine starts nothing, takes nothing in and passes nothing on; each unit in its cycle pauses and, once repaired, resumes with the time it had left, so nothing is lost or restarted. A bare duration is a constant. Comes with `mtbf`. */
  mttr?: Distribution;
  /** The Equipment that a unit gives back as its cycle ends here, which a station before this one `attaches`. A unit that is scrapped or taken apart gives back all it has without this. Absent: none. */
  releases?: ComponentId;
  repair_by?: By;
  /** Changeover times. The first unit costs none; a unit of another variant takes the `matrix` entry for that change, otherwise `per_variant`, otherwise none. A failure pauses a changeover under way, which resumes with the time it had left once repaired. */
  setup?: {
    by?: By;
    /** The changeover time of each listed change of variant. `0s` means the change costs nothing: no timer, no `setup` state. */
    matrix?: [({
      /** A variant name, declared by some Source. */
      from: ComponentId;
      time: Distribution;
      /** A variant name, declared by some Source. */
      to: ComponentId;
    }), ...({
      /** A variant name, declared by some Source. */
      from: ComponentId;
      time: Distribution;
      /** A variant name, declared by some Source. */
      to: ComponentId;
    })[]];
    /** The changeover time of any change of variant the `matrix` does not list. */
    per_variant?: Distribution;
  };
  /** The kinds of stop of this station, each with its own name, count and length. Instead of `mtbf` and `mttr`, which are one kind without a name, counted in calendar time. One stop at a time: another that falls due meanwhile follows it. */
  stops?: [(StationStop), ...(StationStop)[]];
  /** The one material it takes, an id of `materials` or `products`: every edge to it brings this and nothing else. */
  takes: ComponentId;
  type: "Split";
  /** People take each unit out once the station is done with it, and only then is it finished. The station waits for them with the unit in it. Needs a `capacity` of 1. Absent: unloading takes no time, or is part of the time of the cycle. */
  unload?: {
    by: By;
    /** The time it takes for one unit, from when its people are there, drawn when the cycle starts. Not in `cycle_time`: it comes on top. */
    time: Distribution;
  };
  /** An Equipment of which the station needs a piece for each cycle, such as a gripper: from the start of the cycle, with loading and unloading, to its end. Until it has one it is `unequipped`. A finished unit that waits for room keeps none. A station that also `attaches` another starts once both are free at the same time, and while others use either of them that can take very long. Needs a `capacity` of 1. Absent: none. */
  uses?: ComponentId;
};

/** A component id: letters, digits and `_`, starting with a letter or `_`, optionally joined by single `-`. */
export type ComponentId = string;

/** Control logic: the dispatching rule of each station. */
export type Control = {
  dispatch?: {
    [name: string]: DispatchRule;
  };
};

/** A whole number of parts. */
export type Count = string;

/** Which waiting unit the station takes next. */
export type DispatchRule = "fifo" | "earliest_due_date" | "shortest_processing_time" | "minimum_setup" | "priority_class";

/** A duration (a constant), or a distribution named by `dist` with named parameters. */
export type Distribution = Duration | {
  dist: "exponential";
  mean: Duration;
} | {
  dist: "normal";
  mean: Duration;
  sd: Duration;
} | {
  dist: "lognormal";
  mean: Duration;
  sigma: number;
} | {
  dist: "uniform";
  max: Duration;
  min: Duration;
} | {
  dist: "triangular";
  max: Duration;
  min: Duration;
  mode: Duration;
} | {
  cv: number;
  dist: "gamma";
  mean: Duration;
} | {
  dist: "erlang";
  k: number;
  mean: Duration;
} | {
  dist: "weibull";
  scale: Duration;
  shape: number;
};

/** A duration: a number and one of the units d, h, min, s, ms, with at most one space; exact to the nanosecond. */
export type Duration = string;

/** A component id, or a list of different ones. */
export type EdgeEnd = ComponentId | [(ComponentId), ...(ComponentId)[]];

/** What is different on one date. With `calendar`: a `shift` begins at another time (`from`), ends at another (`to`) or has other `breaks`; it does not take place (`closed: true`, without `shift` none of that date); or it takes place though the pattern has none that day (`extra: true`). With `group`: so many of its people are `missing`, in the named `shift` or in all that start that day. */
export type Exception = {
  /** All breaks of the shift on that date, inside its hours; `[]` for none. Left out: the usual ones, as far as they lie inside its hours. */
  breaks?: ({
    /** A local time of day, 00:00 to 23:59; midnight at a shift's end is "00:00". */
    from: string;
    /** A local time of day, 00:00 to 23:59; midnight at a shift's end is "00:00". */
    to: string;
  })[];
  /** The ShiftCalendar whose shift is different on that date. */
  calendar?: ComponentId;
  /** The shift does not take place. */
  closed?: true;
  /** The local date. A shift belongs to the date it usually starts on, also where its exception begins after midnight. */
  date: string;
  /** The shift takes place on that date, though its `days` do not name it or it is a holiday. Without `from`, `to` or `breaks` as usual. */
  extra?: true;
  /** When the shift begins on that date. In a shift over midnight, a time before its usual end is on the day after. */
  from?: string;
  /** The Operator some of whose people are missing on that date. */
  group?: ComponentId;
  /** How many people of the group are missing. 0: all of them are there. */
  missing?: number;
  /** The name of the shift. It may be left out with `closed` and with `missing`, which then hold for each shift that starts on that date. */
  shift?: string;
  /** When the shift ends on that date; at or before its start is the day after. */
  to?: string;
};

/** What is different on single dates: shifts with other hours, closed or extra, and people who are missing. It is not part of the system hash, as a new week is not another line. */
export type Exceptions = (Exception)[];

/** How the model is run: a terminating or a steady-state experiment over `horizon`, a steady-state one with its warm-up rule, with optional relative precision targets per observable, and optionally the calendar instant its simulation time zero stands for (`start`). */
export type Experiment = {
  horizon: Duration;
  offset_changes?: (OffsetChange)[];
  precision?: {
    [name: string]: Ratio;
  };
  start?: Start;
  type: "terminating" | "steady_state";
  /** The warm-up a steady-state experiment leaves out of its statistics: a fixed length shorter than the horizon, or `{detect: mser5}`. */
  warm_up?: Duration | {
    detect: "mser5";
  };
};

/** The units that are in the system when the run starts; without it, it starts empty. It is not part of the system hash, as what lies in a line is not another line. */
export type Fill = (Filled)[];

/** Units that are at a Buffer or a station when the run starts. The entries of one place are in the order in which the units came there. */
export type Filled = {
  /** The Buffer, Machine, Assembly, Inspection or Split where the units are. */
  at: ComponentId;
  /** How much working time the cycle of the unit at a station still needs; `0s` if it is finished. Left out: its whole cycle. */
  left?: Duration;
  /** Their material. Needed in a model with `materials` or `products`, and only there; at an Assembly, the product is the unit in its cycle, and a part lies beside it. */
  material?: ComponentId;
  /** Higher goes first, where a station or a buffer goes by priority. Default 0. */
  priority?: number;
  /** How many of them. Default `1 parts`. */
  quantity?: Count;
  /** Their variant. Needed where the Sources give several. */
  variant?: ComponentId;
};

/** A chain of at least two components, or an edge from one or several components to one or several components (branch, merge). What may connect to what, loops included, is decided by the catalog's check, not by this schema. */
export type FlowEntry = [(ComponentId), (ComponentId), ...(ComponentId)[]] | {
  choose?: ChoiceRule;
  from: EdgeEnd;
  to: EdgeEnd;
  /** A boolean expression over the part's attributes. A part takes the first edge whose condition holds, in the order written, and the last edge leaving a component has none. The loader checks its type. */
  when?: string;
} | {
  from: EdgeEnd;
  /** The share of each target, each above 0 %, summing to 100 %. A part takes one target by one draw and waits for it when it is full. */
  split: {
    [name: string]: Ratio;
  };
  /** A boolean expression over the part's attributes. A part takes the first edge whose condition holds, in the order written, and the last edge leaving a component has none. The loader checks its type. */
  when?: string;
};

/** A material, and how many pieces of it one unit gives. */
export type GivenLine = {
  /** What the pieces are: an id of `materials` or `products`, not the one it takes. */
  material: ComponentId;
  /** How many pieces, from 0 to 65535 parts. */
  qty?: Count;
  /** How many a unit of a variant gives, instead of `qty`. Each is a variant some Source declares. */
  qty_by_variant?: {
    [name: string]: Count;
  };
  /** The share of each count, instead of `qty`, each above 0 %, summing to 100 %: a yield drawn for each unit. */
  qty_mix?: [({
    /** How many pieces, from 0 to 65535 parts. */
    qty: Count;
    share: Ratio;
  }), ({
    /** How many pieces, from 0 to 65535 parts. */
    qty: Count;
    share: Ratio;
  }), ...({
    /** How many pieces, from 0 to 65535 parts. */
    qty: Count;
    share: Ratio;
  })[]];
};

/** A file whose components, flow and observables come before the model's own; optionally pinned to the SHA-256 of its content. */
export type Include = string | {
  /** A path relative to the model file, with `/` separators, in its directory or below, to a .yaml, .yml or .json file. */
  path: string;
  sha256?: string;
};

/** A file named in `include:`. */
export type IncludedFile = {
  components?: (Component)[];
  flow?: (FlowEntry)[];
  /** Values the result must state, such as `throughput(sink)`; one it cannot state is listed in the result's `unreported`. The functions are in `$defs.Observable`; `experiment.precision` takes the same. */
  observe?: (Observable)[];
};

/** Something the line buys. A Source names it in `material`. */
export type Material = {
  /** The id of a material or a product, of the form of a component id. */
  id: string;
  /** What it is counted in. */
  unit: "parts";
};

/** What the line buys. In a model with `materials` or `products`, every Source names its `material`. An id is unique across both. */
export type Materials = (Material)[];

/** Who is missing by chance, such as people who are ill: the share of the group's people, or `{share: 6%, shifts: 3}` with how many shifts in a row somebody stays away on average. Drawn for each person as a shift of the group's calendar begins, until the next one begins. An entry of `exceptions` says how many are missing on its date in place of the draw. Absent: nobody. */
export type Missing = Ratio | {
  /** The share of the people who are missing, over many shifts, from 0% to 90%, written with its unit. */
  share: Ratio;
  /** How many shifts in a row somebody who is missing stays away, on average. Absent: each shift is drawn on its own, whoever was missing in the last one. */
  shifts?: number;
};

/** The model's name and defaults. */
export type Model = {
  name: string;
  seed?: number;
  time_unit?: "d" | "h" | "min" | "s" | "ms";
};

/** An observable: a call of held, inspected, lead_time, oee, order_completion, order_lateness, order_lead_time, order_on_time, order_on_time_in_full, order_scrapped, order_status, outcome_shares, setup_share, setups, state_shares, stop_length, stop_share, stops, throughput, utilization, wip on component ids, e.g. `held(<id>)`. The loader checks its arguments and type. */
export type Observable = string;

/** A reference to an observable: a call on component ids, e.g. `throughput(sink)`. The schema only requires the shape of a call; the loader checks that the catalog declares the function, and its arguments and type. */
export type ObservableRef = string;

/** The instant from which local time has the offset written with it: an RFC 3339 date-time with `Z` or `±hh:mm`. */
export type OffsetChange = string;

/** How many of what is ordered, from when it may start and when it is due. Exactly that many are released; a scrapped one is not replaced. */
export type Order = {
  /** The local date by which it is to be complete, `YYYY-MM-DD` for the end of the day or `YYYY-MM-DDTHH:MM`. Not before `release`. */
  due: string;
  /** The id of an order: letters, digits and `_`, optionally joined by single `-`. Each once, ignoring case. */
  id: string;
  /** Higher goes first: the order where the Source says `release_rule: priority`, and its parts where a station or a buffer goes by priority. Default 0. */
  priority?: number;
  /** What is ordered: a product, or a material that a Source with `releases: orders` gives. Needed in a model with `materials` or `products`, and only there. */
  product?: ComponentId;
  /** How many are ordered, from 1 to 4294967295 parts: of the `product`, where the model has products. */
  quantity: Count;
  /** The local date before which none of it is released, `YYYY-MM-DD` for the start of the day or `YYYY-MM-DDTHH:MM`. */
  release: string;
  /** The variant of its parts. Default: the variant `default`. */
  variant?: ComponentId;
};

/** What is ordered, released by a Source with `releases: orders`: by release date, then in the order of this list. At most 65,535. Needs `experiment.start`, and a terminating experiment. */
export type Orders = [(Order), ...(Order)[]] | {
  /** A path relative to the model file, with `/` separators, in its directory or below, to a CSV file with commas, whose first line names the columns: `id`, `quantity`, `release` and `due`, and any of `product`, `variant` and `priority`. A whole number in `quantity` counts parts. */
  from: string;
  sha256?: string;
};

/** A planned stop at a varying time: in each occurrence of its shift it happens with `chance`, begins `after` the start of its `window` (uniform over the window when absent; a constant, `uniform` or `triangular`), lasts `duration`, cut at the shift's end, and counts in OEE as `counts_as` says. */
export type PlannedStop = {
  /** When in its window the stop begins, from the window's start: a constant, or a `uniform` or `triangular` distribution, at most the window's length. Absent, uniform over the whole window. */
  after?: Duration | {
    dist: "uniform";
    max: Duration;
    min: Duration;
  } | {
    dist: "triangular";
    max: Duration;
    min: Duration;
    mode: Duration;
  };
  /** The share of the shift's occurrences in which the stop happens, above 0% and at most 100%, written with its unit. Absent, 100%. */
  chance?: Ratio;
  /** How the stop counts in OEE: `planned_downtime` (the default), outside planned time like a break, its followers `off`; or `loss`, inside planned time, its followers `stopped`. */
  counts_as?: "planned_downtime" | "loss";
  duration: Distribution;
  /** The stop's name, as a component id; once per pattern entry. The same name in two entries is the same stop on other days, and shares its streams. */
  stop: ComponentId;
  window: {
    /** A local time of day, 00:00 to 23:59; midnight at a shift's end is "00:00". */
    from: string;
    /** A local time of day, 00:00 to 23:59; midnight at a shift's end is "00:00". */
    to: string;
  };
};

/** Something the line makes: an Assembly names it in `produces`. Its parts list (`bom`) may name another product, which another Assembly makes. */
export type Product = {
  /** The parts list of one unit, each material once, at most 65535 parts in all. The first line is the main part: the new unit takes over its variant, priority, due date and release time. */
  bom: (BomLine)[];
  /** The id of a material or a product, of the form of a component id. */
  id: string;
};

/** What the line makes, each with its parts list. */
export type Products = (Product)[];

/** A percentage. */
export type Ratio = string;

/** The stops that one station had, of one kind, or of none without `stop`. A station with an entry draws none of its own stops in the whole run: what the entries list are all it had, except a kind with `drawn: true`. */
export type Recorded = {
  /** The Machine, Assembly, Inspection or Split. */
  at: ComponentId;
  /** This kind is drawn as in a model without `recorded`: for stops that the plant never lists, such as those under two minutes. */
  drawn?: true;
  /** The kind, as the station's `stops` names it. Left out: stops of no kind. */
  stop?: ComponentId;
  /** The stops, each as the plant lists it. Empty: the station had none. One outside the run is not played. */
  times?: (RecordedStop)[];
};

export type RecordedStop = {
  /** When the stop began. One in the station's time off is played when that is over. */
  from: Start;
  /** How long the station stood, without its time off and with any wait for people; at most 36500d. */
  lasts: Duration;
};

/** The stops that stations had at stated times, played as they were. It is not part of the system hash, as another day is not another line. Needs `experiment.start`. */
export type RecordedStops = (Recorded)[];

/** One shift of the week: the days it starts on, its local start and end (an end at or before the start is the next day) and its breaks. */
export type ShiftPatternEntry = {
  breaks?: ({
    /** A local time of day, 00:00 to 23:59; midnight at a shift's end is "00:00". */
    from: string;
    /** A local time of day, 00:00 to 23:59; midnight at a shift's end is "00:00". */
    to: string;
  })[];
  /** The local days the shift starts on, each once. */
  days: [("mon" | "tue" | "wed" | "thu" | "fri" | "sat" | "sun"), ...("mon" | "tue" | "wed" | "thu" | "fri" | "sat" | "sun")[]];
  /** A local time of day, 00:00 to 23:59; midnight at a shift's end is "00:00". */
  from: string;
  /** Planned stops at varying times in this shift, each at most once per occurrence, in the order written. */
  planned_stops?: [(PlannedStop), ...(PlannedStop)[]];
  /** The shift's name, as a component id; several entries may share it. */
  shift: ComponentId;
  /** A local time of day, 00:00 to 23:59; midnight at a shift's end is "00:00". */
  to: string;
};

/** The components that follow a calendar, and what they do when working time ends: `work` where a component does work, `repairs` and `failures` where one can fail. */
export type ShiftRule = {
  applies_to: (ComponentId)[];
  calendar: ComponentId;
  /** A repair or the up-time clock while the resource is off: `pause` stands it still, `continue` lets it run. */
  failures?: "pause" | "continue";
  /** A repair or the up-time clock while the resource is off: `pause` stands it still, `continue` lets it run. */
  repairs?: "pause" | "continue";
  /** A cycle or changeover under way when working time ends: `pause` stops its timer until working time begins again, `finish` runs it to its end. */
  work?: "pause" | "finish";
};

/** Which components follow which shift calendar, and what they do when working time ends. */
export type Shifts = (ShiftRule)[];

/** The calendar instant simulation time zero stands for: an RFC 3339 date-time with `Z` or a UTC offset `±hh:mm`, between 1677 and 2262, such as "2026-03-02T06:00:00+01:00". Not `-00:00`, no leap second. Quote it in YAML. */
export type Start = string;

/** A kind of stop of one station: after `every`, counted from the end of its last stop, the station stops for `duration`. The units inside pause and then go on with the time they had left. A stop that falls due during another follows it; of several due at one instant, the one written first goes first. */
export type StationStop = {
  by?: By;
  /** How long each stop of this kind lasts, drawn as it begins. A bare duration is a constant; not a constant 0s. */
  duration: Distribution;
  every: StopEvery;
  /** Whether the stop is planned, as a tool change is: the station is then `stopped` and not `down`. Absent: no, it is a breakdown. Both cost availability. */
  planned?: boolean;
  /** The name of this kind of stop, as a component id; once per station. Results, comparisons and the viewer call it by this name. */
  stop: ComponentId;
};

/** What counts towards the next stop, exactly one of three: `calendar_time` passes always, whatever the station does; `running_time` only while a unit is in its cycle; `cycles` counts the cycles that ended. */
export type StopEvery = {
  /** The time from the end of one stop of this kind (or time zero) to the next. A bare duration is a constant; not a constant 0s. */
  calendar_time?: Distribution;
  /** The cycles the station ends from one stop of this kind (or time zero) to the next, over all its work places. The part of the last cycle may leave and the next one may be put in before the stop begins. */
  cycles?: number;
  /** The time from the end of one stop of this kind (or time zero) to the next. A bare duration is a constant; not a constant 0s. */
  running_time?: Distribution;
};

/** A taktsim model of the standard production catalog: Assembly, Buffer, Equipment, Inspection, Line, Machine, Operator, ShiftCalendar, Sink, Source, Split. Generated from the Rust types; do not edit. */
export type ModelDocument = {
  components?: (Component)[];
  control?: Control;
  exceptions?: Exceptions;
  experiment: Experiment;
  fill?: Fill;
  flow?: (FlowEntry)[];
  /** The format version; quote it. */
  format: "1.0";
  include?: (Include)[];
  materials?: Materials;
  model: Model;
  /** Values the result must state, such as `throughput(sink)`; one it cannot state is listed in the result's `unreported`. The functions are in `$defs.Observable`; `experiment.precision` takes the same. */
  observe?: (Observable)[];
  orders?: Orders;
  products?: Products;
  recorded?: RecordedStops;
  shifts?: Shifts;
};
