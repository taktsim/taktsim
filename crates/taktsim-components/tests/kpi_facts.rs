//! What a domain states for the KPIs, and what its types declare (ADR-0025 §1, §2).

use taktsim_components::{
    CalendarState, CalendarStateNote, ComponentType, Creation, DispatchDecision, Domain,
    EquipmentMessage, Flow, FlowMessage, InspectionDecision, ItemAttrs, JointSetup, Kpi, LineState,
    MachineState, MachineStateNote, MaterialId, MessageFact, OfferedUnit, Outcome, OutcomeBounds,
    PersonState, PersonStateNote, PieceState, PieceStateNote, Registry, Rest, RouteDecision,
    RouteRule, ShiftRef, Sink, Source, SourceState, SourceStateNote, StationReport, StationTask,
    StationUnit, StopStep, TargetStatus, VariantId, standard,
};
use taktsim_core::{ComponentId, ItemId};
use taktsim_model::DispatchRule;
use taktsim_units::{SimDuration, SimTime};

/// An inspection that scrapped item 5.
#[allow(clippy::unwrap_used)] // Test helper.
fn scrapped() -> FlowMessage {
    FlowMessage::InspectionDecision(Box::new(InspectionDecision {
        item: ItemId::from_raw(5),
        outcome: Outcome::Scrap,
        retest: false,
        limited: false,
        reworks: 0,
        bounds: OutcomeBounds::new(1.0, 1.0).unwrap(),
        draw: None,
    }))
}

/// One of each message, by an exhaustive match: a new message does not compile here
/// until this test says what it states.
#[allow(clippy::too_many_lines, clippy::unwrap_used)] // One line per message, each said once; a test helper.
fn every_message() -> Vec<(FlowMessage, Vec<String>)> {
    let attrs = ItemAttrs::new(VariantId::new(4), 0);
    let messages = [
        FlowMessage::Failure,
        FlowMessage::Repaired,
        FlowMessage::CycleDone {
            item: ItemId::from_raw(1),
        },
        FlowMessage::SetupDone,
        FlowMessage::NextArrival,
        FlowMessage::Arrive(attrs),
        FlowMessage::Accept,
        FlowMessage::Decline,
        FlowMessage::Offer,
        FlowMessage::Withdraw,
        FlowMessage::MachineState(MachineStateNote {
            state: MachineState::Busy,
            units_in_cycle: 2,
            setup_variant: None,
        }),
        FlowMessage::SourceState(SourceStateNote {
            state: SourceState::Blocked,
            held: 7,
        }),
        FlowMessage::VariantName {
            id: VariantId::new(4),
            name: "basic".to_owned(),
        },
        FlowMessage::Status(Box::new(TargetStatus {
            room: true,
            accept_follows: false,
            queue: 1,
            running: 1,
            worked: 0,
            follows: None,
        })),
        FlowMessage::OfferOf(Box::new(OfferedUnit {
            item: Some(ItemId::from_raw(2)),
            variant: VariantId::new(4),
            priority: 0,
            due: None,
            since: SimTime::from_nanos(0),
        })),
        FlowMessage::Return(attrs),
        FlowMessage::RouteDecision(Box::new(RouteDecision {
            rule: RouteRule::ShortestQueue,
            item: ItemId::from_raw(3),
            edge: 0,
            chosen: 0,
            crossed: false,
            detail: 0,
            candidates: Vec::new(),
        })),
        FlowMessage::DispatchDecision(Box::new(DispatchDecision {
            rule: DispatchRule::Fifo,
            taker: ComponentId::from_index(1),
            total: 0,
            candidates: Vec::new(),
        })),
        FlowMessage::EdgeCondition {
            edge: 0,
            text: "variant == 'basic'".to_owned(),
        },
        FlowMessage::Pick,
        scrapped(),
        FlowMessage::CalendarTick,
        FlowMessage::OffBegins,
        FlowMessage::OffEnds,
        FlowMessage::CalendarState(
            CalendarStateNote::new(
                CalendarState::Break,
                Some(ShiftRef {
                    entry: 0,
                    number: 1,
                }),
            )
            .unwrap(),
        ),
        FlowMessage::ShiftName {
            entry: 0,
            name: "early".to_owned(),
        },
        FlowMessage::Changeover {
            from: VariantId::new(1),
            to: VariantId::new(4),
        },
        FlowMessage::StopBegins,
        FlowMessage::StopEnds,
        FlowMessage::PlannedStopEdge {
            entry: 0,
            stop: 0,
            begins: true,
        },
        FlowMessage::PlannedStopName {
            entry: 0,
            stop: 0,
            name: "clean".to_owned(),
        },
        FlowMessage::MaterialName {
            id: MaterialId::new(4),
            name: "bolt".to_owned(),
        },
        FlowMessage::Assembled {
            item: ItemId::from_raw(5),
            main: ItemId::from_raw(3),
            material: MaterialId::new(4),
        },
        FlowMessage::Pieces {
            first: ItemId::from_raw(5),
            count: 2,
            from: ItemId::from_raw(3),
            material: MaterialId::new(4),
        },
        FlowMessage::OrderName {
            order: 1,
            id: "W10-1".into(),
        },
        FlowMessage::Released {
            item: ItemId::from_raw(3),
            order: 1,
        },
        FlowMessage::StationReport(StationReport {
            unit: StationUnit::Finished,
            down: true,
            rest: Rest::Working,
            entry: true,
        }),
        FlowMessage::TaktOver,
        FlowMessage::ExitOpen { open: true },
        FlowMessage::Advance,
        FlowMessage::LineState(LineState::Overrun),
        FlowMessage::LineStop {
            station: ComponentId::from_index(2),
            begins: true,
        },
        FlowMessage::SetupWanted {
            from: VariantId::new(1),
            to: VariantId::new(4),
        },
        FlowMessage::SetupTogether(JointSetup {
            from: VariantId::new(1),
            to: VariantId::new(4),
            duration: SimDuration::from_nanos(9),
        }),
        FlowMessage::SetupOver,
        FlowMessage::StartWork,
        FlowMessage::CycleStarted {
            item: ItemId::from_raw(3),
            work: Some(SimDuration::from_nanos(7)),
        },
        FlowMessage::TaktStarted,
        FlowMessage::StopDue,
        FlowMessage::StopOver,
        FlowMessage::StationStopName {
            stop: 1,
            planned: true,
            name: "tool-change".to_owned(),
        },
        FlowMessage::StationStop {
            stop: 1,
            step: StopStep::Begins,
        },
        FlowMessage::PeopleWanted {
            call: 1,
            task: StationTask::Setup,
        },
        FlowMessage::PeopleReleased { call: 1 },
        FlowMessage::PeopleDue,
        FlowMessage::PersonGoes {
            station: ComponentId::from_index(2),
            call: 1,
            task: StationTask::Setup,
            more: false,
        },
        FlowMessage::PeopleReturn {
            station: ComponentId::from_index(2),
            call: 1,
        },
        FlowMessage::WalkOver { person: 1 },
        FlowMessage::PersonArrived { call: 1 },
        FlowMessage::PeopleLeft { call: 1 },
        FlowMessage::GroupWorks {
            works: true,
            leave: false,
        },
        FlowMessage::PresenceDue,
        FlowMessage::PeopleThere {
            people: 1,
            leave: false,
        },
        FlowMessage::PersonState(PersonStateNote {
            person: 1,
            state: PersonState::Busy,
            at: Some((ComponentId::from_index(2), StationTask::Setup)),
        }),
        FlowMessage::StepDone,
        FlowMessage::Equipment(EquipmentMessage::Wanted {
            call: 1,
            unit: ItemId::from_raw(3),
        }),
        FlowMessage::Equipment(EquipmentMessage::NotWanted { call: 1 }),
        FlowMessage::Equipment(EquipmentMessage::Due),
        FlowMessage::Equipment(EquipmentMessage::Goes {
            unit: ItemId::from_raw(3),
        }),
        FlowMessage::Equipment(EquipmentMessage::Given { call: 1 }),
        FlowMessage::Equipment(EquipmentMessage::WorkOver {
            unit: ItemId::from_raw(3),
            gone: false,
        }),
        FlowMessage::Equipment(EquipmentMessage::PartOf {
            part: ItemId::from_raw(3),
            unit: ItemId::from_raw(5),
        }),
        FlowMessage::Equipment(EquipmentMessage::Move {
            from: ItemId::from_raw(3),
            to: ItemId::from_raw(5),
        }),
        FlowMessage::Equipment(EquipmentMessage::Comes {
            unit: ItemId::from_raw(3),
        }),
        FlowMessage::Equipment(EquipmentMessage::ReturnOver { piece: 1 }),
        FlowMessage::Equipment(EquipmentMessage::Freed),
        FlowMessage::Equipment(EquipmentMessage::State(PieceStateNote {
            piece: 1,
            state: PieceState::Held,
            unit: Some(ItemId::from_raw(3)),
        })),
        FlowMessage::AtStart {
            item: ItemId::from_raw(3),
            attrs: Box::new(ItemAttrs::new(VariantId::new(4), 0)),
        },
        FlowMessage::Equipment(EquipmentMessage::HasAtStart {
            unit: ItemId::from_raw(3),
            kind: 0,
            only_here: false,
        }),
    ];
    messages
        .into_iter()
        .map(|message| {
            let expected = match &message {
                FlowMessage::Failure
                | FlowMessage::Repaired
                | FlowMessage::SetupDone
                | FlowMessage::StepDone
                | FlowMessage::NextArrival
                | FlowMessage::Accept
                | FlowMessage::Decline
                | FlowMessage::Offer
                | FlowMessage::Withdraw
                // M6's status, offers, decisions and condition texts move no unit
                // and state no state.
                | FlowMessage::Status(_)
                | FlowMessage::DispatchDecision(_)
                | FlowMessage::EdgeCondition { .. }
                | FlowMessage::Pick
                // A calendar's timers, messages and names state nothing (ADR-0037 §6).
                | FlowMessage::CalendarTick
                | FlowMessage::OffBegins
                | FlowMessage::OffEnds
                | FlowMessage::ShiftName { .. }
                // A planned stop's messages, edges and names state nothing either;
                // the calendar's state says it (ADR-0041 §7).
                | FlowMessage::StopBegins
                | FlowMessage::StopEnds
                | FlowMessage::PlannedStopEdge { .. }
                | FlowMessage::PlannedStopName { .. }
                // What a Line and its stations tell each other states nothing, but for
                // whether a unit waits to enter; the Line's notes do (ADR-0057 §7).
                | FlowMessage::TaktOver
                | FlowMessage::ExitOpen { .. }
                | FlowMessage::Advance
                | FlowMessage::SetupWanted { .. }
                | FlowMessage::SetupTogether(_)
                | FlowMessage::SetupOver
                | FlowMessage::StartWork
                // A stop of a station states something when it takes a step (ADR-0067 §5).
                | FlowMessage::StopDue
                | FlowMessage::StopOver
                | FlowMessage::StationStopName { .. }
                // Who goes where is said by what each person does (ADR-0068 §6).
                | FlowMessage::PeopleDue
                | FlowMessage::PersonGoes { .. }
                | FlowMessage::PeopleReturn { .. }
                | FlowMessage::WalkOver { .. }
                | FlowMessage::PersonArrived { .. }
                | FlowMessage::PeopleLeft { .. }
                | FlowMessage::GroupWorks { .. }
                | FlowMessage::PresenceDue
                | FlowMessage::PeopleThere { .. }
                | FlowMessage::Equipment(
                    EquipmentMessage::Wanted { .. }
                    | EquipmentMessage::NotWanted { .. }
                    | EquipmentMessage::Due
                    | EquipmentMessage::Goes { .. }
                    | EquipmentMessage::Given { .. }
                    | EquipmentMessage::WorkOver { .. }
                    | EquipmentMessage::PartOf { .. }
                    | EquipmentMessage::Move { .. }
                    | EquipmentMessage::Comes { .. }
                    | EquipmentMessage::ReturnOver { .. }
                    | EquipmentMessage::Freed
                    | EquipmentMessage::HasAtStart { .. },
                ) => vec![],
                FlowMessage::PeopleWanted { .. } => {
                    vec!["Wants { task: Some(Setup) }".to_owned()]
                }
                FlowMessage::PeopleReleased { .. } => vec!["Wants { task: None }".to_owned()],
                FlowMessage::PersonState(_) => vec![
                    "Person { person: 1, state: \"busy\", at: Some((2, Setup)) }".to_owned(),
                ],
                // Where each piece is, and who has it (ADR-0069 §6).
                FlowMessage::Equipment(EquipmentMessage::State(_)) => {
                    vec!["Piece { piece: 1, state: \"held\", item: Some(3) }".to_owned()]
                }
                FlowMessage::StationStop { .. } => {
                    vec!["Stop { stop: 1, step: Begins }".to_owned()]
                }
                FlowMessage::StationReport(_) => vec!["Entry { waits: true }".to_owned()],
                // A cycle begins, and a line's takt (ADR-0061 §7).
                FlowMessage::CycleStarted { .. } => {
                    vec!["Started { item: 3, work: Some(SimDuration(7)) }".to_owned()]
                }
                FlowMessage::TaktStarted => vec!["TaktStarted".to_owned()],
                FlowMessage::LineState(_) => {
                    vec!["State { name: \"overrun\", in_progress: 0 }".to_owned()]
                }
                FlowMessage::LineStop { .. } => {
                    vec!["HeldUp { by: 2, begins: true }".to_owned()]
                }
                // An offer and a routing decision name their unit (ADR-0033 §2).
                FlowMessage::OfferOf(_) => vec!["About { item: 2 }".to_owned()],
                FlowMessage::RouteDecision(_) => vec!["About { item: 3 }".to_owned()],
                FlowMessage::CalendarState(_) => {
                    vec![
                        "State { name: \"break\", in_progress: 0 }".to_owned(),
                        "Shift { number: Some(1) }".to_owned(),
                    ]
                }
                // A cycle ended, and a changeover begins (ADR-0039 §8).
                FlowMessage::CycleDone { item } => {
                    vec![format!("Finished {{ item: {} }}", item.as_u64())]
                }
                FlowMessage::Changeover { .. } => vec![
                    "Change { dimension: \"variant\", from: 1, to: 4 }".to_owned(),
                ],
                // A part coming back on a loop states its variant, as an arrival does.
                FlowMessage::Arrive(_) | FlowMessage::Return(_) => {
                    vec!["Class { dimension: \"variant\", value: 4 }".to_owned()]
                }
                // What a unit at the start is (ADR-0076 §5).
                FlowMessage::AtStart { .. } => {
                    vec!["ClassOf { item: 3, dimension: \"variant\", value: 4 }".to_owned()]
                }
                FlowMessage::MachineState(_) => {
                    vec!["State { name: \"busy\", in_progress: 2 }".to_owned()]
                }
                // A held part is not in progress: `held` comes from the levels.
                FlowMessage::SourceState(_) => {
                    vec!["State { name: \"blocked\", in_progress: 0 }".to_owned()]
                }
                FlowMessage::VariantName { .. } => vec![
                    "ClassName { dimension: \"variant\", value: 4, name: \"basic\" }".to_owned(),
                ],
                FlowMessage::MaterialName { .. } => vec![
                    "ClassName { dimension: \"material\", value: 4, name: \"bolt\" }".to_owned(),
                ],
                // A new unit takes over from its main part (ADR-0054 §7).
                FlowMessage::Assembled { .. } => vec![
                    "Assembled { item: 5, main: 3, dimension: \"material\", value: 4 }"
                        .to_owned(),
                ],
                // Each piece takes over from its unit (ADR-0055 §2).
                FlowMessage::Pieces { .. } => vec![
                    "Assembled { item: 5, main: 3, dimension: \"material\", value: 4 }".to_owned(),
                    "Assembled { item: 6, main: 3, dimension: \"material\", value: 4 }".to_owned(),
                ],
                // A unit and its order, as a group (ADR-0056 §6).
                FlowMessage::OrderName { .. } => {
                    vec!["GroupName { group: 1, name: \"W10-1\" }".to_owned()]
                }
                FlowMessage::Released { .. } => {
                    vec!["Grouped { item: 3, group: 1 }".to_owned()]
                }
                // An outcome, with the item the record names (ADR-0035 §8).
                FlowMessage::InspectionDecision(_) => {
                    vec!["Outcome { name: \"scrap\", item: 5 }".to_owned()]
                }
            };
            (message, expected)
        })
        .collect()
}

#[test]
fn flow_reads_every_message() {
    for (message, expected) in every_message() {
        let mut facts = Vec::new();
        Flow::read_message(&message, &mut |fact: MessageFact<'_>| {
            facts.push(format!("{fact:?}"));
        });
        assert_eq!(facts, expected, "{message:?}");
    }
}

#[test]
fn states_match_the_enums() {
    let registry = standard().unwrap();
    let roles = registry.roles();
    let machine: Vec<&str> = MachineState::ALL.map(MachineState::as_str).to_vec();
    assert_eq!(roles.states("Machine"), machine);
    let source: Vec<&str> = SourceState::ALL.map(SourceState::as_str).to_vec();
    assert_eq!(roles.states("Source"), source);
    assert_eq!(
        roles.states("Operator"),
        ["busy", "walking", "free", "missing", "off"]
    );
    assert_eq!(roles.states("Equipment"), ["held", "returning", "free"]);
    assert_eq!(roles.states("Buffer"), [] as [&str; 0]);
    assert_eq!(roles.states("Sink"), [] as [&str; 0]);
    // `ALL` holds each state once, `off` last (ADR-0041 §5), so a new state must join
    // it: every code up to the last is in it.
    let mut codes: Vec<u8> = MachineState::ALL.iter().map(|s| s.code()).collect();
    codes.sort_unstable();
    assert_eq!(codes, (0..10).collect::<Vec<u8>>());
    assert_eq!(MachineState::from_code(10), None);
    let mut codes: Vec<u8> = SourceState::ALL.iter().map(|s| s.code()).collect();
    codes.sort_unstable();
    assert_eq!(codes, (0..4).collect::<Vec<u8>>());
    assert_eq!(SourceState::from_code(4), None);
}

/// A state belongs to a type: a type with its own states changes nothing another type
/// declares, whichever order they are registered in.
#[test]
fn a_new_state_changes_no_other_type() {
    #[derive(Debug)]
    struct Oven;
    impl taktsim_model::Encode for Oven {
        fn encode(&self) -> taktsim_model::Json {
            taktsim_model::Json::object([])
        }
    }
    impl taktsim_model::ComponentParams for Oven {
        const TYPE: &'static str = "Oven";
        const EXAMPLE: &'static str = "{id: oven, type: Oven}";
        fn decode(_: &mut taktsim_model::Fields<'_, '_>) -> Option<Self> {
            Some(Self)
        }
    }
    impl ComponentType<Flow> for Oven {
        const STATES: &'static [&'static str] = &["heating", "soaking"];
        const CREATION: Creation = Creation::InSystem;
        fn places(&self) -> u32 {
            4
        }
        fn build(
            &self,
            _: &taktsim_components::Wiring<'_, taktsim_components::FlowShared>,
        ) -> Result<Box<dyn taktsim_core::Component<FlowMessage>>, taktsim_components::BuildError>
        {
            Err(taktsim_components::BuildError::UnknownVariant {
                path: taktsim_model::FieldPath::default(),
                name: "never".to_owned(),
                declared: Vec::new(),
            })
        }
    }
    let before = standard().unwrap();
    let after = standard().unwrap().with::<Oven>().unwrap();
    for type_name in before.catalog().types() {
        assert_eq!(
            before.roles().states(type_name),
            after.roles().states(type_name),
            "{type_name}"
        );
        assert_eq!(
            before.roles().creation(type_name),
            after.roles().creation(type_name),
            "{type_name}"
        );
    }
    assert_eq!(after.roles().states("Oven"), ["heating", "soaking"]);
    assert_eq!(after.roles().creation("Oven"), Some(Creation::InSystem));
}

#[test]
fn what_each_standard_type_creates() {
    assert_eq!(
        <Source as ComponentType<Flow>>::CREATION,
        Creation::HeldUntilFirstMove
    );
    assert_eq!(<Sink as ComponentType<Flow>>::CREATION, Creation::Never);
    let roles = standard().unwrap();
    assert_eq!(roles.roles().creation("Machine"), Some(Creation::Never));
    assert_eq!(roles.roles().creation("Buffer"), Some(Creation::Never));
}

#[test]
fn the_standard_kpis_of_adr_0025() {
    let registry = standard().unwrap();
    let kpis: Vec<(&str, Kpi, Vec<String>)> = registry
        .kpis()
        .map(|(name, signature, kpi)| {
            let accepts = signature
                .accepts()
                .map(|set| set.iter().cloned().collect())
                .unwrap_or_default();
            (name, kpi, accepts)
        })
        .collect();
    let words = |list: &[&str]| list.iter().map(ToString::to_string).collect::<Vec<_>>();
    assert_eq!(
        kpis,
        [
            ("held", Kpi::AwaitingRelease, words(&["Source"])),
            // ADR-0035 §8.
            ("inspected", Kpi::Outcomes, words(&["Inspection"])),
            ("lead_time", Kpi::Transit, words(&["Sink"])),
            // ADR-0039 §4, §5.
            (
                "oee",
                Kpi::Oee,
                words(&["Assembly", "Inspection", "Machine", "Split"])
            ),
            // ADR-0056 §5: of the orders, so of no component.
            ("order_completion", Kpi::GroupCompletion, words(&[])),
            ("order_lateness", Kpi::GroupLateness, words(&[])),
            ("order_lead_time", Kpi::GroupLeadTime, words(&[])),
            ("order_on_time", Kpi::GroupsOnTime, words(&[])),
            ("order_on_time_in_full", Kpi::GroupsOnTimeInFull, words(&[])),
            ("order_scrapped", Kpi::GroupLosses, words(&[])),
            ("order_status", Kpi::GroupStatuses, words(&[])),
            ("outcome_shares", Kpi::OutcomeShares, words(&["Inspection"])),
            (
                "setup_share",
                Kpi::ChangeoverShare,
                words(&["Assembly", "Line", "Machine", "Split"])
            ),
            (
                "setups",
                Kpi::Changeovers,
                words(&["Assembly", "Line", "Machine", "Split"])
            ),
            (
                "state_shares",
                Kpi::StateShares,
                // ADR-0037 §8: a calendar's working, break and off.
                words(&[
                    "Assembly",
                    "Equipment",
                    "Inspection",
                    "Line",
                    "Machine",
                    "Operator",
                    "ShiftCalendar",
                    "Source",
                    "Split"
                ])
            ),
            // ADR-0057 §6.
            (
                "stop_length",
                Kpi::StopLengths,
                words(&["Assembly", "Inspection", "Machine", "Split"])
            ),
            (
                "stop_share",
                Kpi::HeldUpShare,
                words(&["Assembly", "Inspection", "Line", "Machine", "Split"])
            ),
            (
                "stops",
                Kpi::Stops,
                words(&["Assembly", "Inspection", "Machine", "Split"])
            ),
            ("throughput", Kpi::Deliveries, words(&["Sink"])),
            (
                "utilization",
                Kpi::InProgress,
                words(&["Assembly", "Inspection", "Machine", "Split"])
            ),
            (
                "wip",
                Kpi::Occupancy,
                words(&["Assembly", "Buffer", "Inspection", "Machine", "Split"])
            ),
        ]
    );
    let lone = Registry::<Flow>::new();
    assert_eq!(lone.kpis().count(), 0);
}

#[test]
fn a_kpi_name_is_refused_as_an_observable_name_would_be() {
    use taktsim_model::expr::{Arity, Signature, Type};
    let signature = Signature::new(Arity::Exactly(1), Type::Number);
    let refused = Registry::<Flow>::new().with_kpi("not a name", signature, Kpi::Occupancy);
    assert!(refused.is_err());
}

/// Every message has a name in `MESSAGES`, every name is distinct, and every
/// listed name is some message's (ADR-0033 §1).
#[test]
fn every_message_name_is_listed() {
    let names: Vec<&str> = every_message()
        .iter()
        .map(|(message, _)| Flow::message_name(message))
        .collect();
    for name in &names {
        assert!(Flow::MESSAGES.contains(name), "{name}");
    }
    let listed: std::collections::BTreeSet<&str> = Flow::MESSAGES.iter().copied().collect();
    assert_eq!(listed.len(), Flow::MESSAGES.len(), "the names are distinct");
    let given: std::collections::BTreeSet<&str> = names.into_iter().collect();
    assert_eq!(given, listed, "every listed name is some message's");
    // `every_message` has the newest one too: no message has the tag after its last.
    let tags = every_message()
        .into_iter()
        .map(|(message, _)| taktsim_trace::encode_message(&message).unwrap()[0]);
    let last = tags.max().unwrap();
    let e = taktsim_trace::decode_message::<FlowMessage>(&[last + 1]).unwrap_err();
    assert!(e.to_string().contains(&format!("0 to {last}")), "{e}");
    for name in Flow::MESSAGES {
        assert!(
            name.chars().all(|c| c.is_ascii_lowercase() || c == '_'),
            "{name} is in snake case"
        );
    }
}
