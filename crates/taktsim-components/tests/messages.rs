//! The messages' priorities and encoding: part of the trace contract
//! (ADR-0022 §8, §9).

use taktsim_components::{
    CalendarState, CalendarStateNote, DispatchCandidate, DispatchDecision, EquipmentMessage,
    FlowMessage, InspectionDecision, ItemAttrs, JointSetup, LineState, MachineState,
    MachineStateNote, MaterialId, OfferedUnit, Outcome, OutcomeBounds, PersonState,
    PersonStateNote, PieceState, PieceStateNote, Quality, QualityState, Rest, RouteCandidate,
    RouteDecision, RouteRule, ShiftRef, SourceState, SourceStateNote, StationReport, StationTask,
    StationUnit, TargetStatus, VariantId,
};
use taktsim_core::{ComponentId, ItemId, Message};
use taktsim_model::DispatchRule;
use taktsim_trace::{
    DecodeError, Decoder, Encoder, Header, ModelHash, SystemHash, TraceMessage, TraceReader,
    TraceWriter, decode_message, encode_message,
};
use taktsim_units::{SimDuration, SimTime};

fn attrs() -> ItemAttrs {
    ItemAttrs::new(VariantId::new(3), 9)
}

/// A part back from its second rework.
#[allow(clippy::unwrap_used)] // Test helper.
fn reworked() -> ItemAttrs {
    let mut attrs = attrs();
    attrs.quality = Quality::new(QualityState::Rework, 2).unwrap();
    attrs
}

/// A retest that drew 0.375 between 0.25 and 0.5: a rework.
#[allow(clippy::unwrap_used)] // Test helper.
fn decision() -> InspectionDecision {
    InspectionDecision {
        item: ItemId::from_raw(12),
        outcome: Outcome::Rework,
        retest: true,
        limited: false,
        reworks: 1,
        bounds: OutcomeBounds::new(0.25, 0.5).unwrap(),
        draw: Some(0.375),
    }
}

/// One of every message, with its priority and tag.
#[allow(clippy::unwrap_used)] // Test helper.
fn every_message() -> Vec<(FlowMessage, u8, u8)> {
    let machine = MachineStateNote {
        state: MachineState::Setup,
        units_in_cycle: 2,
        setup_variant: Some(VariantId::new(4)),
    };
    let source = SourceStateNote {
        state: SourceState::Blocked,
        held: 6,
    };
    vec![
        (FlowMessage::Failure, 0, 0),
        (FlowMessage::Repaired, 1, 1),
        (
            FlowMessage::CycleDone {
                item: ItemId::from_raw(77),
            },
            3,
            2,
        ),
        (FlowMessage::SetupDone, 3, 3),
        (FlowMessage::NextArrival, 4, 4),
        (FlowMessage::Arrive(attrs()), 5, 5),
        (FlowMessage::Accept, 6, 6),
        (FlowMessage::Decline, 7, 7),
        (FlowMessage::Offer, 8, 8),
        (FlowMessage::MachineState(machine), 9, 9),
        (FlowMessage::SourceState(source), 9, 10),
        (
            FlowMessage::VariantName {
                id: VariantId::new(5),
                name: "premium".to_owned(),
            },
            9,
            11,
        ),
        (FlowMessage::Withdraw, 8, 12),
        (FlowMessage::Status(Box::new(status())), 5, 13),
        (FlowMessage::OfferOf(Box::new(offered())), 8, 14),
        (FlowMessage::Return(attrs()), 5, 15),
        (FlowMessage::RouteDecision(Box::new(route())), 9, 16),
        (FlowMessage::DispatchDecision(Box::new(dispatch())), 9, 17),
        (
            FlowMessage::EdgeCondition {
                edge: 3,
                text: "variant == 'a'".to_owned(),
            },
            9,
            18,
        ),
        (FlowMessage::Pick, 9, 19),
        (FlowMessage::Arrive(reworked()), 5, 20),
        (FlowMessage::Return(reworked()), 5, 21),
        (FlowMessage::InspectionDecision(Box::new(decision())), 9, 22),
        (FlowMessage::CalendarTick, 2, 23),
        (FlowMessage::OffBegins, 2, 24),
        (FlowMessage::OffEnds, 2, 25),
        (
            FlowMessage::CalendarState(
                CalendarStateNote::new(
                    CalendarState::Break,
                    Some(ShiftRef {
                        entry: 3,
                        number: 9,
                    }),
                )
                .unwrap(),
            ),
            9,
            26,
        ),
        (
            FlowMessage::ShiftName {
                entry: 3,
                name: "late".to_owned(),
            },
            9,
            27,
        ),
        changeover(),
        (
            FlowMessage::MachineState(MachineStateNote {
                state: MachineState::Off,
                units_in_cycle: 0,
                setup_variant: None,
            }),
            9,
            9,
        ),
        (
            FlowMessage::SourceState(SourceStateNote {
                state: SourceState::Off,
                held: 2,
            }),
            9,
            10,
        ),
    ]
    .into_iter()
    .chain(planned_stops())
    .collect()
}

/// ADR-0041's messages and states, with their priorities and tags.
#[allow(clippy::unwrap_used)] // Test helper.
fn planned_stops() -> Vec<(FlowMessage, u8, u8)> {
    vec![
        (FlowMessage::StopBegins, 2, 29),
        (FlowMessage::StopEnds, 2, 30),
        (
            FlowMessage::PlannedStopEdge {
                entry: 1,
                stop: 2,
                begins: true,
            },
            9,
            31,
        ),
        (
            FlowMessage::PlannedStopName {
                entry: 1,
                stop: 2,
                name: "clean".to_owned(),
            },
            9,
            32,
        ),
        (
            FlowMessage::MachineState(MachineStateNote {
                state: MachineState::Stopped,
                units_in_cycle: 0,
                setup_variant: None,
            }),
            9,
            9,
        ),
        (
            FlowMessage::SourceState(SourceStateNote {
                state: SourceState::Stopped,
                held: 1,
            }),
            9,
            10,
        ),
        (
            FlowMessage::CalendarState(
                CalendarStateNote::new(
                    CalendarState::PlannedStop,
                    Some(ShiftRef {
                        entry: 0,
                        number: 4,
                    }),
                )
                .unwrap(),
            ),
            9,
            26,
        ),
    ]
}

/// Tag 28 (ADR-0039 §7), with its priority.
fn changeover() -> (FlowMessage, u8, u8) {
    let message = FlowMessage::Changeover {
        from: VariantId::new(2),
        to: VariantId::new(5),
    };
    (message, 9, 28)
}

fn status() -> TargetStatus {
    TargetStatus {
        room: true,
        accept_follows: false,
        queue: 7,
        running: 2,
        worked: u128::from(u64::MAX) + 5,
        follows: Some(VariantId::new(4)),
    }
}

fn offered() -> OfferedUnit {
    OfferedUnit {
        item: Some(ItemId::from_raw(9)),
        variant: VariantId::new(1),
        priority: 2,
        due: Some(SimTime::from_nanos(3)),
        since: SimTime::from_nanos(4),
    }
}

fn route() -> RouteDecision {
    RouteDecision {
        rule: RouteRule::ShortestQueue,
        item: ItemId::from_raw(11),
        edge: 1,
        chosen: 1,
        crossed: true,
        detail: 13,
        candidates: vec![
            RouteCandidate {
                id: 2,
                room: Some(false),
                key: 5,
            },
            RouteCandidate {
                id: 3,
                room: Some(true),
                key: 6,
            },
            RouteCandidate {
                id: 4,
                room: None,
                key: 7,
            },
        ],
    }
}

fn dispatch() -> DispatchDecision {
    DispatchDecision {
        rule: DispatchRule::MinimumSetup,
        taker: ComponentId::from_index(5),
        total: 2,
        candidates: vec![
            DispatchCandidate {
                from: ComponentId::from_index(1),
                item: Some(ItemId::from_raw(8)),
                key: 1,
                since: SimTime::from_nanos(2),
            },
            DispatchCandidate {
                from: ComponentId::from_index(2),
                item: None,
                key: 3,
                since: SimTime::from_nanos(4),
            },
        ],
    }
}

#[test]
fn priorities_are_pinned() {
    for (message, priority, _) in every_message() {
        assert_eq!(message.priority(), priority, "{message:?}");
    }
}

#[test]
fn messages_round_trip() {
    assert_eq!(FlowMessage::FORMAT, "taktsim-components/4");
    for (message, _, tag) in every_message() {
        let bytes = encode_message(&message).unwrap();
        assert_eq!(bytes[0], tag, "{message:?}");
        assert_eq!(decode_message::<FlowMessage>(&bytes).unwrap(), message);
    }
    // Without a variant, a machine note round trips too; with a due date, a part.
    let note = FlowMessage::MachineState(MachineStateNote {
        state: MachineState::Idle,
        units_in_cycle: 0,
        setup_variant: None,
    });
    let bytes = encode_message(&note).unwrap();
    assert_eq!(decode_message::<FlowMessage>(&bytes).unwrap(), note);
    let mut due = attrs();
    due.set_due(Some(SimTime::from_nanos(5)));
    let part = FlowMessage::Arrive(due);
    let bytes = encode_message(&part).unwrap();
    assert_eq!(decode_message::<FlowMessage>(&bytes).unwrap(), part);
    // The other values of what the new messages can hold.
    let round = |message: FlowMessage| {
        let bytes = encode_message(&message).unwrap();
        assert_eq!(decode_message::<FlowMessage>(&bytes).unwrap(), message);
    };
    for (room, accept_follows) in [(false, false), (false, true), (true, true)] {
        round(FlowMessage::Status(Box::new(TargetStatus {
            room,
            accept_follows,
            follows: None,
            ..status()
        })));
    }
    round(FlowMessage::OfferOf(Box::new(OfferedUnit {
        item: None,
        due: None,
        ..offered()
    })));
    for rule in [
        RouteRule::When,
        RouteRule::Split,
        RouteRule::FirstFree,
        RouteRule::ShortestQueue,
        RouteRule::LowestUtilization,
        RouteRule::Preferred,
    ] {
        assert_eq!(RouteRule::from_code(rule.code()), Some(rule));
        round(FlowMessage::RouteDecision(Box::new(RouteDecision {
            rule,
            crossed: false,
            ..route()
        })));
    }
    for rule in DispatchRule::ALL {
        round(FlowMessage::DispatchDecision(Box::new(DispatchDecision {
            rule,
            ..dispatch()
        })));
    }
}

#[test]
fn the_rule_codes_are_pinned_and_the_upper_half_is_reserved() {
    let codes = [
        RouteRule::When,
        RouteRule::Split,
        RouteRule::FirstFree,
        RouteRule::ShortestQueue,
        RouteRule::LowestUtilization,
        RouteRule::Preferred,
    ]
    .map(RouteRule::code);
    assert_eq!(codes, [0, 1, 2, 3, 4, 5]);
    for code in 6..=255 {
        assert_eq!(RouteRule::from_code(code), None);
    }
    let dispatch_bytes =
        encode_message(&FlowMessage::DispatchDecision(Box::new(DispatchDecision {
            candidates: Vec::new(),
            ..dispatch()
        })))
        .unwrap();
    assert_eq!(dispatch_bytes[1], 3, "minimum_setup");
    let code = |rule| {
        encode_message(&FlowMessage::DispatchDecision(Box::new(DispatchDecision {
            rule,
            candidates: Vec::new(),
            ..dispatch()
        })))
        .unwrap()[1]
    };
    assert_eq!(DispatchRule::ALL.map(code), [0, 1, 2, 3, 4]);
}

#[test]
fn the_layout_of_the_new_messages_is_pinned() {
    // Status: tag, room, queue u64, running u32, worked 2 x u64, has follows, follows u16.
    assert_eq!(
        encode_message(&FlowMessage::Status(Box::new(TargetStatus {
            room: true,
            accept_follows: false,
            queue: 2,
            running: 3,
            worked: (5_u128 << 64) | 4,
            follows: Some(VariantId::new(6)),
        })))
        .unwrap(),
        [
            13, 1, 2, 0, 0, 0, 0, 0, 0, 0, 3, 0, 0, 0, 4, 0, 0, 0, 0, 0, 0, 0, 5, 0, 0, 0, 0, 0, 0,
            0, 1, 6, 0
        ]
    );
    // OfferOf: tag, has item, item u64, variant u16, priority, has due, due u64, since u64.
    assert_eq!(
        encode_message(&FlowMessage::OfferOf(Box::new(offered()))).unwrap(),
        [
            14, 1, 9, 0, 0, 0, 0, 0, 0, 0, 1, 0, 2, 1, 3, 0, 0, 0, 0, 0, 0, 0, 4, 0, 0, 0, 0, 0, 0,
            0
        ]
    );
    // Return: as Arrive.
    assert_eq!(
        encode_message(&FlowMessage::Return(attrs())).unwrap(),
        [15, 3, 0, 9, 0, 0, 0, 0, 0, 0, 0, 0, 0]
    );
    // RouteDecision: rule, item u64, edge u32, chosen u16, crossed, detail u64, count
    // u16, then id u32, room, key u64.
    let record = RouteDecision {
        candidates: vec![RouteCandidate {
            id: 2,
            room: None,
            key: 5,
        }],
        ..route()
    };
    assert_eq!(
        encode_message(&FlowMessage::RouteDecision(Box::new(record))).unwrap(),
        [
            16, 3, 11, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 1, 0, 1, 13, 0, 0, 0, 0, 0, 0, 0, 1, 0, 2,
            0, 0, 0, 2, 5, 0, 0, 0, 0, 0, 0, 0
        ]
    );
    // DispatchDecision: rule, taker u32, total u64, count u16, then from u32, has item,
    // item u64, key u64, since u64.
    let record = DispatchDecision {
        candidates: vec![dispatch().candidates[0]],
        ..dispatch()
    };
    assert_eq!(
        encode_message(&FlowMessage::DispatchDecision(Box::new(record))).unwrap(),
        [
            17, 3, 5, 0, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 1, 0, 1, 0, 0, 0, 1, 8, 0, 0, 0, 0, 0, 0, 0,
            1, 0, 0, 0, 0, 0, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0
        ]
    );
    // EdgeCondition: tag, edge u32, text.
    assert_eq!(
        encode_message(&FlowMessage::EdgeCondition {
            edge: 1,
            text: "a".to_owned()
        })
        .unwrap(),
        [18, 1, 0, 0, 0, 1, 0, b'a']
    );
    // Pick: the tag alone.
    assert_eq!(encode_message(&FlowMessage::Pick).unwrap(), [19]);
}

#[test]
fn a_model_without_rules_moves_no_larger_message_than_it_did() {
    // A `VariantId` and a `String`: the largest message of `taktsim-components/1`.
    assert_eq!(
        std::mem::size_of::<FlowMessage>(),
        std::mem::size_of::<(u16, String)>()
    );
}

#[test]
fn the_byte_layout_is_pinned() {
    // Arrive: tag, variant u16, priority u8, has due u8, due u64.
    assert_eq!(
        encode_message(&FlowMessage::Arrive(attrs())).unwrap(),
        [5, 3, 0, 9, 0, 0, 0, 0, 0, 0, 0, 0, 0]
    );
    // MachineState: tag, state, units u32, has variant, variant u16.
    assert_eq!(
        encode_message(&FlowMessage::MachineState(MachineStateNote {
            state: MachineState::Down,
            units_in_cycle: 1,
            setup_variant: None
        }))
        .unwrap(),
        [9, 4, 1, 0, 0, 0, 0, 0, 0]
    );
    // SourceState: tag, state, held u32.
    assert_eq!(
        encode_message(&FlowMessage::SourceState(SourceStateNote {
            state: SourceState::Blocked,
            held: 2
        }))
        .unwrap(),
        [10, 1, 2, 0, 0, 0]
    );
    // VariantName: tag, id u16, text.
    assert_eq!(
        encode_message(&FlowMessage::VariantName {
            id: VariantId::new(1),
            name: "a".to_owned()
        })
        .unwrap(),
        [11, 1, 0, 1, 0, b'a']
    );
}

#[test]
fn unknown_and_inconsistent_bytes_are_rejected() {
    let reject = |bytes: &[u8], text: &str| {
        let e = decode_message::<FlowMessage>(bytes).unwrap_err();
        assert!(e.to_string().contains(text), "{e} for {bytes:?}");
    };
    // The first tag after the last one in use.
    reject(&[83], "FlowMessage tag");
    // A stop that is planned by a flag of 2, and one that takes a step of none.
    reject(&[54, 0, 0, 2, 1, 0, b'a'], "planned flag");
    reject(&[55, 0, 0, 4], "0 to 3");
    // A cycle without a working time that states one, and a flag of 2.
    reject(
        &[50, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0],
        "working time of a cycle without one",
    );
    reject(
        &[50, 0, 0, 0, 0, 0, 0, 0, 0, 2, 1, 0, 0, 0, 0, 0, 0, 0],
        "invalid bool",
    );
    // A cycle that is over, of a unit that is neither gone nor not.
    reject(&[72, 3, 0, 0, 0, 0, 0, 0, 0, 2], "invalid bool");
    // The last instant of the clock is no due date (ADR-0023 §7).
    reject(
        &[5, 0, 0, 0, 1, 255, 255, 255, 255, 255, 255, 255, 255],
        "due date at the end of the clock",
    );
    reject(&[9, 10, 0, 0, 0, 0, 0, 0, 0], "machine state");
    reject(&[10, 4, 0, 0, 0, 0], "source state");
    // A machine off with units in a cycle or a setup variant (ADR-0037 §6).
    reject(
        &[9, 6, 1, 0, 0, 0, 0, 0, 0],
        "units in cycle of a machine off",
    );
    reject(
        &[9, 6, 0, 0, 0, 0, 1, 2, 0],
        "setup variant of a machine off",
    );
    // A calendar state outside 0 to 3, a flag other than 0 or 1, a shift that
    // disagrees with the state, shift fields without a shift.
    reject(&[26, 4, 1, 0, 0, 0, 0, 0, 0], "calendar state");
    reject(&[26, 0, 2, 0, 0, 0, 0, 0, 0], "shift flag");
    reject(
        &[26, 3, 0, 0, 0, 0, 0, 0, 0],
        "shift flag of this calendar state",
    );
    reject(
        &[26, 0, 0, 0, 0, 0, 0, 0, 0],
        "shift flag of this calendar state",
    );
    reject(
        &[26, 1, 0, 0, 0, 0, 0, 0, 0],
        "shift flag of this calendar state",
    );
    reject(
        &[26, 2, 1, 0, 0, 0, 0, 0, 0],
        "shift flag of this calendar state",
    );
    reject(
        &[26, 2, 0, 1, 0, 0, 0, 0, 0],
        "shift of a calendar note without one",
    );
    reject(
        &[26, 2, 0, 0, 0, 1, 0, 0, 0],
        "shift of a calendar note without one",
    );
    // A due date on a part that has none, a variant on a note that has none.
    reject(
        &[5, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0],
        "due date of a part without one",
    );
    reject(
        &[9, 5, 0, 0, 0, 0, 0, 1, 0],
        "setup variant of a note without one",
    );
    // What the new messages can state only one way.
    let mut bytes = encode_message(&FlowMessage::Status(Box::new(status()))).unwrap();
    bytes[1] = 4;
    reject(&bytes, "room");
    let mut bytes = encode_message(&FlowMessage::Status(Box::new(TargetStatus {
        follows: None,
        ..status()
    })))
    .unwrap();
    bytes[31] = 1;
    reject(&bytes, "variant of a status that follows none");
    let mut bytes = encode_message(&FlowMessage::OfferOf(Box::new(OfferedUnit {
        item: None,
        due: None,
        ..offered()
    })))
    .unwrap();
    bytes[2] = 1;
    reject(&bytes, "item of a unit without one");
    bytes[2] = 0;
    bytes[14] = 1;
    reject(&bytes, "due date of a part without one");
    let mut bytes = encode_message(&FlowMessage::RouteDecision(Box::new(route()))).unwrap();
    bytes[1] = 128;
    reject(&bytes, "route rule");
    bytes[1] = 3;
    bytes[31] = 3;
    reject(&bytes, "room of a candidate");
    let mut bytes = encode_message(&FlowMessage::DispatchDecision(Box::new(dispatch()))).unwrap();
    bytes[1] = 128;
    reject(&bytes, "dispatching rule");
    // Bytes left over, and a message cut short.
    assert!(decode_message::<FlowMessage>(&[0, 0]).is_err());
    assert!(decode_message::<FlowMessage>(&[2, 1]).is_err());
}

#[test]
fn state_codes_are_pinned_and_the_table_is_ads_table() {
    use MachineState::{
        Blocked, Busy, Down, Idle, Off, Setup, Starved, Stopped, Unattended, Unequipped,
    };
    let all = [
        Idle, Busy, Blocked, Starved, Down, Setup, Off, Stopped, Unattended, Unequipped,
    ];
    for (code, state) in all.iter().enumerate() {
        assert_eq!(usize::from(state.code()), code);
        assert_eq!(MachineState::from_code(state.code()), Some(*state));
    }
    assert_eq!(MachineState::from_code(10), None);
    // `stopped` came after `off` with ADR-0041, so it is code 7, but comes before
    // `off` in the list of states, which ends with `off` (ADR-0041 §5).
    assert_eq!(
        MachineState::ALL,
        [
            Idle, Busy, Blocked, Starved, Down, Setup, Unattended, Unequipped, Stopped, Off
        ]
    );
    // ADR-0022 §5's table, with `off` reachable from every state and reaching every
    // other (ADR-0037 §4).
    for (state, next) in [
        (
            Idle,
            &[Busy, Setup, Down, Off, Stopped, Unattended, Unequipped][..],
        ),
        (
            Starved,
            &[Busy, Setup, Down, Off, Stopped, Unattended, Unequipped],
        ),
        (Setup, &[Busy, Down, Off, Stopped, Unattended, Unequipped]),
        (Busy, &[Blocked, Setup, Down, Off, Stopped, Unattended]),
        (
            Blocked,
            &[
                Busy, Setup, Idle, Starved, Down, Off, Stopped, Unattended, Unequipped,
            ],
        ),
        (
            Down,
            &[
                Idle, Starved, Busy, Blocked, Setup, Off, Stopped, Unattended, Unequipped,
            ],
        ),
        (
            Off,
            &[
                Idle, Busy, Blocked, Starved, Down, Setup, Stopped, Unattended, Unequipped,
            ],
        ),
        (
            Stopped,
            &[
                Idle, Busy, Blocked, Starved, Down, Setup, Off, Unattended, Unequipped,
            ],
        ),
        // A wait for people ends in what they came for, or as the task stands still.
        (Unattended, &[Busy, Down, Setup, Off, Stopped, Unequipped]),
        // One for equipment ends in the cycle, or in the wait for who does its first step.
        (Unequipped, &[Busy, Down, Off, Stopped, Unattended]),
    ] {
        assert_eq!(state.successors(), next, "{state:?}");
    }
    assert_eq!(
        all.map(MachineState::as_str),
        [
            "idle",
            "busy",
            "blocked",
            "starved",
            "down",
            "setup",
            "off",
            "stopped",
            "unattended",
            "unequipped"
        ]
    );
    assert_eq!(SourceState::Waiting.as_str(), "waiting");
    assert_eq!(SourceState::from_code(2), Some(SourceState::Off));
    assert_eq!(SourceState::from_code(3), Some(SourceState::Stopped));
    assert_eq!(SourceState::from_code(4), None);
    assert_eq!(SourceState::Stopped.as_str(), "stopped");
    assert_eq!(
        CalendarState::ALL.map(CalendarState::code),
        [0, 1, 3, 2],
        "working, break, planned_stop, off"
    );
    assert_eq!(
        CalendarState::from_code(3),
        Some(CalendarState::PlannedStop)
    );
    assert_eq!(CalendarState::from_code(4), None);
}

/// ADR-0037 §6: the calendar's timers and messages are at priority 2, after a failure
/// and a repair and before everything else; no other message is at 2, and any two
/// other messages are ordered as by ADR-0022 §8's table, written out here by tag as it
/// stood before ADR-0037, so an edit that moves one onto another's priority fails.
#[test]
fn priorities_keep_their_order() {
    let calendar = |m: &FlowMessage| {
        matches!(
            m,
            FlowMessage::CalendarTick
                | FlowMessage::OffBegins
                | FlowMessage::OffEnds
                | FlowMessage::StopBegins
                | FlowMessage::StopEnds
        )
    };
    let all = every_message();
    for (message, priority, _) in &all {
        assert_eq!(message.priority(), *priority, "{message:?}");
        assert_eq!(calendar(message), *priority == 2, "{message:?}");
    }
    // ADR-0022 §8 before ADR-0037, by tag: Failure 0, Repaired 1, CycleDone and
    // SetupDone 2, NextArrival 3, Arrive, Status and Return 4, Accept 5, Decline 6,
    // Offer, Withdraw and OfferOf 7, Pick and the notes and decisions 8.
    let before = |tag: u8| -> u8 {
        match tag {
            0 => 0,
            1 => 1,
            2 | 3 => 2,
            4 => 3,
            5 | 13 | 15 | 20 | 21 => 4,
            6 => 5,
            7 => 6,
            8 | 12 | 14 => 7,
            9 | 10 | 11 | 16..=19 | 22 => 8,
            other => panic!("tag {other} came with ADR-0037"),
        }
    };
    let old: Vec<(&FlowMessage, u8, u8)> = all
        .iter()
        .filter(|(m, _, _)| {
            !calendar(m)
                && !matches!(
                    m,
                    FlowMessage::CalendarState(_)
                        | FlowMessage::ShiftName { .. }
                        | FlowMessage::Changeover { .. }
                        | FlowMessage::PlannedStopEdge { .. }
                        | FlowMessage::PlannedStopName { .. }
                        | FlowMessage::MaterialName { .. }
                        | FlowMessage::Assembled { .. }
                        | FlowMessage::Pieces { .. }
                        | FlowMessage::OrderName { .. }
                        | FlowMessage::Released { .. }
                        | FlowMessage::StationReport(_)
                        | FlowMessage::TaktOver
                        | FlowMessage::ExitOpen { .. }
                        | FlowMessage::Advance
                        | FlowMessage::LineState(_)
                        | FlowMessage::LineStop { .. }
                        | FlowMessage::SetupWanted { .. }
                        | FlowMessage::SetupTogether(_)
                        | FlowMessage::SetupOver
                        | FlowMessage::CycleStarted { .. }
                        | FlowMessage::TaktStarted
                        | FlowMessage::StopDue
                        | FlowMessage::StopOver
                        | FlowMessage::StationStopName { .. }
                        | FlowMessage::StationStop { .. }
                        | FlowMessage::PeopleWanted { .. }
                        | FlowMessage::PeopleReleased { .. }
                        | FlowMessage::PeopleDue
                        | FlowMessage::PersonGoes { .. }
                        | FlowMessage::PeopleReturn { .. }
                        | FlowMessage::WalkOver { .. }
                        | FlowMessage::PersonArrived { .. }
                        | FlowMessage::PeopleLeft { .. }
                        | FlowMessage::GroupWorks { .. }
                        | FlowMessage::PresenceDue
                        | FlowMessage::PeopleThere { .. }
                        | FlowMessage::AtStart { .. }
                        | FlowMessage::PersonState(_)
                        | FlowMessage::StartWork
                )
        })
        .map(|(m, p, tag)| (m, *p, *tag))
        .collect();
    for (a, pa, ta) in &old {
        assert_eq!(a.priority(), *pa, "{a:?}");
        for (b, pb, tb) in &old {
            assert_eq!(pa.cmp(pb), before(*ta).cmp(&before(*tb)), "{a:?} and {b:?}");
        }
    }
    assert!(FlowMessage::Repaired.priority() < FlowMessage::OffBegins.priority());
    assert!(
        FlowMessage::OffBegins.priority()
            < FlowMessage::CycleDone {
                item: ItemId::from_raw(0)
            }
            .priority()
    );
}

/// Tags 23 to 27 (ADR-0037 §6): three timers and messages with no fields; a calendar
/// state u8, has-shift u8, shift u16 and period u32; a shift name u16 and text.
#[test]
fn the_byte_layout_of_tags_23_to_27_is_pinned() {
    assert_eq!(encode_message(&FlowMessage::CalendarTick).unwrap(), [23]);
    assert_eq!(encode_message(&FlowMessage::OffBegins).unwrap(), [24]);
    assert_eq!(encode_message(&FlowMessage::OffEnds).unwrap(), [25]);
    let working = CalendarStateNote::new(
        CalendarState::Working,
        Some(ShiftRef {
            entry: 2,
            number: 258,
        }),
    )
    .unwrap();
    assert_eq!(
        encode_message(&FlowMessage::CalendarState(working)).unwrap(),
        [26, 0, 1, 2, 0, 2, 1, 0, 0]
    );
    let off = CalendarStateNote::new(CalendarState::Off, None).unwrap();
    assert_eq!(
        encode_message(&FlowMessage::CalendarState(off)).unwrap(),
        [26, 2, 0, 0, 0, 0, 0, 0, 0]
    );
    assert_eq!(
        encode_message(&FlowMessage::ShiftName {
            entry: 1,
            name: "a".to_owned()
        })
        .unwrap(),
        [27, 1, 0, 1, 0, b'a']
    );
}

/// Tag 28 (ADR-0039 §7): a changeover's variants, from u16 then to u16, round trip.
#[test]
fn tag_28_round_trips() {
    let message = FlowMessage::Changeover {
        from: VariantId::new(258),
        to: VariantId::new(1),
    };
    let bytes = encode_message(&message).unwrap();
    assert_eq!(bytes, [28, 2, 1, 1, 0]);
    assert_eq!(decode_message::<FlowMessage>(&bytes).unwrap(), message);
    assert_eq!(message.priority(), 9);
}

/// Tags 29 to 32 (ADR-0041 §7): two messages with no fields; an edge's entry u16,
/// stop u16 and begins u8; a name's entry u16, stop u16 and text.
#[test]
fn tags_29_to_32_round_trip() {
    let edge = FlowMessage::PlannedStopEdge {
        entry: 258,
        stop: 1,
        begins: false,
    };
    let name = FlowMessage::PlannedStopName {
        entry: 1,
        stop: 2,
        name: "a".to_owned(),
    };
    for (message, bytes) in [
        (FlowMessage::StopBegins, vec![29]),
        (FlowMessage::StopEnds, vec![30]),
        (edge, vec![31, 2, 1, 1, 0, 0]),
        (name, vec![32, 1, 0, 2, 0, 1, 0, b'a']),
    ] {
        assert_eq!(encode_message(&message).unwrap(), bytes, "{message:?}");
        assert_eq!(decode_message::<FlowMessage>(&bytes).unwrap(), message);
    }
    let begins = FlowMessage::PlannedStopEdge {
        entry: 0,
        stop: 0,
        begins: true,
    };
    assert_eq!(encode_message(&begins).unwrap(), [31, 0, 0, 0, 0, 1]);
}

/// The message is these bytes, and any prefix of them is refused.
#[allow(clippy::unwrap_used)] // Test helper.
fn round_trips(message: &FlowMessage, bytes: &[u8]) {
    assert_eq!(encode_message(message).unwrap(), bytes, "{message:?}");
    assert_eq!(&decode_message::<FlowMessage>(bytes).unwrap(), message);
    for cut in 1..bytes.len() {
        assert!(decode_message::<FlowMessage>(&bytes[..cut]).is_err());
    }
}

/// Tags 33 to 37 (ADR-0054 §6, ADR-0055 §5): an arrival and a return as tags 20 and 21, then
/// material u16; a material's name id u16 and text; and a new unit's item u64, main
/// part u64 and material u16.
#[test]
fn tags_33_to_39_round_trip() {
    let mut attrs = ItemAttrs::new(VariantId::new(258), 5);
    attrs.material = Some(MaterialId::new(772));
    let carried = [2, 1, 5, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 4, 3];
    let with_tag = |tag: u8| [&[tag][..], &carried].concat();
    for (message, bytes) in [
        (FlowMessage::Arrive(attrs), with_tag(33)),
        (FlowMessage::Return(attrs), with_tag(34)),
        (
            FlowMessage::MaterialName {
                id: MaterialId::new(1),
                name: "a".to_owned(),
            },
            vec![35, 1, 0, 1, 0, b'a'],
        ),
        (
            FlowMessage::Assembled {
                item: ItemId::from_raw(3),
                main: ItemId::from_raw(2),
                material: MaterialId::new(1),
            },
            vec![36, 3, 0, 0, 0, 0, 0, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 1, 0],
        ),
        (
            FlowMessage::Pieces {
                first: ItemId::from_raw(3),
                count: 480,
                from: ItemId::from_raw(2),
                material: MaterialId::new(1),
            },
            vec![
                37, 3, 0, 0, 0, 0, 0, 0, 0, 224, 1, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 1, 0,
            ],
        ),
        // ADR-0056 §6.
        (
            FlowMessage::OrderName {
                order: 258,
                id: "4711".to_owned(),
            },
            vec![38, 2, 1, 0, 0, 4, 0, 52, 55, 49, 49],
        ),
        (
            FlowMessage::Released {
                item: ItemId::from_raw(3),
                order: 258,
            },
            vec![39, 3, 0, 0, 0, 0, 0, 0, 0, 2, 1, 0, 0],
        ),
    ] {
        round_trips(&message, &bytes);
    }
}

/// ADR-0068 §6, §8: what the pools of people, their groups and the stations say.
#[test]
fn tags_56_to_66_round_trip() {
    for (message, bytes) in [
        (
            FlowMessage::PeopleWanted {
                call: 258,
                task: StationTask::Stop(3),
            },
            vec![56, 2, 1, 0, 0, 1, 3, 0],
        ),
        (
            FlowMessage::PeopleReleased { call: 258 },
            vec![57, 2, 1, 0, 0],
        ),
        (
            FlowMessage::PersonGoes {
                station: ComponentId::from_index(5),
                call: 258,
                task: StationTask::Setup,
                more: true,
            },
            vec![59, 5, 0, 0, 0, 2, 1, 0, 0, 2, 0, 0, 1],
        ),
        (
            FlowMessage::PeopleReturn {
                station: ComponentId::from_index(5),
                call: 258,
            },
            vec![60, 5, 0, 0, 0, 2, 1, 0, 0],
        ),
        (FlowMessage::WalkOver { person: 258 }, vec![61, 2, 1]),
        (
            FlowMessage::PersonArrived { call: 258 },
            vec![62, 2, 1, 0, 0],
        ),
        (FlowMessage::PeopleLeft { call: 258 }, vec![63, 2, 1, 0, 0]),
        (
            FlowMessage::GroupWorks {
                works: false,
                leave: true,
            },
            vec![64, 0, 1],
        ),
        (
            FlowMessage::PersonState(PersonStateNote {
                person: 258,
                state: PersonState::Walking,
                at: Some((ComponentId::from_index(5), StationTask::Repair)),
            }),
            vec![65, 2, 1, 1, 5, 0, 0, 0, 0, 0, 0],
        ),
        (
            FlowMessage::PersonState(PersonStateNote {
                person: 258,
                state: PersonState::Off,
                at: None,
            }),
            vec![65, 2, 1, 3],
        ),
        (
            FlowMessage::PeopleWanted {
                call: 1,
                task: StationTask::Load,
            },
            vec![56, 1, 0, 0, 0, 3, 0, 0],
        ),
        (
            FlowMessage::PeopleWanted {
                call: 1,
                task: StationTask::Cycle,
            },
            vec![56, 1, 0, 0, 0, 4, 0, 0],
        ),
        (
            FlowMessage::PeopleWanted {
                call: 1,
                task: StationTask::Unload,
            },
            vec![56, 1, 0, 0, 0, 5, 0, 0],
        ),
        (FlowMessage::StepDone, vec![66]),
    ] {
        round_trips(&message, &bytes);
    }
    // Whether more follow is 0 or 1.
    let goes = [59, 5, 0, 0, 0, 2, 1, 0, 0, 2, 0, 0, 2];
    assert!(decode_message::<FlowMessage>(&goes).is_err());
    // A step ends as a cycle does: after a change of shift, before what arrives.
    assert_eq!(FlowMessage::StepDone.priority(), 3);
    // Who arrives as a shift ends is there in time: before every change of shift.
    assert_eq!(FlowMessage::WalkOver { person: 0 }.priority(), 1);
    assert_eq!(FlowMessage::PersonArrived { call: 0 }.priority(), 1);
}

/// ADR-0069 §6: what the stations and the equipment say.
#[test]
fn tags_67_to_78_round_trip() {
    let unit = ItemId::from_raw(258);
    let id = [2, 1, 0, 0, 0, 0, 0, 0];
    let part = ItemId::from_raw(3);
    let part_id = [3, 0, 0, 0, 0, 0, 0, 0];
    let bytes = |parts: &[&[u8]]| parts.concat();
    for (message, bytes, priority) in [
        (
            FlowMessage::Equipment(EquipmentMessage::Wanted { call: 7, unit }),
            bytes(&[&[67, 7, 0, 0, 0], &id]),
            5,
        ),
        (
            FlowMessage::Equipment(EquipmentMessage::NotWanted { call: 7 }),
            vec![68, 7, 0, 0, 0],
            5,
        ),
        // After everything of an instant but people.
        (FlowMessage::Equipment(EquipmentMessage::Due), vec![69], 11),
        (
            FlowMessage::Equipment(EquipmentMessage::Goes { unit }),
            bytes(&[&[70], &id]),
            5,
        ),
        (
            FlowMessage::Equipment(EquipmentMessage::Given { call: 7 }),
            vec![71, 7, 0, 0, 0],
            5,
        ),
        (
            FlowMessage::Equipment(EquipmentMessage::WorkOver { unit, gone: true }),
            bytes(&[&[72], &id, &[1]]),
            5,
        ),
        (
            FlowMessage::Equipment(EquipmentMessage::PartOf { part, unit }),
            bytes(&[&[73], &part_id, &id]),
            5,
        ),
        (
            FlowMessage::Equipment(EquipmentMessage::Move {
                from: part,
                to: unit,
            }),
            bytes(&[&[74], &part_id, &id]),
            5,
        ),
        (
            FlowMessage::Equipment(EquipmentMessage::Comes { unit }),
            bytes(&[&[75], &id]),
            5,
        ),
        // Before a shift ends, as whoever arrives then.
        (
            FlowMessage::Equipment(EquipmentMessage::ReturnOver { piece: 258 }),
            vec![76, 2, 1],
            1,
        ),
        (FlowMessage::Equipment(EquipmentMessage::Freed), vec![77], 5),
        (
            FlowMessage::Equipment(EquipmentMessage::State(PieceStateNote {
                piece: 258,
                state: PieceState::Held,
                unit: Some(unit),
            })),
            bytes(&[&[78, 2, 1, 0], &id]),
            9,
        ),
        (
            FlowMessage::Equipment(EquipmentMessage::State(PieceStateNote {
                piece: 0,
                state: PieceState::Returning,
                unit: None,
            })),
            vec![78, 0, 0, 1],
            9,
        ),
    ] {
        round_trips(&message, &bytes);
        assert_eq!(message.priority(), priority, "{message:?}");
    }
    assert!(
        FlowMessage::PeopleDue.priority()
            > FlowMessage::Equipment(EquipmentMessage::Due).priority()
    );
    assert!(decode_message::<FlowMessage>(&[78, 0, 0, 3]).is_err());
}

/// ADR-0074 §5: what a group says to itself and to the one that gives out people. How many
/// are there changes as a shift does, before anybody is given out.
#[test]
fn tags_79_and_80_round_trip() {
    let there = |people, leave| FlowMessage::PeopleThere { people, leave };
    for (message, bytes) in [
        (FlowMessage::PresenceDue, vec![79]),
        (there(258, false), vec![80, 2, 1, 0]),
        (there(0, true), vec![80, 0, 0, 1]),
        (
            FlowMessage::PersonState(PersonStateNote {
                person: 258,
                state: PersonState::Missing,
                at: None,
            }),
            vec![65, 2, 1, 4],
        ),
    ] {
        round_trips(&message, &bytes);
    }
    assert_eq!(FlowMessage::PresenceDue.priority(), 2);
    assert_eq!(there(1, false).priority(), 2);
    assert!(decode_message::<FlowMessage>(&[80, 0, 0, 2]).is_err());
}

/// ADR-0076 §5: what a unit at the start of a run is, and the equipment it has then.
#[test]
fn tags_81_and_82_round_trip() {
    let joined = |parts: &[&[u8]]| parts.concat();
    let id = [9, 0, 0, 0, 0, 0, 0, 0];
    let item = ItemId::from_raw(9);
    let plain = ItemAttrs::new(VariantId::new(258), 7);
    let mut of_material = plain;
    of_material.material = Some(MaterialId::new(259));
    let at_start = |attrs| FlowMessage::AtStart {
        item,
        attrs: Box::new(attrs),
    };
    let has = |only_here| {
        FlowMessage::Equipment(EquipmentMessage::HasAtStart {
            unit: item,
            kind: 258,
            only_here,
        })
    };
    for (message, bytes, priority) in [
        (
            at_start(plain),
            joined(&[&[81], &id, &[2, 1, 7, 0, 0, 0]]),
            9,
        ),
        (
            at_start(of_material),
            joined(&[&[81], &id, &[2, 1, 7, 1, 3, 1]]),
            9,
        ),
        (has(true), joined(&[&[82], &id, &[2, 1, 1]]), 5),
        (has(false), joined(&[&[82], &id, &[2, 1, 0]]), 5),
    ] {
        round_trips(&message, &bytes);
        assert_eq!(message.priority(), priority, "{message:?}");
    }
    // A number of a material beside the flag that there is none.
    let wrong = joined(&[&[81], &id, &[2, 1, 7, 0, 1, 0]]);
    let e = decode_message::<FlowMessage>(&wrong).unwrap_err();
    assert!(e.to_string().contains("material of a unit"), "{e}");
    let e = decode_message::<FlowMessage>(&[83]).unwrap_err();
    assert!(e.to_string().contains("0 to 82"), "{e}");
}

/// ADR-0057 §7, ADR-0058 §6: what a Line and its stations say, by bytes and priority. The decision to
/// advance comes after an offer is accepted or declined and before a pick.
#[test]
fn tags_40_to_49_round_trip() {
    let report = |unit, down, rest, entry| {
        FlowMessage::StationReport(StationReport {
            unit,
            down,
            rest,
            entry,
        })
    };
    for (message, priority, bytes) in [
        (
            report(StationUnit::None, false, Rest::Stopped, true),
            5,
            vec![40, 0, 0, 0, 2, 1],
        ),
        (
            report(StationUnit::Unfinished, true, Rest::Working, false),
            5,
            vec![40, 1, 0, 1, 0, 0],
        ),
        (
            report(StationUnit::Finished, false, Rest::Off, false),
            5,
            vec![40, 1, 1, 0, 1, 0],
        ),
        (FlowMessage::TaktOver, 8, vec![41]),
        (FlowMessage::ExitOpen { open: true }, 5, vec![42, 1]),
        (FlowMessage::ExitOpen { open: false }, 5, vec![42, 0]),
        (FlowMessage::Advance, 5, vec![43]),
        (FlowMessage::LineState(LineState::Overrun), 9, vec![44, 2]),
        (
            FlowMessage::LineStop {
                station: ComponentId::from_index(258),
                begins: true,
            },
            9,
            vec![45, 2, 1, 0, 0, 1],
        ),
        (
            FlowMessage::SetupWanted {
                from: VariantId::new(1),
                to: VariantId::new(258),
            },
            5,
            vec![46, 1, 0, 2, 1],
        ),
        (
            FlowMessage::SetupTogether(JointSetup {
                from: VariantId::new(1),
                to: VariantId::new(0),
                duration: SimDuration::from_nanos(515),
            }),
            5,
            vec![47, 1, 0, 0, 0, 3, 2, 0, 0, 0, 0, 0, 0],
        ),
        (FlowMessage::SetupOver, 5, vec![48]),
        (FlowMessage::StartWork, 5, vec![49]),
        (
            FlowMessage::CycleStarted {
                item: ItemId::from_raw(258),
                work: Some(SimDuration::from_nanos(772)),
            },
            9,
            vec![50, 2, 1, 0, 0, 0, 0, 0, 0, 1, 4, 3, 0, 0, 0, 0, 0, 0],
        ),
        (
            FlowMessage::CycleStarted {
                item: ItemId::from_raw(1),
                work: None,
            },
            9,
            vec![50, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        ),
        (FlowMessage::TaktStarted, 9, vec![51]),
    ] {
        assert_eq!(message.priority(), priority, "{message:?}");
        assert_eq!(encode_message(&message).unwrap(), bytes, "{message:?}");
        assert_eq!(decode_message::<FlowMessage>(&bytes).unwrap(), message);
        for cut in 1..bytes.len() {
            assert!(decode_message::<FlowMessage>(&bytes[..cut]).is_err());
        }
    }
    // A finished unit that is not there, and a rest, a state and a flag that are none.
    for bytes in [
        &[40, 0, 1, 0, 0, 0][..],
        &[40, 1, 0, 0, 3, 0],
        &[42, 2],
        &[44, 8],
        // A changeover from a variant to itself.
        &[46, 1, 0, 1, 0],
        &[47, 1, 0, 1, 0, 9, 0, 0, 0, 0, 0, 0, 0],
        &[45, 2, 1, 0, 0, 2],
    ] {
        assert!(decode_message::<FlowMessage>(bytes).is_err(), "{bytes:?}");
    }
    for (code, state) in LineState::ALL.map(|s| (s.code(), s)) {
        assert_eq!(LineState::from_code(code), Some(state));
    }
}

/// An edge's begins flag is 0 or 1 (ADR-0041 §7).
#[test]
fn begins_is_0_or_1() {
    let e = decode_message::<FlowMessage>(&[31, 0, 0, 0, 0, 2]).unwrap_err();
    assert!(e.to_string().contains("begins flag"), "{e}");
    assert!(decode_message::<FlowMessage>(&[31, 0, 0, 0, 0]).is_err());
}

/// `planned_stop` is in a shift, so a note of it without one is refused (ADR-0041 §7).
#[test]
fn calendar_state_3_needs_a_shift() {
    assert!(CalendarStateNote::new(CalendarState::PlannedStop, None).is_none());
    let e = decode_message::<FlowMessage>(&[26, 3, 0, 0, 0, 0, 0, 0, 0]).unwrap_err();
    assert!(
        e.to_string().contains("shift flag of this calendar state"),
        "{e}"
    );
    let bytes = [26, 3, 1, 2, 0, 9, 0, 0, 0];
    let note = decode_message::<FlowMessage>(&bytes).unwrap();
    assert_eq!(encode_message(&note).unwrap(), bytes);
    assert!(decode_message::<FlowMessage>(&[26, 4, 1, 2, 0, 9, 0, 0, 0]).is_err());
}

/// A machine that is `stopped`, like one that is `off`, has no cycle or changeover
/// under way (ADR-0041 §6).
#[test]
fn stopped_holds_no_cycle() {
    // State 7 with one unit in cycle, then with a setup variant.
    let e = decode_message::<FlowMessage>(&[9, 7, 1, 0, 0, 0, 0, 0, 0]).unwrap_err();
    assert!(e.to_string().contains("off or stopped"), "{e}");
    let ok = FlowMessage::MachineState(MachineStateNote {
        state: MachineState::Stopped,
        units_in_cycle: 0,
        setup_variant: None,
    });
    let bytes = encode_message(&ok).unwrap();
    assert_eq!(bytes[1], 7);
    assert_eq!(decode_message::<FlowMessage>(&bytes).unwrap(), ok);
    let mut with_setup = bytes.clone();
    with_setup[6] = 1;
    let e = decode_message::<FlowMessage>(&with_setup).unwrap_err();
    assert!(e.to_string().contains("off or stopped"), "{e}");
}

/// A changeover from a variant to itself is no changeover, so a trace that says one is
/// refused (ADR-0039 §7).
#[test]
fn tag_28_refuses_from_equal_to() {
    let e = decode_message::<FlowMessage>(&[28, 3, 0, 3, 0]).unwrap_err();
    assert!(
        e.to_string()
            .contains("changeover to the variant it is from"),
        "{e}"
    );
    assert!(decode_message::<FlowMessage>(&[28, 3, 0]).is_err());
}

/// Tags 20 to 22 (ADR-0035 §6): a part with a quality other than the initial one is
/// tag 5 or 15 with its quality u8 and reworks u32 after; an outcome is item u64,
/// outcome, retest, limited and drawn u8, reworks u32, c1, c2 and the draw f64.
#[test]
fn the_byte_layout_of_tags_20_to_22_is_pinned() {
    let quality = [2, 2, 0, 0, 0];
    let part = [3, 0, 9, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    for (message, tag) in [
        (FlowMessage::Arrive(reworked()), 20),
        (FlowMessage::Return(reworked()), 21),
    ] {
        let mut expected = vec![tag];
        expected.extend_from_slice(&part);
        expected.extend_from_slice(&quality);
        assert_eq!(encode_message(&message).unwrap(), expected, "{message:?}");
    }
    // A part with the initial quality keeps the bytes of tags 5 and 15.
    assert_eq!(
        encode_message(&FlowMessage::Arrive(attrs())).unwrap(),
        [5, 3, 0, 9, 0, 0, 0, 0, 0, 0, 0, 0, 0]
    );
    let mut expected = vec![22, 12, 0, 0, 0, 0, 0, 0, 0, 1, 1, 0, 1, 1, 0, 0, 0];
    for x in [0.25_f64, 0.5, 0.375] {
        expected.extend_from_slice(&x.to_bits().to_le_bytes());
    }
    let bytes = encode_message(&FlowMessage::InspectionDecision(Box::new(decision()))).unwrap();
    assert_eq!(bytes, expected);
    assert_eq!(bytes.len(), 41);
}

/// The other values a part's quality and an outcome can hold round trip.
#[test]
fn tags_20_to_22_round_trip() {
    let round = |message: FlowMessage| {
        let bytes = encode_message(&message).unwrap();
        assert_eq!(decode_message::<FlowMessage>(&bytes).unwrap(), message);
        bytes[0]
    };
    for (state, reworks) in [
        (QualityState::Passed, 0),
        (QualityState::Passed, 3),
        (QualityState::Rework, 1),
        (QualityState::Rework, Quality::MAX_REWORKS),
    ] {
        let mut part = attrs();
        part.quality = Quality::new(state, reworks).unwrap();
        assert_eq!(round(FlowMessage::Arrive(part)), 20);
        assert_eq!(round(FlowMessage::Return(part)), 21);
    }
    let certain = |scrap, rework| OutcomeBounds::new(scrap, rework).unwrap();
    for record in [
        // Each certain outcome, drawing nothing.
        InspectionDecision {
            outcome: Outcome::Pass,
            retest: false,
            reworks: 0,
            bounds: certain(0.0, 0.0),
            draw: None,
            ..decision()
        },
        InspectionDecision {
            outcome: Outcome::Scrap,
            bounds: certain(1.0, 1.0),
            draw: None,
            ..decision()
        },
        // A certain rework that `max_reworks` turned into scrap: B9's third inspection.
        InspectionDecision {
            outcome: Outcome::Scrap,
            limited: true,
            reworks: 2,
            bounds: certain(0.0, 1.0),
            draw: None,
            ..decision()
        },
        // A drawn rework turned into scrap.
        InspectionDecision {
            outcome: Outcome::Scrap,
            limited: true,
            ..decision()
        },
        // Each drawn outcome.
        InspectionDecision {
            outcome: Outcome::Scrap,
            draw: Some(0.1),
            ..decision()
        },
        InspectionDecision {
            outcome: Outcome::Pass,
            draw: Some(0.5),
            ..decision()
        },
    ] {
        assert_eq!(record.recomputed(), Some(record.outcome), "{record:?}");
        assert_eq!(round(FlowMessage::InspectionDecision(Box::new(record))), 22);
    }
}

/// Tags 20 and 21 are refused with the initial quality, which tags 5 and 15 carry, and
/// with a quality no part can have.
#[test]
fn a_part_s_quality_has_one_encoding() {
    let reject = |bytes: &[u8], text: &str| {
        let e = decode_message::<FlowMessage>(bytes).unwrap_err();
        assert!(e.to_string().contains(text), "{e} for {bytes:?}");
    };
    for tag in [20, 21] {
        let mut bytes = encode_message(&FlowMessage::Arrive(reworked())).unwrap();
        bytes[0] = tag;
        assert!(decode_message::<FlowMessage>(&bytes).is_ok());
        let at = bytes.len() - 5;
        // The initial quality.
        bytes[at..].copy_from_slice(&[0, 0, 0, 0, 0]);
        reject(&bytes, "never inspected");
        // No such state.
        bytes[at..].copy_from_slice(&[3, 0, 0, 0, 0]);
        reject(&bytes, "quality state");
        // Unchecked with a rework; rework with none; a count past its most.
        for quality in [[0, 1, 0, 0, 0], [2, 0, 0, 0, 0], [1, 0, 0, 0, 0x40]] {
            bytes[at..].copy_from_slice(&quality);
            reject(&bytes, "reworks of this quality state");
        }
    }
}

/// The decoder refuses every combination of tag 22's fields that disagree, so each
/// meaning has one encoding (ADR-0035 §6).
#[test]
fn tag_22_has_one_encoding_per_meaning() {
    let encode = |record: InspectionDecision| {
        encode_message(&FlowMessage::InspectionDecision(Box::new(record))).unwrap()
    };
    let reject = |bytes: &[u8], text: &str| {
        let e = decode_message::<FlowMessage>(bytes).unwrap_err();
        assert!(e.to_string().contains(text), "{e} for {bytes:?}");
    };
    let f64_at = |bytes: &mut Vec<u8>, at: usize, x: f64| {
        bytes[at..at + 8].copy_from_slice(&x.to_bits().to_le_bytes());
    };
    let (outcome, retest, limited, drawn, reworks, c1, c2, draw) = (9, 10, 11, 12, 13, 17, 25, 33);
    let good = encode(decision());
    // A flag other than 0 or 1; an outcome code past 2.
    for at in [retest, limited, drawn] {
        let mut bytes = good.clone();
        bytes[at] = 2;
        reject(&bytes, "flag");
    }
    let mut bytes = good.clone();
    bytes[outcome] = 3;
    reject(&bytes, "inspection outcome");
    // Not drawn, with a draw other than 0 or with bounds that leave doubt.
    let certain = encode(InspectionDecision {
        outcome: Outcome::Pass,
        bounds: OutcomeBounds::new(0.0, 0.0).unwrap(),
        draw: None,
        ..decision()
    });
    let mut bytes = certain.clone();
    f64_at(&mut bytes, draw, 0.5);
    reject(&bytes, "draw of an outcome not drawn");
    let mut bytes = good.clone();
    bytes[drawn] = 0;
    f64_at(&mut bytes, draw, 0.0);
    reject(&bytes, "drawn flag of uncertain bounds");
    // Drawn, with a draw outside (0, 1) or with certain bounds.
    for x in [0.0, 1.0, -0.5, f64::NAN] {
        let mut bytes = good.clone();
        f64_at(&mut bytes, draw, x);
        reject(&bytes, "draw");
    }
    let mut bytes = certain.clone();
    bytes[drawn] = 1;
    f64_at(&mut bytes, draw, 0.5);
    reject(&bytes, "drawn flag of certain bounds");
    // Bounds that are not 0 <= c1 <= c2 <= 1, or a negative zero.
    for (a, b) in [
        (0.6, 0.5),
        (0.25, 1.5),
        (-0.1, 0.5),
        (-0.0, 0.5),
        (f64::NAN, 0.5),
    ] {
        let mut bytes = good.clone();
        f64_at(&mut bytes, c1, a);
        f64_at(&mut bytes, c2, b);
        reject(&bytes, "outcome bounds");
    }
    // An outcome the fields do not give.
    let mut bytes = good.clone();
    bytes[outcome] = Outcome::Pass.code();
    reject(&bytes, "inspection outcome its fields do not give");
    // Limited, with an outcome other than scrap, or with a draw that gave no rework.
    let mut bytes = good.clone();
    bytes[limited] = 1;
    reject(&bytes, "inspection outcome its fields do not give");
    let mut bytes = encode(InspectionDecision {
        outcome: Outcome::Pass,
        draw: Some(0.75),
        ..decision()
    });
    bytes[limited] = 1;
    bytes[outcome] = Outcome::Scrap.code();
    reject(&bytes, "limited flag");
    // A retest of a part never reworked; a count past its most.
    let mut bytes = good.clone();
    bytes[reworks..reworks + 4].copy_from_slice(&0_u32.to_le_bytes());
    reject(&bytes, "reworks of a retest");
    let mut bytes = good.clone();
    bytes[reworks..reworks + 4].copy_from_slice(&(Quality::MAX_REWORKS + 1).to_le_bytes());
    reject(&bytes, "reworks");
    // And what is valid decodes: a certain rework turned into scrap.
    let mut bytes = encode(InspectionDecision {
        outcome: Outcome::Scrap,
        limited: true,
        bounds: OutcomeBounds::new(0.0, 1.0).unwrap(),
        draw: None,
        ..decision()
    });
    assert!(decode_message::<FlowMessage>(&bytes).is_ok());
    bytes[limited] = 0;
    reject(&bytes, "inspection outcome its fields do not give");
}

/// What no group and no station says is refused, by name (ADR-0068 §6).
#[test]
fn a_message_about_people_that_cannot_be_is_refused() {
    let reject = |bytes: &[u8], what: &str| {
        let e = decode_message::<FlowMessage>(bytes)
            .unwrap_err()
            .to_string();
        assert!(e.contains(what), "{e} does not name {what}");
    };
    reject(&[56, 0, 0, 0, 0, 6, 0, 0], "task of a station");
    // Only a stop has a number.
    reject(
        &[56, 0, 0, 0, 0, 2, 1, 0],
        "number of a task that is no stop",
    );
    reject(&[64, 2, 0], "works flag");
    reject(&[64, 1, 1], "leave flag of a group that begins to work");
    reject(&[65, 0, 0, 5], "state of a person");
    reject(&[80, 1, 0, 2], "leave flag");
}

/// Messages under the format v0.1.0 released, for a trace of it.
#[derive(Debug)]
struct Released;
impl Message for Released {}
impl TraceMessage for Released {
    const FORMAT: &'static str = "taktsim-components/2";
    fn encode(&self, _: &mut Encoder<'_>) {}
    fn decode(_: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        Ok(Self)
    }
}

/// A trace written under `taktsim-components/2` is refused at its header, naming both
/// formats (ADR-0035 §6): this build reads `/4` only.
#[test]
fn a_trace_of_another_message_format_is_refused() {
    let header = Header::new::<Released>(
        ModelHash::sha256(b"model"),
        SystemHash::sha256(b"system"),
        Some(1),
        vec!["source".to_owned()],
    );
    let writer = TraceWriter::<_, Released>::new(Vec::new(), &header).unwrap();
    let (bytes, _) = writer.finish().unwrap();
    let Err(e) = TraceReader::<_, FlowMessage>::new(bytes.as_slice()) else {
        panic!("a /2 trace was read");
    };
    let text = e.to_string();
    assert!(
        text.contains("taktsim-components/2") && text.contains("taktsim-components/4"),
        "{text}"
    );
}
