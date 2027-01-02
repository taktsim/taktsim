//! The KPI fold on facts written by hand, with no engine and no domain (ADR-0025 §1,
//! §12). Expected numbers are worked out in comments from the times.

use std::collections::BTreeMap;

use proptest::prelude::*;
use taktsim_stats::{
    Creation, Fact, Ideal, KpiFold, KpiReport, LeadTimes, PlaceSpec, StateRoles, StatsError,
    StopStep, TimeWeightedAccumulator, Window, window_at,
};
use taktsim_units::{SimDuration, SimTime};

const SOURCE: u32 = 0;
const BUFFER: u32 = 1;
const SINK: u32 = 2;

fn t(seconds: u64) -> SimTime {
    SimTime::from_nanos(seconds * 1_000_000_000)
}

fn line() -> [PlaceSpec; 3] {
    [
        PlaceSpec::new(2, Creation::HeldUntilFirstMove, 0),
        PlaceSpec::new(0, Creation::Never, 0),
        PlaceSpec::new(0, Creation::Never, 0),
    ]
}

fn created(seconds: u64, item: u64) -> Fact {
    Fact::Created {
        time: t(seconds),
        item,
        by: SOURCE,
    }
}

fn moved(seconds: u64, item: u64, from: u32, to: u32) -> Fact {
    Fact::Moved {
        time: t(seconds),
        item,
        from,
        to,
    }
}

fn delivered(seconds: u64, item: u64) -> Fact {
    Fact::Delivered {
        time: t(seconds),
        item,
        by: SINK,
    }
}

fn state(seconds: u64, state: u16, in_progress: u32) -> Fact {
    Fact::State {
        time: t(seconds),
        resource: SOURCE,
        state,
        in_progress,
    }
}

#[allow(clippy::unwrap_used)] // Test helper.
fn fold_of(start: u64, facts: &[Fact], end: u64) -> KpiReport {
    let mut fold = KpiFold::new(&line(), t(start));
    for fact in facts {
        fold.push(*fact).unwrap();
    }
    fold.finish(t(end)).unwrap()
}

/// Item 1 is held for 2 s, in the buffer for 3 s, delivered at 5 s. Item 2 is held
/// from 4 s to 6 s and inside at the end.
fn two_items() -> Vec<Fact> {
    vec![
        state(0, 0, 0),
        created(0, 1),
        moved(2, 1, SOURCE, BUFFER),
        state(4, 1, 1),
        created(4, 2),
        moved(5, 1, BUFFER, SINK),
        delivered(5, 1),
        moved(6, 2, SOURCE, BUFFER),
        state(6, 0, 0),
    ]
}

#[test]
fn levels_held_and_wip_by_hand() {
    let report = fold_of(0, &two_items(), 10);
    // Held: item 1 for 0..2 and item 2 for 4..6, so 4 s over 10 s.
    let source = report.place(0).unwrap();
    assert_eq!(source.mean_held(&report), Some(0.4));
    assert_eq!(source.held_end(), 0);
    // The source's level is what it holds.
    assert_eq!(source.mean_level(&report), Some(0.4));
    // In the buffer: item 1 for 2..5 and item 2 for 6..10, so 7 s.
    let buffer = report.place(1).unwrap();
    assert_eq!(buffer.mean_level(&report), Some(0.7));
    assert_eq!(buffer.level_end(), 1);
    // WIP equals the buffer here, since moving to the sink and delivering are one
    // instant.
    assert_eq!(report.mean_wip(), Some(0.7));
    assert_eq!(report.wip_end(), 1);
    assert_eq!(report.items_alive(), 1);
    assert_eq!(report.peak_alive(), 2);
    // Lead time from release (2 s) to delivery (5 s).
    let sink = report.place(2).unwrap();
    assert_eq!(sink.delivered(), 1);
    assert_eq!(sink.lead_times().min().unwrap().as_nanos(), 3_000_000_000);
    assert_eq!(sink.lead_times().mean_secs(), Some(3.0));
    // State 0 for 0..4 and 6..10, state 1 for 4..6; in progress 1 for 2 s.
    assert_eq!(source.state_nanos(), [8_000_000_000_u64, 2_000_000_000_u64]);
    assert_eq!(source.mean_in_progress(&report), Some(0.2));
    assert_eq!(source.state_share(&report, 1), Some(0.2));
}

#[test]
fn nearest_rank_quantiles_are_values_that_occurred() {
    let times = LeadTimes::new(vec![50, 10, 40, 20, 30]);
    // ⌈0.5·5⌉ = 3, so the third value; ⌈0.9·5⌉ = 5.
    assert_eq!(times.percentile(50).unwrap().as_nanos(), 30);
    assert_eq!(times.percentile(90).unwrap().as_nanos(), 50);
    assert_eq!(times.percentile(1).unwrap().as_nanos(), 10);
    assert_eq!(times.min().unwrap().as_nanos(), 10);
    assert_eq!(times.max().unwrap().as_nanos(), 50);
    assert_eq!(LeadTimes::new(vec![]).percentile(50), None);
    assert_eq!(LeadTimes::new(vec![]).mean_secs(), None);
}

/// The window's end comes only with `finish`, so the same fold can end anywhere after
/// its last fact, and its integrals extend by the last level.
#[test]
fn one_pass_needs_no_end() {
    let mut fold = KpiFold::new(&line(), SimTime::START);
    for fact in two_items() {
        fold.push(fact).unwrap();
    }
    let at_ten = fold.clone().finish(t(10)).unwrap();
    let at_twenty = fold.finish(t(20)).unwrap();
    // One item stays inside: 10 s more is one item for 10 s.
    assert_eq!(
        at_twenty.wip_integral() - at_ten.wip_integral(),
        10_000_000_000
    );
    assert_eq!(at_ten.end(), t(10));
    assert_eq!(at_twenty.end(), t(20));
    assert_eq!(at_twenty.span().as_nanos(), 20_000_000_000);
    assert_eq!(at_twenty.start(), SimTime::START);
}

/// An empty window goes through the same path and gives no time-weighted value.
#[test]
fn cut_at_zero_goes_through_the_fold() {
    let report = fold_of(0, &[state(0, 0, 0), created(0, 1)], 0);
    assert_eq!(report.mean_wip(), None);
    let source = report.place(0).unwrap();
    assert_eq!(source.mean_held(&report), None);
    assert_eq!(source.mean_level(&report), None);
    assert_eq!(source.mean_in_progress(&report), None);
    assert_eq!(source.state_share(&report, 0), None);
    // Facts are still counted: this is the document's items_alive.
    assert_eq!(report.items_alive(), 1);
    // Nor does an empty window need a state.
    let none = KpiFold::new(&line(), SimTime::START)
        .finish(SimTime::START)
        .unwrap();
    assert_eq!(none.items_alive(), 0);
}

/// `TimeWeightedAccumulator` needs its window when built, so the fold does not use it
/// (ADR-0025 disagreement 11); on the same signal their means agree.
#[test]
fn fold_mean_agrees_with_time_weighted_accumulator() {
    let report = fold_of(0, &two_items(), 10);
    let mut accumulator = TimeWeightedAccumulator::new(Window::new(t(0), t(10)).unwrap());
    // The system WIP of `two_items`: 1 from 2 s, 0 from 5 s, 1 from 6 s.
    for (seconds, value) in [(0, 0.0), (2, 1.0), (5, 0.0), (6, 1.0)] {
        accumulator.record(t(seconds), value).unwrap();
    }
    let mean = accumulator.finish().unwrap().mean();
    assert!((report.mean_wip().unwrap() - mean).abs() <= 1e-12 * mean);
}

/// A later window over the same facts is what is left of the whole after the part
/// before it, in exact integers.
#[test]
fn fold_from_start_equals_the_cut_window() {
    let facts = two_items();
    let whole = fold_of(0, &facts, 10);
    let split = 3;
    let before: Vec<Fact> = facts
        .iter()
        .copied()
        .filter(|fact| fact_time(fact) < t(split))
        .collect();
    let first = fold_of(0, &before, split);
    let rest = fold_of(split, &facts, 10);
    assert_eq!(
        whole.wip_integral(),
        first.wip_integral() + rest.wip_integral()
    );
    for index in 0..3 {
        let (w, a, b) = (
            whole.place(index).unwrap(),
            first.place(index).unwrap(),
            rest.place(index).unwrap(),
        );
        assert_eq!(w.level_integral(), a.level_integral() + b.level_integral());
        assert_eq!(w.held_integral(), a.held_integral() + b.held_integral());
        assert_eq!(w.delivered(), a.delivered() + b.delivered());
        for state in 0..w.state_nanos().len() {
            assert_eq!(
                w.state_nanos()[state],
                a.state_nanos()[state] + b.state_nanos()[state]
            );
        }
    }
    // Item 1 was released before the window and still has its whole lead time.
    assert_eq!(rest.place(2).unwrap().lead_times().mean_secs(), Some(3.0));
    // From 3 s: item 1 inside until 5 s, item 2 from 6 s to 10 s; 6 s over 7 s.
    assert_eq!(rest.mean_wip(), Some(6.0 / 7.0));
}

fn fact_time(fact: &Fact) -> SimTime {
    match fact {
        Fact::Created { time, .. }
        | Fact::AtStart { time, .. }
        | Fact::Moved { time, .. }
        | Fact::Delivered { time, .. }
        | Fact::Removed { time, .. }
        | Fact::State { time, .. }
        | Fact::Outcome { time, .. }
        | Fact::Consumed { time, .. }
        | Fact::Finished { time, .. }
        | Fact::Assembled { time, .. }
        | Fact::HeldUp { time, .. }
        | Fact::Stop { time, .. }
        | Fact::Person { time, .. }
        | Fact::Change { time, .. } => *time,
        Fact::Class { .. } => SimTime::START,
    }
}

/// ADR-0076 §6: a unit that was there when the run started counts where it is and when it
/// leaves, and has no lead time; nor has what is assembled onto it. By hand, over 10 s:
/// unit 1 is at the buffer from 0 s to 4 s; unit 2 is made at 1 s, leaves the source at
/// 2 s and is delivered at 7 s.
#[test]
fn a_unit_of_the_start_counts_and_has_no_lead_time() {
    let mut fold = KpiFold::new(&four_places()[..3], SimTime::START);
    for fact in [
        Fact::AtStart {
            time: t(0),
            item: 1,
            at: BUFFER,
        },
        Fact::Created {
            time: t(1),
            item: 2,
            by: 0,
        },
        Fact::Moved {
            time: t(2),
            item: 2,
            from: 0,
            to: BUFFER,
        },
        Fact::Moved {
            time: t(4),
            item: 1,
            from: BUFFER,
            to: 2,
        },
        Fact::Delivered {
            time: t(4),
            item: 1,
            by: 2,
        },
        Fact::Moved {
            time: t(7),
            item: 2,
            from: BUFFER,
            to: 2,
        },
        Fact::Delivered {
            time: t(7),
            item: 2,
            by: 2,
        },
    ] {
        fold.push(fact).unwrap();
    }
    let report = fold.finish(t(10)).unwrap();
    assert_eq!(report.place(1).unwrap().created(), 0);
    let sink = report.place(2).unwrap();
    assert_eq!(sink.delivered(), 2);
    assert_eq!(sink.lead_times().len(), 1);
    assert_eq!(sink.lead_times().mean_secs(), Some(5.0));
    // Unit 1 for 4 s and unit 2 from 2 s to 7 s.
    assert_eq!(report.mean_wip(), Some(0.9));
}

/// Nobody can be there twice, and nobody can be at a place the line does not have.
#[test]
fn a_unit_of_the_start_is_refused_twice_and_nowhere() {
    let there = |item, at| Fact::AtStart {
        time: t(0),
        item,
        at,
    };
    let mut fold = KpiFold::new(&line(), SimTime::START);
    fold.push(there(1, BUFFER)).unwrap();
    assert!(matches!(
        fold.push(there(1, BUFFER)),
        Err(StatsError::ItemAlreadyAlive { item: 1, .. })
    ));
    let mut fold = KpiFold::new(&line(), SimTime::START);
    assert!(fold.push(there(1, 99)).is_err());
}

#[test]
fn created_by_a_never_type_is_conservation() {
    let mut fold = KpiFold::new(&line(), SimTime::START);
    let refused = fold.push(Fact::Created {
        time: t(1),
        item: 1,
        by: BUFFER,
    });
    assert_eq!(
        refused,
        Err(StatsError::CreatedAtNoCreator {
            item: 1,
            by: BUFFER,
            time: t(1)
        })
    );
    let message = refused.unwrap_err().to_string();
    assert!(message.contains("conservation"), "{message}");
    assert!(message.contains("example:"), "{message}");
}

/// Two people in three states: 0 busy, 1 free, 2 off.
fn two_people() -> PlaceSpec {
    PlaceSpec {
        people: Some(2),
        ..PlaceSpec::new(3, Creation::Never, 0)
    }
}

fn person(seconds: u64, person: u16, state: u16) -> Fact {
    Fact::Person {
        time: t(seconds),
        resource: 0,
        person,
        state,
    }
}

/// The first is busy from 2 s to 6 s, the second from 4 s on, and the first goes at 8 s.
fn their_day() -> [Fact; 6] {
    [
        person(0, 0, 1),
        person(0, 1, 1),
        person(2, 0, 0),
        person(4, 1, 0),
        person(6, 0, 1),
        person(8, 0, 2),
    ]
}

#[test]
fn a_group_shares_the_time_of_all_its_people() {
    let shares = |from: u64| {
        let mut fold = KpiFold::new(&[two_people()], t(from));
        for fact in their_day() {
            fold.push(fact).unwrap();
        }
        let report = fold.finish(t(10)).unwrap();
        let group = report.place(0).unwrap();
        [0, 1, 2].map(|state| group.state_share(&report, state).unwrap())
    };
    // Of 20 s of two people: busy 4 + 6, free 2 + 2 and 4, off 2.
    assert_eq!(shares(0), [10.0 / 20.0, 8.0 / 20.0, 2.0 / 20.0]);
    // From 5 s on, 10 s of two people: busy 1 + 5, free 2, off 2.
    assert_eq!(shares(5), [6.0 / 10.0, 2.0 / 10.0, 2.0 / 10.0]);
}

#[test]
fn a_person_or_a_state_that_the_group_does_not_have_is_refused() {
    let mut fold = KpiFold::new(&[two_people()], SimTime::START);
    let refused = fold.push(person(1, 2, 0)).unwrap_err();
    assert_eq!(
        refused,
        StatsError::UnknownPerson {
            place: 0,
            person: 2,
            people: 2
        }
    );
    assert!(refused.to_string().contains('2'), "{refused}");
    assert_eq!(
        fold.push(person(1, 0, 3)),
        Err(StatsError::UnknownState {
            place: 0,
            state: 3,
            states: 3
        })
    );
}

/// An Assembly at place 1 (material is dimension 0, variant dimension 1): a frame,
/// material 0, released at 2 s, and a bolt, material 1, released at 3 s, become a
/// vehicle, material 2, at 6 s; it is delivered at 10 s.
fn one_vehicle() -> Vec<Fact> {
    let mut facts = vec![state(0, 0, 0)];
    for (item, released) in [(1, 2), (2, 3)] {
        facts.push(Fact::Created {
            time: t(1),
            item,
            by: SOURCE,
        });
        let class = u16::from(item != 1);
        facts.push(Fact::Class {
            item,
            dimension: 0,
            class,
        });
        facts.push(Fact::Class {
            item,
            dimension: 1,
            class: 5 + class,
        });
        facts.push(Fact::Moved {
            time: t(released),
            item,
            from: SOURCE,
            to: BUFFER,
        });
    }
    facts.sort_by_key(|fact| matches!(fact, Fact::Moved { .. }));
    facts.extend([
        Fact::Created {
            time: t(6),
            item: 3,
            by: ASSEMBLY,
        },
        Fact::Assembled {
            time: t(6),
            item: 3,
            main: 1,
            dimension: 0,
            class: 2,
        },
        Fact::Consumed {
            time: t(6),
            item: 1,
            by: BUFFER,
        },
        Fact::Consumed {
            time: t(6),
            item: 2,
            by: BUFFER,
        },
        Fact::Moved {
            time: t(6),
            item: 3,
            from: ASSEMBLY,
            to: SINK,
        },
        Fact::Delivered {
            time: t(10),
            item: 3,
            by: SINK,
        },
    ]);
    facts
}

const ASSEMBLY: u32 = 3;

#[test]
fn a_product_takes_over_from_its_main_part() {
    let mut places = line().to_vec();
    places.push(PlaceSpec::new(0, Creation::InSystem, 0));
    for (start, wip, frames) in [(0, [0.4, 0.3, 0.4], 0.4), (5, [0.2, 0.2, 0.8], 0.2)] {
        let mut fold = KpiFold::new(&places, t(start)).by_class(0);
        for fact in one_vehicle() {
            fold.push(fact).unwrap();
        }
        let report = fold.finish(t(10)).unwrap();
        for (class, expected) in [0, 1, 2].into_iter().zip(wip) {
            assert_eq!(report.mean_wip_of(class), Some(expected), "{start} {class}");
        }
        let buffer = report.place(BUFFER as usize).unwrap();
        assert_eq!(buffer.mean_level_of(&report, 0), Some(frames));
        // Consumed counts the whole run, before the window too.
        assert_eq!(
            buffer.consumed_by_class(),
            &BTreeMap::from([(0, 1), (1, 1)])
        );
        let sink = report.place(SINK as usize).unwrap();
        // In the system since the frame was released, and of the frame's variant.
        assert_eq!(sink.lead_times().mean_secs(), Some(8.0));
        assert_eq!(
            sink.delivered_by_class(),
            &BTreeMap::from([((0, 2), 1), ((1, 5), 1)])
        );
    }
}

#[test]
fn a_product_needs_a_living_main_part() {
    for (item, main) in [(1, 7), (7, 1)] {
        let places = [PlaceSpec::new(0, Creation::InSystem, 0)];
        let mut fold = KpiFold::new(&places, SimTime::START);
        fold.push(Fact::Created {
            time: t(1),
            item: 1,
            by: 0,
        })
        .unwrap();
        let refused = fold.push(Fact::Assembled {
            time: t(1),
            item,
            main,
            dimension: 0,
            class: 0,
        });
        assert!(
            matches!(refused, Err(StatsError::ItemNotAlive { item: 7, .. })),
            "{refused:?}"
        );
    }
}

#[test]
fn created_in_system_is_wip_at_once() {
    let places = [PlaceSpec::new(0, Creation::InSystem, 0)];
    let mut fold = KpiFold::new(&places, SimTime::START);
    fold.push(Fact::Created {
        time: t(0),
        item: 1,
        by: 0,
    })
    .unwrap();
    fold.push(Fact::Delivered {
        time: t(4),
        item: 1,
        by: 0,
    })
    .unwrap();
    let report = fold.finish(t(10)).unwrap();
    assert_eq!(report.mean_wip(), Some(0.4));
    let place = report.place(0).unwrap();
    assert_eq!(place.mean_held(&report), Some(0.0));
    assert_eq!(place.lead_times().mean_secs(), Some(4.0));
}

#[test]
fn disposed_before_release_touches_no_wip() {
    let facts = [
        state(0, 0, 0),
        created(1, 1),
        Fact::Removed {
            time: t(3),
            item: 1,
            by: SOURCE,
        },
    ];
    let report = fold_of(0, &facts, 10);
    assert_eq!(report.mean_wip(), Some(0.0));
    assert_eq!(report.wip_end(), 0);
    let source = report.place(0).unwrap();
    assert_eq!(source.mean_held(&report), Some(0.2));
    assert_eq!(source.removed(), 1);
    assert!(source.lead_times().is_empty());
    assert_eq!(report.items_alive(), 0);

    // Delivered before release: counted as delivered, with no lead time.
    let facts = [
        state(0, 0, 0),
        created(1, 1),
        Fact::Delivered {
            time: t(3),
            item: 1,
            by: SOURCE,
        },
    ];
    let report = fold_of(0, &facts, 10);
    let source = report.place(0).unwrap();
    assert_eq!(source.delivered(), 1);
    assert!(source.lead_times().is_empty());
    assert_eq!(report.mean_wip(), Some(0.0));
}

#[test]
fn what_breaks_conservation_or_time_is_refused() {
    let mut fold = KpiFold::new(&line(), SimTime::START);
    fold.push(created(1, 1)).unwrap();
    assert_eq!(
        fold.push(created(1, 1)),
        Err(StatsError::ItemAlreadyAlive {
            item: 1,
            by: SOURCE,
            time: t(1)
        })
    );
    let mut fold = KpiFold::new(&line(), SimTime::START);
    assert!(matches!(
        fold.push(moved(1, 9, SOURCE, BUFFER)),
        Err(StatsError::ItemNotAlive { item: 9, .. })
    ));
    assert!(matches!(
        fold.push(delivered(1, 9)),
        Err(StatsError::ItemNotAlive { item: 9, .. })
    ));
    assert!(matches!(
        fold.push(Fact::Class {
            item: 9,
            dimension: 0,
            class: 0
        }),
        Err(StatsError::ItemNotAlive { item: 9, .. })
    ));
    fold.push(created(2, 1)).unwrap();
    assert!(matches!(
        fold.push(moved(2, 1, BUFFER, SINK)),
        Err(StatsError::ItemElsewhere {
            item: 1,
            stated: BUFFER,
            found: SOURCE,
            ..
        })
    ));
    assert!(matches!(
        fold.push(delivered(2, 1)),
        Err(StatsError::ItemElsewhere { .. })
    ));
    assert!(matches!(
        fold.push(moved(2, 2, SOURCE, 9)),
        Err(StatsError::ItemNotAlive { .. })
    ));
    let mut fold = KpiFold::new(&line(), SimTime::START);
    fold.push(created(2, 1)).unwrap();
    assert!(matches!(
        fold.push(moved(2, 1, SOURCE, 9)),
        Err(StatsError::UnknownPlace {
            place: 9,
            places: 3
        })
    ));
    assert!(matches!(
        fold.push(created(1, 2)),
        Err(StatsError::TimesOutOfOrder { .. })
    ));
    let mut fold = KpiFold::new(&line(), SimTime::START);
    assert!(matches!(
        fold.push(Fact::Created {
            time: t(0),
            item: 1,
            by: 7
        }),
        Err(StatsError::UnknownPlace { place: 7, .. })
    ));
    assert_eq!(
        fold.push(state(0, 5, 0)),
        Err(StatsError::UnknownState {
            place: SOURCE,
            state: 5,
            states: 2
        })
    );
}

#[test]
fn an_end_before_the_start_or_the_last_fact_is_refused() {
    let fold = KpiFold::new(&line(), t(5));
    assert!(matches!(
        fold.finish(t(4)),
        Err(StatsError::EmptyWindow { .. })
    ));
    let mut fold = KpiFold::new(&line(), SimTime::START);
    fold.push(state(6, 0, 0)).unwrap();
    assert!(matches!(
        fold.finish(t(4)),
        Err(StatsError::TimesOutOfOrder { .. })
    ));
}

/// A place that declares states and has none at the start of the window would break
/// "state nanoseconds sum to the window", so it is refused, not reported short.
#[test]
fn a_state_must_be_known_at_the_start_of_the_window() {
    let mut fold = KpiFold::new(&line(), SimTime::START);
    fold.push(state(3, 0, 0)).unwrap();
    assert!(matches!(
        fold.finish(t(10)),
        Err(StatsError::NoValueAtStart { .. })
    ));
    let fold = KpiFold::new(&line(), SimTime::START);
    assert!(matches!(
        fold.finish(t(10)),
        Err(StatsError::NoValueAtStart { first: None, .. })
    ));
    // Stated before a later window starts: known at its start.
    let mut fold = KpiFold::new(&line(), t(5));
    fold.push(state(3, 1, 0)).unwrap();
    let report = fold.finish(t(10)).unwrap();
    assert_eq!(
        report.place(0).unwrap().state_nanos(),
        [0_u64, 5_000_000_000_u64]
    );
}

#[test]
fn classes_follow_the_item_and_the_last_one_counts() {
    let places = line();
    let mut fold = KpiFold::new(&places, SimTime::START);
    fold.push(state(0, 0, 0)).unwrap();
    fold.push(created(0, 1)).unwrap();
    for (dimension, class) in [(0, 3), (1, 4), (0, 5)] {
        fold.push(Fact::Class {
            item: 1,
            dimension,
            class,
        })
        .unwrap();
    }
    fold.push(moved(1, 1, SOURCE, SINK)).unwrap();
    fold.push(delivered(1, 1)).unwrap();
    let report = fold.finish(t(2)).unwrap();
    let classes = report.place(2).unwrap().delivered_by_class();
    assert_eq!(classes.get(&(0, 5)), Some(&1));
    assert_eq!(classes.get(&(1, 4)), Some(&1));
    assert_eq!(classes.get(&(0, 3)), None);
}

/// One plan for a random run on a line of four places: for each item, when it is
/// created and how long it stays at each stop.
#[derive(Debug, Clone)]
struct ItemPlan {
    created: u64,
    stays: [u64; 3],
    class: u16,
    second: u16,
    disposed: bool,
}

fn item_plan() -> impl Strategy<Value = ItemPlan> {
    (
        0_u64..1_000,
        [0_u64..100, 0_u64..100, 0_u64..100],
        0_u16..3,
        0_u16..2,
        prop::bool::weighted(0.9),
    )
        .prop_map(|(created, stays, class, second, disposed)| ItemPlan {
            created,
            stays,
            class,
            second,
            disposed,
        })
}

/// The facts of these plans, in time order. Item `i` goes source, 1, 2, sink, and
/// is delivered there, or stays alive if not `disposed`.
#[allow(clippy::unwrap_used)] // Test helper.
fn facts_of(plans: &[ItemPlan]) -> (Vec<(u64, u8, Fact)>, u64) {
    let mut facts = Vec::new();
    let mut last = 0;
    for (index, plan) in plans.iter().enumerate() {
        let item = index as u64;
        let mut time = plan.created;
        facts.push((
            time,
            0,
            Fact::Created {
                time: t(time),
                item,
                by: 0,
            },
        ));
        facts.push((
            time,
            0,
            Fact::Class {
                item,
                dimension: 0,
                class: plan.class,
            },
        ));
        facts.push((
            time,
            0,
            Fact::Class {
                item,
                dimension: 1,
                class: plan.second,
            },
        ));
        for (stop, stay) in plan.stays.iter().enumerate() {
            time += stay;
            let from = u32::try_from(stop).unwrap();
            facts.push((
                time,
                1,
                Fact::Moved {
                    time: t(time),
                    item,
                    from,
                    to: from + 1,
                },
            ));
        }
        if plan.disposed {
            facts.push((
                time,
                2,
                Fact::Delivered {
                    time: t(time),
                    item,
                    by: 3,
                },
            ));
        }
        last = last.max(time);
    }
    // In time order; at one instant an item's own facts stay in their order.
    facts.sort_by_key(|(time, order, fact)| (*time, item_of(fact), *order));
    (facts, last)
}

fn item_of(fact: &Fact) -> u64 {
    match fact {
        Fact::Created { item, .. }
        | Fact::AtStart { item, .. }
        | Fact::Moved { item, .. }
        | Fact::Delivered { item, .. }
        | Fact::Removed { item, .. }
        | Fact::Outcome { item, .. }
        | Fact::Consumed { item, .. }
        | Fact::Finished { item, .. }
        | Fact::Assembled { item, .. }
        | Fact::Class { item, .. } => *item,
        Fact::State { .. }
        | Fact::Change { .. }
        | Fact::HeldUp { .. }
        | Fact::Stop { .. }
        | Fact::Person { .. } => 0,
    }
}

fn four_places() -> [PlaceSpec; 4] {
    [
        PlaceSpec::new(0, Creation::HeldUntilFirstMove, 0),
        PlaceSpec::new(0, Creation::Never, 0),
        PlaceSpec::new(0, Creation::Never, 0),
        PlaceSpec::new(0, Creation::Never, 0),
    ]
}

proptest! {
    /// At every fact, Σ levels = created − disposed; at the end, Σ levels = items
    /// alive = wip_end + Σ held_end.
    #[test]
    fn levels_conserve_items(plans in prop::collection::vec(item_plan(), 0..40)) {
        let (facts, last) = facts_of(&plans);
        let places = four_places();
        let mut fold = KpiFold::new(&places, SimTime::START);
        let (mut created, mut disposed) = (0_u64, 0_u64);
        for (_, _, fact) in &facts {
            match fact {
                Fact::Created { .. } | Fact::AtStart { .. } => created += 1,
                Fact::Delivered { .. } | Fact::Removed { .. } | Fact::Consumed { .. } => {
                    disposed += 1;
                }
                Fact::Moved { .. }
                | Fact::State { .. }
                | Fact::Outcome { .. }
                | Fact::Finished { .. }
                | Fact::Assembled { .. }
                | Fact::Change { .. }
                | Fact::HeldUp { .. }
                | Fact::Stop { .. }
                | Fact::Person { .. }
                | Fact::Class { .. } => {}
            }
            fold.push(*fact).unwrap();
            let report = fold.clone().finish(t(last + 1)).unwrap();
            let levels: u64 = report.places().iter().map(taktsim_stats::PlaceKpis::level_end).sum();
            let held: u64 = report.places().iter().map(taktsim_stats::PlaceKpis::held_end).sum();
            prop_assert_eq!(levels, created - disposed);
            prop_assert_eq!(report.items_alive(), levels);
            prop_assert_eq!(report.wip_end() + held, levels);
        }
    }

    /// The levels per class add up to the level they are of, at each place and in the
    /// system, over any window; and asking for them changes no other number.
    #[test]
    fn class_levels_add_up(
        plans in prop::collection::vec(item_plan(), 0..40),
        start in 0_u64..600,
        dimension in 0_u16..2,
    ) {
        let (facts, last) = facts_of(&plans);
        let places = four_places();
        let mut plain = KpiFold::new(&places, t(start));
        let mut fold = KpiFold::new(&places, t(start)).by_class(dimension);
        for (_, _, fact) in &facts {
            plain.push(*fact).unwrap();
            fold.push(*fact).unwrap();
        }
        let end = t(last.max(start) + 1);
        let (plain, report) = (plain.finish(end).unwrap(), fold.finish(end).unwrap());
        prop_assert_eq!(plain.wip_integral(), report.wip_integral());
        let close = |sum: f64, whole: f64| (sum - whole).abs() <= 1e-9 * whole.max(1.0);
        let wip = (0..3).map(|class| report.mean_wip_of(class).unwrap()).sum();
        prop_assert!(close(wip, report.mean_wip().unwrap()));
        for (place, same) in report.places().iter().zip(plain.places()) {
            let level = (0..3).map(|class| place.mean_level_of(&report, class).unwrap()).sum();
            prop_assert!(close(level, place.mean_level(&report).unwrap()));
            prop_assert_eq!(place.level_integral(), same.level_integral());
            prop_assert_eq!(place.delivered_by_class(), same.delivered_by_class());
        }
    }

    /// State nanoseconds sum to the window, in any window, with any changes.
    #[test]
    fn state_nanoseconds_sum_to_the_window(
        changes in prop::collection::vec((0_u64..50, 0_u16..4, 0_u32..3), 1..40),
        start in 0_u64..10,
        extra in 1_u64..20,
    ) {
        let places = [PlaceSpec::new(4, Creation::Never, 0)];
        let mut fold = KpiFold::new(&places, t(start));
        let mut time = 0;
        fold.push(Fact::State { time: t(0), resource: 0, state: 0, in_progress: 0 }).unwrap();
        for (gap, state, in_progress) in &changes {
            time += gap;
            fold.push(Fact::State { time: t(time), resource: 0, state: *state, in_progress: *in_progress }).unwrap();
        }
        let end = time.max(start) + extra;
        let report = fold.finish(t(end)).unwrap();
        let total: u64 = report.place(0).unwrap().state_nanos().iter().sum();
        prop_assert_eq!(total, report.span().as_nanos());
    }

    /// Delivered by class sums to delivered in each dimension.
    #[test]
    fn classes_sum_to_the_total_per_dimension(plans in prop::collection::vec(item_plan(), 0..40)) {
        let (facts, last) = facts_of(&plans);
        let places = four_places();
        let mut fold = KpiFold::new(&places, SimTime::START);
        for (_, _, fact) in &facts {
            fold.push(*fact).unwrap();
        }
        let report = fold.finish(t(last + 1)).unwrap();
        let sink = report.place(3).unwrap();
        for dimension in 0..2 {
            let sum: u64 = sink
                .delivered_by_class()
                .iter()
                .filter(|((d, _), _)| *d == dimension)
                .map(|(_, n)| *n)
                .sum();
            prop_assert_eq!(sum, sink.delivered());
        }
    }

    /// Little's law, finite form, exact in integers: when every released item is
    /// delivered by the end, the integral of WIP is the sum of the lead times.
    #[test]
    fn wip_integral_equals_lead_times(plans in prop::collection::vec(item_plan(), 0..40)) {
        let drained: Vec<ItemPlan> = plans
            .into_iter()
            .map(|plan| ItemPlan { disposed: true, ..plan })
            .collect();
        let (facts, last) = facts_of(&drained);
        let places = four_places();
        let mut fold = KpiFold::new(&places, SimTime::START);
        for (_, _, fact) in &facts {
            fold.push(*fact).unwrap();
        }
        let report = fold.finish(t(last + 1)).unwrap();
        prop_assert_eq!(report.wip_end(), 0);
        let sink = report.place(3).unwrap();
        prop_assert_eq!(report.wip_integral(), sink.lead_times().sum_nanos());
    }

    /// The WIP series of ADR-0026 §3: its intervals add up to the WIP integral of a
    /// window from zero to the last complete boundary, exactly, and asking for it
    /// changes no other number of the report, whatever the window's start.
    #[test]
    fn wip_series_adds_up_to_the_wip_integral(
        plans in prop::collection::vec(item_plan(), 0..40),
        interval in 1_u64..200,
        start in 0_u64..300,
    ) {
        let (facts, last) = facts_of(&plans);
        let places = four_places();
        let interval = SimDuration::from_nanos(interval * 1_000_000_000);
        let end = t(last + 1).max(t(start));
        let mut sampled = KpiFold::new(&places, t(start)).sample_wip(interval).unwrap();
        let mut plain = KpiFold::new(&places, t(start));
        let mut from_zero = KpiFold::new(&places, SimTime::START);
        for (_, _, fact) in &facts {
            sampled.push(*fact).unwrap();
            plain.push(*fact).unwrap();
            from_zero.push(*fact).unwrap();
        }
        let sampled = sampled.finish(end).unwrap();
        let series = sampled.wip_series().unwrap().clone();
        let plain = plain.finish(end).unwrap();
        prop_assert_eq!(sampled.places(), plain.places());
        prop_assert_eq!(sampled.wip_integral(), plain.wip_integral());
        prop_assert_eq!(sampled.wip_end(), plain.wip_end());
        let complete = series.len() as u64;
        prop_assert_eq!(complete, end.as_nanos() / interval.as_nanos());
        let boundary = SimTime::from_nanos(complete * interval.as_nanos());
        let whole = from_zero.finish(boundary.max(t(last))).unwrap();
        if boundary >= t(last) {
            let sum: u128 = series.integrals().iter().sum();
            prop_assert_eq!(sum, whole.wip_integral());
        }
    }
}

/// `Fact::Outcome` counts by position, only in the window, and a position past what the
/// place declares is refused, as an outcome about an item elsewhere is (ADR-0035 §8).
///
/// A Source, an inspection with three outcomes, a Sink; window from 5 s.
/// | t | fact | counted |
/// | --- | --- | --- |
/// | 1 | item 1 created, moved to the inspection at 2 | |
/// | 3 | outcome 1 (rework) for item 1 | no: before the window |
/// | 6 | outcome 1 for item 1 | rework 1 |
/// | 7 | outcome 0 (passed) for item 1, which moves on and is delivered | passed 1 |
/// | 8 | item 2 created, moved to the inspection at 9 | |
/// | 10 | outcome 2 (scrap) for item 2, removed there | scrap 1 |
#[test]
fn outcome_facts_count_by_position() {
    const INSPECTION: u32 = 1;
    let places = [
        PlaceSpec::new(0, Creation::InSystem, 0),
        PlaceSpec::new(0, Creation::Never, 3),
        PlaceSpec::new(0, Creation::Never, 0),
    ];
    let outcome = |seconds, item, outcome| Fact::Outcome {
        time: t(seconds),
        item,
        resource: INSPECTION,
        outcome,
    };
    let mut fold = KpiFold::new(&places, t(5));
    for fact in [
        created(1, 1),
        moved(2, 1, SOURCE, INSPECTION),
        outcome(3, 1, 1),
        outcome(6, 1, 1),
        outcome(7, 1, 0),
        moved(7, 1, INSPECTION, SINK),
        delivered(7, 1),
        created(8, 2),
        moved(9, 2, SOURCE, INSPECTION),
    ] {
        fold.push(fact).unwrap();
    }
    // A position past the three declared, and an outcome where the item is not.
    let mut refused = fold.clone();
    assert_eq!(
        refused.push(outcome(10, 2, 3)),
        Err(StatsError::UnknownOutcome {
            place: INSPECTION,
            outcome: 3,
            outcomes: 3
        })
    );
    assert!(matches!(
        refused.push(Fact::Outcome {
            time: t(10),
            item: 2,
            resource: SINK,
            outcome: 0
        }),
        Err(StatsError::ItemElsewhere { .. })
    ));
    assert!(matches!(
        refused.push(outcome(10, 1, 0)),
        Err(StatsError::ItemNotAlive { .. })
    ));
    fold.push(outcome(10, 2, 2)).unwrap();
    fold.push(Fact::Removed {
        time: t(10),
        item: 2,
        by: INSPECTION,
    })
    .unwrap();
    let report = fold.finish(t(12)).unwrap();
    assert_eq!(
        report.place(INSPECTION as usize).unwrap().outcomes(),
        [1, 1, 1]
    );
    assert_eq!(
        report.place(SOURCE as usize).unwrap().outcomes(),
        [0_u64; 0]
    );
}

/// Cut points into sorted windows `[from, to)`, each with time in it, some apart and
/// some touching.
fn windows_of(cuts: &[(u64, bool)]) -> Vec<(SimTime, SimTime)> {
    let mut points: Vec<(u64, bool)> = cuts.to_vec();
    points.sort_unstable();
    points.dedup_by_key(|(at, _)| *at);
    let mut windows = Vec::new();
    let mut previous: Option<u64> = None;
    for (at, touch) in points {
        if let Some(from) = previous {
            windows.push((t(from), t(at)));
            // The next window starts where this one ends, or after a gap.
            previous = touch.then_some(at);
        } else {
            previous = Some(at);
        }
    }
    windows
}

/// A place with states, beside the four of `four_places`.
fn five_places() -> [PlaceSpec; 5] {
    let [a, b, c, d] = four_places();
    [a, b, c, d, PlaceSpec::new(3, Creation::Never, 0)]
}

proptest! {
    /// ADR-0037 §8: each window of `with_windows` reports what a fold with its start,
    /// given the facts before its end and finished there, reports; the run's own
    /// report does not change; and a window cut by the end ends there.
    #[test]
    fn each_window_is_the_fold_of_its_own_window(
        plans in prop::collection::vec(item_plan(), 0..30),
        changes in prop::collection::vec((0_u64..1_400, 0_u16..3), 0..20),
        cuts in prop::collection::vec((0_u64..1_500, any::<bool>()), 0..8),
        start in 0_u64..200,
    ) {
        let (mut facts, last) = facts_of(&plans);
        facts.push((0, 0, Fact::State { time: t(0), resource: 4, state: 0, in_progress: 0 }));
        for (at, state) in &changes {
            facts.push((*at, 3, Fact::State { time: t(*at), resource: 4, state: *state, in_progress: 0 }));
        }
        facts.sort_by_key(|(time, order, fact)| (*time, item_of(fact), *order));
        let end = last.max(1_400) + 1;
        let windows: Vec<(SimTime, SimTime)> = windows_of(&cuts)
            .into_iter()
            .filter(|(from, _)| *from >= t(start))
            .collect();
        let places = five_places();
        let mut plain = KpiFold::new(&places, t(start));
        let mut windowed = KpiFold::new(&places, t(start)).with_windows(&windows).unwrap();
        for (_, _, fact) in &facts {
            plain.push(*fact).unwrap();
            windowed.push(*fact).unwrap();
        }
        let report = windowed.finish(t(end)).unwrap();
        let plain = plain.finish(t(end)).unwrap();
        prop_assert_eq!(report.places(), plain.places());
        prop_assert_eq!(report.wip_integral(), plain.wip_integral());
        prop_assert_eq!(report.windows().len(), windows.len());
        for (got, (from, to)) in report.windows().iter().zip(&windows) {
            // A window past the end is empty there.
            let mut alone = KpiFold::new(&places, (*from).min(t(end)));
            for (time, _, fact) in &facts {
                if t(*time) < *to {
                    alone.push(*fact).unwrap();
                }
            }
            let want = alone.finish((*to).min(t(end))).unwrap();
            prop_assert_eq!((got.start(), got.end()), (want.start(), want.end()));
            prop_assert_eq!(got.places(), want.places());
            prop_assert_eq!(got.wip_integral(), want.wip_integral());
            prop_assert_eq!(got.wip_end(), want.wip_end());
            prop_assert_eq!(got.items_alive(), want.items_alive());
            prop_assert!(got.windows().is_empty());
        }
    }

    /// ADR-0037 §8: with `with_ends_of`, what those places finish counts in the window that
    /// `window_at` gives, in one at most, and nothing else changes: not the time in a window,
    /// not the other places, and not the whole run.
    #[test]
    fn what_is_finished_at_a_bound_counts_in_the_window_before(
        plans in prop::collection::vec(item_plan(), 0..30),
        cuts in prop::collection::vec((0_u64..1_500, any::<bool>()), 0..8),
        at_a_fact in prop::collection::vec((any::<prop::sample::Index>(), any::<bool>()), 0..6),
        ends_of in prop::collection::btree_set(0_u32..4, 0..4),
        makes_at_end in any::<bool>(),
    ) {
        let (mut facts, last) = facts_of(&plans);
        facts.sort_by_key(|(time, order, fact)| (*time, item_of(fact), *order));
        // Cuts at the times of facts, so that ties are common.
        let mut cuts = cuts;
        if !facts.is_empty() {
            cuts.extend(at_a_fact.iter().map(|(i, touch)| (i.get(&facts).0, *touch)));
        }
        let windows = windows_of(&cuts);
        let places = four_places().map(|place| PlaceSpec { makes_at_end, ..place });
        let ends: Vec<u32> = ends_of.iter().copied().collect();
        let folded = |ends: &[u32]| {
            let mut fold = KpiFold::new(&places, t(0))
                .with_windows(&windows)
                .unwrap()
                .with_ends_of(ends);
            for (_, _, fact) in &facts {
                fold.push(*fact).unwrap();
            }
            fold.finish(t(last.max(1_500) + 1)).unwrap()
        };
        let (plain, with_ends) = (folded(&[]), folded(&ends));
        prop_assert_eq!(plain.places(), with_ends.places());
        prop_assert_eq!(with_ends.windows().len(), windows.len());
        for (i, (before, after)) in plain.windows().iter().zip(with_ends.windows()).enumerate() {
            prop_assert_eq!(before.wip_integral(), after.wip_integral());
            for (index, (was, is)) in before.places().iter().zip(after.places()).enumerate() {
                let index = u32::try_from(index).unwrap();
                let counted = |finishes: bool, by: fn(&Fact) -> Option<u32>| {
                    let finished = finishes && ends_of.contains(&index);
                    let here = facts.iter().filter(|(time, _, fact)| {
                        by(fact) == Some(index)
                            && window_at(&windows, t(*time), finished) == Some(i)
                    });
                    u64::try_from(here.count()).unwrap()
                };
                let created = counted(makes_at_end, |fact| {
                    if let Fact::Created { by, .. } = fact { Some(*by) } else { None }
                });
                let delivered = counted(true, |fact| {
                    if let Fact::Delivered { by, .. } = fact { Some(*by) } else { None }
                });
                let removed = counted(true, |fact| {
                    if let Fact::Removed { by, .. } = fact { Some(*by) } else { None }
                });
                prop_assert_eq!(is.created(), created);
                prop_assert_eq!(is.delivered(), delivered);
                prop_assert_eq!(is.removed(), removed);
                prop_assert_eq!(u64::try_from(is.lead_times().len()).unwrap(), delivered);
                prop_assert_eq!(is.level_integral(), was.level_integral());
            }
        }
    }
}

/// Two windows with a gap between them, 0 to 10 s and 20 to 30 s, and one that touches the
/// second, 30 to 40 s. An inspection ends a cycle, decides and scraps at 10 s: all of it is
/// the first window's, and the unit is gone from it. A machine's cycle ends at 10 s, and one,
/// held over the gap, at 20 s: both are the first window's, with the verdicts, which come
/// later or never. Its cycle at 30 s is the second one's.
#[test]
fn a_cycle_at_a_bound_counts_in_the_window_before_with_its_verdict() {
    let places = [
        PlaceSpec {
            ideal: Some(Ideal {
                dimension: 0,
                default: 10,
                by_class: Vec::new(),
            }),
            judged_later: true,
            ..PlaceSpec::new(0, Creation::InSystem, 0)
        },
        PlaceSpec {
            decides: true,
            ..PlaceSpec::new(0, Creation::Never, 2)
        },
    ];
    let mut fold = KpiFold::new(&places, t(0))
        .with_windows(&[(t(0), t(10)), (t(20), t(30)), (t(30), t(40))])
        .unwrap()
        .with_ends_of(&[0, 1, 9]);
    let created = |item| Fact::Created {
        time: t(1),
        item,
        by: 0,
    };
    let finished = |time, item, resource| Fact::Finished {
        time: t(time),
        item,
        resource,
    };
    let moved = |time, item| Fact::Moved {
        time: t(time),
        item,
        from: 0,
        to: 1,
    };
    let decided = |time, item, outcome| Fact::Outcome {
        time: t(time),
        item,
        resource: 1,
        outcome,
    };
    let scrapped = Fact::Removed {
        time: t(10),
        item: 1,
        by: 1,
    };
    for fact in [
        created(1),
        created(2),
        created(3),
        created(4),
        moved(5, 1),
        finished(10, 1, 1),
        decided(10, 1, 1),
        scrapped,
        finished(10, 2, 0),
        finished(20, 3, 0),
        moved(25, 2),
        decided(25, 2, 1),
        finished(30, 4, 0),
    ] {
        fold.push(fact).unwrap();
    }
    let report = fold.finish(t(50)).unwrap();
    let of = |window: usize, place: usize| report.windows()[window].place(place).unwrap().clone();
    assert_eq!((of(0, 0).cycles(), of(0, 0).ideal_nanos()), (2, 20));
    // Item 2 was found bad, and item 3 has no verdict by the end.
    assert_eq!((of(0, 0).judged(), of(0, 0).censored()), ((1, 0), (1, 1)));
    assert_eq!((of(0, 1).cycles(), of(0, 1).removed()), (1, 1));
    assert_eq!(of(0, 1).outcomes(), [0, 1]);
    assert_eq!(report.windows()[0].items_alive(), 3);
    assert_eq!(report.windows()[0].wip_end(), 3);
    assert_eq!((of(1, 0).cycles(), of(1, 0).censored()), (1, (1, 1)));
    assert_eq!((of(1, 1).cycles(), of(1, 1).outcomes()), (0, &[0, 1][..]));
    assert_eq!(of(2, 0).cycles(), 0);
}

/// The windows' own rules: each has time in it, they do not overlap, and none starts
/// before the fold's window.
#[test]
fn windows_out_of_order_are_refused() {
    let fold = || KpiFold::new(&[], t(10));
    assert!(matches!(
        fold().with_windows(&[(t(20), t(20))]),
        Err(StatsError::EmptyWindow { .. })
    ));
    assert!(matches!(
        fold().with_windows(&[(t(20), t(30)), (t(25), t(40))]),
        Err(StatsError::TimesOutOfOrder { index: 1, .. })
    ));
    assert!(matches!(
        fold().with_windows(&[(t(5), t(30))]),
        Err(StatsError::TimesOutOfOrder { index: 0, .. })
    ));
    // Touching windows, and a window past the end, which is empty there.
    let report = fold()
        .with_windows(&[(t(10), t(20)), (t(20), t(30)), (t(50), t(60))])
        .unwrap()
        .finish(t(40))
        .unwrap();
    let ends: Vec<(SimTime, SimTime)> = report
        .windows()
        .iter()
        .map(|w| (w.start(), w.end()))
        .collect();
    assert_eq!(ends, [(t(10), t(20)), (t(20), t(30)), (t(40), t(40))]);
}

/// Place 0 is held up by 1 from 2 to 6 s and by 2 from 4 to 9 s, and off from 10 to 20 s
/// of 20 s: 7 s of 10 planned, of which 4 and 5 by each. From 5 s on, which begins amid
/// both, 4 of 5, 1 and 4; the same as a window of its own.
#[test]
fn held_up_time_is_counted_once_in_the_total_and_for_each_member() {
    let places = [
        PlaceSpec {
            roles: StateRoles {
                off: Some(1),
                ..StateRoles::NONE
            },
            ..PlaceSpec::new(2, Creation::Never, 0)
        },
        PlaceSpec::new(0, Creation::Never, 0),
        PlaceSpec::new(0, Creation::Never, 0),
    ];
    let held_up = |seconds, by, begins| Fact::HeldUp {
        time: t(seconds),
        resource: 0,
        by,
        begins,
    };
    let facts = [
        state(0, 0, 0),
        held_up(2, 1, true),
        held_up(4, 2, true),
        held_up(6, 1, false),
        held_up(9, 2, false),
        state(10, 1, 0),
    ];
    let shares = |report: &KpiReport| {
        let place = report.place(0).unwrap();
        [None, Some(1), Some(2)].map(|by| place.held_up_share(report, by).unwrap())
    };
    let fold = |start| {
        let mut fold = KpiFold::new(&places, t(start));
        if start == 0 {
            fold = fold.with_windows(&[(t(5), t(20))]).unwrap();
        }
        for fact in facts {
            fold.push(fact).unwrap();
        }
        fold
    };
    let whole = fold(0).finish(t(20)).unwrap();
    assert_eq!(shares(&whole), [0.7, 0.4, 0.5]);
    assert_eq!(shares(&whole.windows()[0]), [0.8, 0.2, 0.8]);
    assert_eq!(shares(&fold(5).finish(t(20)).unwrap()), [0.8, 0.2, 0.8]);
    // Without planned time there is no share.
    let off = fold(10).finish(t(20)).unwrap();
    assert_eq!(off.place(0).unwrap().held_up_share(&off, None), None);
    // A member that is no place.
    let refused = fold(0).push(held_up(10, 3, true));
    assert!(matches!(
        refused,
        Err(StatsError::UnknownPlace { place: 3, .. })
    ));
}

/// Stops of one kind around the start of the window at 10 s and the bound of two shifts at
/// 20 s: one from 6 to 12 s, one from 15 to 20 s, one from 20 to 23 s.
#[test]
fn a_stop_counts_where_it_begins_and_its_length_where_it_ends() {
    let mut fold = KpiFold::new(&[PlaceSpec::new(0, Creation::Never, 0)], t(10))
        .with_windows(&[(t(10), t(20)), (t(20), t(30))])
        .unwrap()
        .with_ends_of(&[0]);
    for (time, step) in [
        (6, StopStep::Begins),
        (12, StopStep::Ends),
        (15, StopStep::Begins),
        (20, StopStep::Ends),
        (20, StopStep::Begins),
        (23, StopStep::Ends),
    ] {
        fold.push(Fact::Stop {
            time: t(time),
            resource: 0,
            stop: 0,
            step,
        })
        .unwrap();
    }
    let report = fold.finish(t(30)).unwrap();
    let of = |report: &KpiReport| {
        let place = report.place(0).unwrap();
        let stops = &place.stops()[&0];
        let share = place.stop_share(report, Some(0)).unwrap();
        (stops.begun(), stops.lasted().mean_secs(), share)
    };
    // The first began before the window: its length is whole, its time from 10 s on.
    assert_eq!(of(&report), (2, Some(14.0 / 3.0), 0.5));
    // The one that ends at 20 s ends in the first shift.
    assert_eq!(of(&report.windows()[0]), (1, Some(5.5), 0.7));
    assert_eq!(of(&report.windows()[1]), (1, Some(3.0), 0.3));
}
