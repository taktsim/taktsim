//! Conservation through a component's ledger (ADR-0029): every violation the
//! full comparison of `held_items` catches (ADR-0018) is caught at the same
//! event with the same report, at a cost per item moved.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use proptest::prelude::*;
use taktsim_core::{
    Component, ComponentError, Context, Delivery, Disposal, Engine, EngineConfig, EngineError,
    ItemCounts, ItemId, Ledger, Message, NoTrace, RunError, RunLimits, Violation,
};
use taktsim_units::{SimDuration, SimTime};

#[derive(Debug, Clone)]
enum Msg {
    Make,
    Arrive,
    Release,
}

impl Message for Msg {}

/// A slip in what a station's own list holds; the engine's records stay right.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Slip {
    /// Keeps the arriving item twice.
    Twice,
    /// Receives the item and does not keep it.
    Forget,
    /// Sends an item on and keeps it.
    Keep,
    /// Keeps the arriving item and drops the first it kept.
    Lose,
    /// Keeps an item that was never created besides the arriving one.
    Foreign,
    /// Keeps the arriving item and again the last one it sent on.
    Old,
}

const SLIPS: [Slip; 6] = [
    Slip::Twice,
    Slip::Forget,
    Slip::Keep,
    Slip::Lose,
    Slip::Foreign,
    Slip::Old,
];

/// A list of items that writes every change in the ledger it is given, as the
/// standard components' containers do.
#[derive(Default)]
struct Kept(Vec<ItemId>);

impl Kept {
    fn push(&mut self, item: ItemId, ledger: &mut Ledger) {
        ledger.took(item);
        self.0.push(item);
    }

    fn take_first(&mut self, ledger: &mut Ledger) -> Option<ItemId> {
        if self.0.is_empty() {
            return None;
        }
        let item = self.0.remove(0);
        ledger.let_go(item);
        Some(item)
    }
}

/// How the checks of a run read what a component holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    /// Through its ledger.
    Ledger,
    /// Through `held_items` only: no ledger, as before ADR-0029.
    Full,
    /// Through both: a ledger and `Engine::check_in_full`.
    Both,
}

/// What a test reads off a run.
#[derive(Default, Clone)]
struct Probe {
    /// Calls of `held_items`.
    listed: Arc<AtomicUsize>,
    /// The most entries a ledger held at the end of a call.
    longest: Arc<AtomicUsize>,
}

/// Creates an item every `every` ns and sends it to `s0`, within the same
/// call: its ledger stays empty.
struct Maker {
    every: u64,
    ledger: Option<Ledger>,
}

impl Component<Msg> for Maker {
    fn start(&mut self, ctx: &mut Context<'_, Msg>) -> Result<(), ComponentError> {
        ctx.schedule(SimDuration::from_nanos(self.every), Msg::Make)?;
        Ok(())
    }

    fn handle(
        &mut self,
        _: Delivery<'_, Msg>,
        ctx: &mut Context<'_, Msg>,
    ) -> Result<(), ComponentError> {
        let item = ctx.create_item();
        ctx.transfer(item, ctx.lookup("s0")?, Msg::Arrive)?;
        ctx.schedule(SimDuration::from_nanos(self.every), Msg::Make)?;
        Ok(())
    }

    fn ledger(&mut self) -> Option<&mut Ledger> {
        self.ledger.as_mut()
    }
}

/// Holds each item for `hold` ns, then sends it to `next` or delivers it. At
/// its `slip.0`-th event it makes the slip.
struct Station {
    hold: u64,
    next: Option<String>,
    kept: Kept,
    ledger: Ledger,
    with_ledger: bool,
    slip: Option<(u64, Slip)>,
    events: u64,
    last_sent: Option<ItemId>,
    probe: Probe,
}

impl Station {
    fn new(
        hold: u64,
        next: Option<String>,
        mode: Mode,
        slip: Option<(u64, Slip)>,
        probe: Probe,
    ) -> Self {
        Self {
            hold,
            next,
            kept: Kept::default(),
            ledger: Ledger::new(),
            with_ledger: mode != Mode::Full,
            slip,
            events: 0,
            last_sent: None,
            probe,
        }
    }

    fn arrive(&mut self, item: ItemId, slip: Option<Slip>) {
        let ledger = &mut self.ledger;
        match slip {
            Some(Slip::Forget) => {}
            Some(Slip::Twice) => {
                self.kept.push(item, ledger);
                self.kept.push(item, ledger);
            }
            Some(Slip::Lose) => {
                self.kept.push(item, ledger);
                self.kept.take_first(ledger);
            }
            Some(Slip::Foreign) => {
                self.kept.push(item, ledger);
                self.kept.push(ItemId::from_raw(1 << 40), ledger);
            }
            Some(Slip::Old) => {
                self.kept.push(item, ledger);
                if let Some(old) = self.last_sent {
                    self.kept.push(old, ledger);
                }
            }
            Some(Slip::Keep) | None => self.kept.push(item, ledger),
        }
    }
}

impl Component<Msg> for Station {
    fn handle(
        &mut self,
        d: Delivery<'_, Msg>,
        ctx: &mut Context<'_, Msg>,
    ) -> Result<(), ComponentError> {
        self.events += 1;
        let slip = self
            .slip
            .filter(|(at, _)| *at == self.events)
            .map(|(_, slip)| slip);
        match (d.message, d.item) {
            (Msg::Arrive, Some(item)) => {
                ctx.receive(item)?;
                self.arrive(item, slip);
                ctx.schedule(SimDuration::from_nanos(self.hold), Msg::Release)?;
            }
            (Msg::Release, None) => {
                let item = if slip == Some(Slip::Keep) {
                    self.kept.0.first().copied()
                } else {
                    self.kept.take_first(&mut self.ledger)
                };
                if let Some(item) = item {
                    match &self.next {
                        Some(next) => ctx.transfer(item, ctx.lookup(next)?, Msg::Arrive)?,
                        None => ctx.dispose(item, Disposal::Delivered)?,
                    }
                    self.last_sent = Some(item);
                }
            }
            (other, item) => {
                return Err(ComponentError::Unexpected {
                    state: "running",
                    event: format!("{other:?} with {item:?}"),
                });
            }
        }
        self.probe
            .longest
            .fetch_max(self.ledger.len(), Ordering::Relaxed);
        Ok(())
    }

    fn held_items(&self, visit: &mut dyn FnMut(ItemId)) {
        self.probe.listed.fetch_add(1, Ordering::Relaxed);
        self.kept.0.iter().copied().for_each(visit);
    }

    fn ledger(&mut self) -> Option<&mut Ledger> {
        self.with_ledger.then_some(&mut self.ledger)
    }
}

/// A line of a maker and one station per hold.
struct Line {
    every: u64,
    holds: Vec<u64>,
    /// The station and its slip.
    slip: Option<(usize, u64, Slip)>,
    horizon: u64,
}

impl Line {
    #[allow(clippy::unwrap_used)] // test helper
    fn engine(&self, mode: Mode, checks: bool, probe: &Probe) -> Engine<Msg> {
        let config = EngineConfig::new(1);
        let config = if checks {
            config
        } else {
            config.without_checks()
        };
        let mut engine = Engine::new(config);
        if mode == Mode::Both {
            engine.check_in_full();
        }
        let maker = Maker {
            every: self.every,
            ledger: (mode != Mode::Full).then(Ledger::new),
        };
        engine.add_component("maker", Box::new(maker)).unwrap();
        for (i, &hold) in self.holds.iter().enumerate() {
            let next = (i + 1 < self.holds.len()).then(|| format!("s{}", i + 1));
            let slip = self
                .slip
                .filter(|(at, _, _)| *at == i)
                .map(|(_, event, slip)| (event, slip));
            let station = Station::new(hold, next, mode, slip, probe.clone());
            engine
                .add_component(&format!("s{i}"), Box::new(station))
                .unwrap();
        }
        engine
    }

    /// The counts after the run, or its error as text.
    fn run(&self, mode: Mode) -> Result<ItemCounts, String> {
        let mut engine = self.engine(mode, true, &Probe::default());
        engine
            .run(
                RunLimits::until(SimTime::from_nanos(self.horizon)),
                &mut NoTrace,
            )
            .map(|_| engine.item_counts())
            .map_err(|e: RunError| e.to_string())
    }
}

fn slipping(slip: Slip) -> Line {
    Line {
        every: 10,
        holds: vec![25, 5],
        slip: Some((0, 3, slip)),
        horizon: 1_000,
    }
}

#[test]
fn every_violation_the_full_list_catches_is_caught_through_the_ledger() {
    // Items arrive at s0 every 10 ns from 10 ns and leave 25 ns later, so its
    // third event is the arrival of item 2 at 30 ns, its fourth the release of
    // item 0 at 35 ns, and its fifth the arrival of item 3 at 40 ns.
    let expected = [
        (
            Slip::Twice,
            3,
            "at 0.00000003s, `s0`: conservation violated: it reports item 2 twice",
        ),
        (
            Slip::Forget,
            3,
            "at 0.00000003s, `s0`: conservation violated: it reports 2 parts, the engine records 3 parts",
        ),
        (
            Slip::Keep,
            4,
            "at 0.000000035s, `s0`: conservation violated: it reports item 0, which it does not hold",
        ),
        (
            Slip::Lose,
            3,
            "at 0.00000003s, `s0`: conservation violated: it reports 2 parts, the engine records 3 parts",
        ),
        (
            Slip::Foreign,
            3,
            "at 0.00000003s, `s0`: conservation violated: it reports item 1099511627776, which it does not hold",
        ),
        (
            Slip::Old,
            5,
            "at 0.00000004s, `s0`: conservation violated: it reports item 0, which it does not hold",
        ),
    ];
    for (slip, event, text) in expected {
        let mut line = slipping(slip);
        line.slip = Some((0, event, slip));
        for mode in [Mode::Ledger, Mode::Full, Mode::Both] {
            assert_eq!(line.run(mode).unwrap_err(), text, "{slip:?} in {mode:?}");
        }
    }
}

#[test]
fn a_ledger_that_lets_go_of_an_item_it_does_not_hold_is_caught() {
    // Written apart from the list, by hand: an entry no full list can show.
    struct Twice(Ledger);
    impl Component<Msg> for Twice {
        fn start(&mut self, ctx: &mut Context<'_, Msg>) -> Result<(), ComponentError> {
            let item = ctx.create_item();
            ctx.dispose(item, Disposal::Scrapped)?;
            self.0.let_go(item);
            Ok(())
        }
        fn handle(
            &mut self,
            _: Delivery<'_, Msg>,
            _: &mut Context<'_, Msg>,
        ) -> Result<(), ComponentError> {
            Ok(())
        }
        fn ledger(&mut self) -> Option<&mut Ledger> {
            Some(&mut self.0)
        }
    }
    let mut engine = Engine::new(EngineConfig::new(1));
    engine
        .add_component("twice", Box::new(Twice(Ledger::new())))
        .unwrap();
    let err = engine
        .run(RunLimits::until(SimTime::from_nanos(1)), &mut NoTrace)
        .unwrap_err();
    assert_eq!(
        err.to_string(),
        "at 0s, `twice`: conservation violated: its ledger lets go of item 0, which it does not hold"
    );
}

#[test]
fn a_ledger_not_written_by_its_structures_is_caught_only_in_full() {
    // The boundary ADR-0029 states: a ledger written beside the list instead of
    // by it can miss a change. `Engine::check_in_full` is how a package's tests
    // find that.
    struct Beside {
        items: Vec<ItemId>,
        ledger: Ledger,
    }
    impl Component<Msg> for Beside {
        fn start(&mut self, ctx: &mut Context<'_, Msg>) -> Result<(), ComponentError> {
            let item = ctx.create_item();
            self.ledger.took(item);
            // The list forgets it; the ledger does not know.
            Ok(())
        }
        fn handle(
            &mut self,
            _: Delivery<'_, Msg>,
            _: &mut Context<'_, Msg>,
        ) -> Result<(), ComponentError> {
            Ok(())
        }
        fn held_items(&self, visit: &mut dyn FnMut(ItemId)) {
            self.items.iter().copied().for_each(visit);
        }
        fn ledger(&mut self) -> Option<&mut Ledger> {
            Some(&mut self.ledger)
        }
    }
    let beside = || {
        Box::new(Beside {
            items: Vec::new(),
            ledger: Ledger::new(),
        })
    };
    let mut engine = Engine::new(EngineConfig::new(1));
    engine.add_component("beside", beside()).unwrap();
    assert!(
        engine
            .run(RunLimits::until(SimTime::from_nanos(1)), &mut NoTrace)
            .is_ok()
    );

    let mut engine = Engine::new(EngineConfig::new(1));
    engine.check_in_full();
    engine.add_component("beside", beside()).unwrap();
    let err = engine
        .run(RunLimits::until(SimTime::from_nanos(1)), &mut NoTrace)
        .unwrap_err();
    assert_eq!(
        err.to_string(),
        "at 0s, `beside`: conservation violated: it reports 0 parts, the engine records 1 parts"
    );
}

#[test]
fn a_component_with_a_ledger_is_never_asked_for_its_full_list() {
    // What makes the cost per item moved: the list is not read, however long.
    let line = Line {
        every: 1,
        holds: vec![1_000],
        slip: None,
        horizon: 2_000,
    };
    let count = |mode| {
        let probe = Probe::default();
        let mut engine = line.engine(mode, true, &probe);
        engine
            .run(
                RunLimits::until(SimTime::from_nanos(line.horizon)),
                &mut NoTrace,
            )
            .unwrap();
        (
            probe.listed.load(Ordering::Relaxed),
            probe.longest.load(Ordering::Relaxed),
        )
    };
    // Its start, 2,000 arrivals and 1,000 releases at s0, each checked once.
    assert_eq!(count(Mode::Ledger), (0, 1));
    assert_eq!(count(Mode::Full).0, 3_001);
    assert_eq!(count(Mode::Both).0, 3_001);
}

#[test]
fn a_run_without_checks_writes_nothing_in_ledgers() {
    let line = slipping(Slip::Lose);
    let probe = Probe::default();
    let mut engine = line.engine(Mode::Ledger, false, &probe);
    // Unchecked, the slip goes unnoticed, and the ledger stays empty.
    engine
        .run(
            RunLimits::until(SimTime::from_nanos(line.horizon)),
            &mut NoTrace,
        )
        .unwrap();
    assert_eq!(probe.longest.load(Ordering::Relaxed), 0);
    assert_eq!(probe.listed.load(Ordering::Relaxed), 0);
    // A component without a ledger is added as before.
    let mut engine = line.engine(Mode::Full, false, &probe);
    engine
        .run(
            RunLimits::until(SimTime::from_nanos(line.horizon)),
            &mut NoTrace,
        )
        .unwrap();
    assert_eq!(probe.listed.load(Ordering::Relaxed), 0);
}

#[test]
fn a_component_with_a_ledger_is_added_as_any_other() {
    // A taken id, and an addition after the start, fail as before, checked or not:
    // looking for a ledger to close comes after both.
    for checks in [true, false] {
        let line = slipping(Slip::Lose);
        let mut engine = line.engine(Mode::Ledger, checks, &Probe::default());
        let station = || Box::new(Station::new(1, None, Mode::Ledger, None, Probe::default()));
        assert_eq!(
            engine.add_component("s0", station()).unwrap_err(),
            EngineError::DuplicateComponent { name: "s0".into() }
        );
        engine
            .run(RunLimits::until(SimTime::from_nanos(1)), &mut NoTrace)
            .unwrap();
        assert_eq!(
            engine.add_component("late", station()).unwrap_err(),
            EngineError::AlreadyStarted {
                name: "late".into()
            }
        );
    }
}

#[test]
fn a_broken_invariant_is_reported_before_the_ledger_is_read() {
    // Its invariant fails and its ledger would too: the invariant comes first, as
    // before ADR-0029.
    struct Broken(Ledger);
    impl Component<Msg> for Broken {
        fn start(&mut self, ctx: &mut Context<'_, Msg>) -> Result<(), ComponentError> {
            let _ = ctx.create_item();
            self.0.let_go(ItemId::from_raw(7));
            Ok(())
        }
        fn handle(
            &mut self,
            _: Delivery<'_, Msg>,
            _: &mut Context<'_, Msg>,
        ) -> Result<(), ComponentError> {
            Ok(())
        }
        fn check_invariants(&self) -> Result<(), Violation> {
            Err(Violation {
                invariant: "never",
                detail: "broken".into(),
            })
        }
        fn ledger(&mut self) -> Option<&mut Ledger> {
            Some(&mut self.0)
        }
    }
    let mut engine = Engine::new(EngineConfig::new(1));
    engine
        .add_component("broken", Box::new(Broken(Ledger::new())))
        .unwrap();
    let err = engine
        .run(RunLimits::until(SimTime::from_nanos(1)), &mut NoTrace)
        .unwrap_err();
    assert!(matches!(err, RunError::Invariant { .. }), "{err}");
}

fn slip() -> impl Strategy<Value = Slip> {
    proptest::sample::select(SLIPS.to_vec())
}

proptest! {
    #[test]
    fn the_ledger_and_the_full_list_agree_on_any_line(
        every in 1_u64..30,
        holds in proptest::collection::vec(1_u64..120, 1..5),
        slip in proptest::option::of((0_usize..5, 1_u64..40, slip())),
        horizon in 0_u64..3_000,
    ) {
        let line = Line { every, holds, slip, horizon };
        let ledger = line.run(Mode::Ledger);
        prop_assert_eq!(&ledger, &line.run(Mode::Full));
        prop_assert_eq!(&ledger, &line.run(Mode::Both));
    }
}
