//! `taktsim compare` through the real binary (ADR-0036): the main tour's measured week
//! (`docs/try-it.md` step 5) as snapshots and its plant OEE (step 8), followed as a
//! reader does, and the table of B2, each malformed checks file, table and id with its
//! typed error, field path and exit code.

mod support;

#[path = "../../taktsim-model/tests/support/schema_checker.rs"]
mod schema_checker;

use schema_checker::Checker;
use support::pages::{Page, read, walk};
use support::{Dir, parse, repo};
use taktsim_model::Json;

/// A file of the measured week, `benchmarks/try-it/measured-week/`.
fn try_it(name: &str) -> String {
    read(&repo(&["benchmarks", "try-it", "measured-week", name]))
}

/// A folder with the measured week's three files.
fn folder() -> Dir {
    let dir = Dir::new();
    for name in ["line.yaml", "line.checks.yaml", "week.csv"] {
        dir.write(name, &try_it(name));
    }
    dir
}

/// Runs `line.yaml` here with `seeds`, giving the experiment id.
#[allow(clippy::unwrap_used)] // Test helper.
fn experiment(dir: &Dir, seeds: &str) -> String {
    let outcome = dir.taktsim(&["run", "line.yaml", "--seed", seeds, "--format", "json"]);
    assert_eq!(outcome.code, 0, "{}", outcome.stderr);
    outcome.json()["experiment_id"].as_str().unwrap().to_owned()
}

/// Tour step 8: the OEE table shown; the plant's reported OEE of the welder differs
/// from the model's while its availability agrees, and the comparison states the
/// ideal time it assumes; with the rated time the page gives, the welder's row is the
/// one shown and the comparison passes (ADR-0039 §10). The walk runs the page's
/// commands and finds each line it shows.
#[test]
#[allow(clippy::unwrap_used)] // A test.
fn tour_8_the_oee_and_the_plants_own_figure() {
    let step = Page::Tour.step(8);
    let walk = walk(&step);
    let rated = walk.output("taktsim compare");
    let ran = &walk.ran;
    assert_eq!(ran.len(), 4, "{ran:?}");
    let run = &ran[0].outcome.stdout;
    // The page's reading of where the time went: `cut` is idle 35 % of the time.
    assert!(
        run.contains("\n  cut     working 61 % · idle 35 % · "),
        "{run}"
    );
    assert!(step.prose().contains("`cut` is idle 35 % of the time"));
    // The notes say why performance is about 100 %, and no line names a lowest factor
    // as if it limited the line (ADR-0049 §9).
    assert!(
        run.contains("No ideal cycle time is stated for cut and weld"),
        "{run}"
    );
    assert!(!run.contains("Lowest factor"), "{run}");
    let first = &ran[1].outcome;
    assert_eq!(first.code, 5);
    // The view says why the welder's OEE is high, in the words the page quotes, and
    // prints nothing on stderr (ADR-0049 §5).
    let ideal_note = "No ideal cycle time is stated for weld";
    assert!(first.stdout.contains(ideal_note), "{}", first.stdout);
    assert!(step.prose().contains(ideal_note), "{}", step.prose());
    assert_eq!(first.stderr, "");
    // `--details` has the technical line, in the document's units.
    let details = walk.dir.taktsim(&[
        "compare",
        &walk.experiments[0],
        "oee.csv",
        "--checks",
        "oee.checks.yaml",
        "--details",
    ]);
    assert!(
        details
            .stdout
            .contains("oee(weld) availability: model 0.682816, measured 0.683600 share"),
        "{}",
        details.stdout
    );
    // The assumptions say the reason, without the decision record the JSON names
    // (ADR-0049 §6, issue #172).
    assert!(
        details.stdout.contains(
            "  - the ideal time of weld is its mean cycle time, so performance is about 1 by construction\n"
        ),
        "{}",
        details.stdout
    );
    assert!(!details.stdout.contains("ADR-"), "{}", details.stdout);
    // An agent loses nothing: the document states the assumption, with its reference.
    let ideal_line =
        "the ideal time of weld is its mean cycle time, so performance is about 1 by construction";
    let json = walk.dir.taktsim(&[
        "compare",
        &walk.experiments[0],
        "oee.csv",
        "--checks",
        "oee.checks.yaml",
        "--format",
        "json",
    ]);
    let assumes = json.json()["error_rate"]["assumes"].clone();
    let assumes = assumes.as_array().unwrap();
    assert!(
        assumes
            .iter()
            .any(|a| a.as_str().unwrap().starts_with(ideal_line)),
        "{assumes:?}"
    );
    // With the rated time, the comparison's first line is the one shown.
    assert_eq!(rated.code, 0, "{}", rated.stderr);
    assert!(
        rated.stdout.starts_with(
            "Nothing in the data contradicts the model, but the data are too few to tell for 2 of 2 values.\n"
        ),
        "{}",
        rated.stdout
    );
    // An ideal time above the mean is refused: performance would exceed 100 %.
    let above = walk.dir.taktsim(&[
        "validate",
        "line.yaml",
        "--set",
        "components.weld.ideal_cycle_time=50s",
        "--format",
        "json",
    ]);
    assert_eq!(above.code, 1);
    assert_eq!(above.lines()[0]["type"], "model.not_allowed");
}

/// Tour step 5: the week names the welder's share waiting for parts; with the
/// welder's time the page gives, it passes, and the values the week cannot show within
/// their thresholds are under "can't tell yet", with no warning repeated on stderr
/// (ADR-0049); the JSON keeps a warning for each. The walk runs the page's commands and
/// finds each line it shows.
#[test]
#[allow(clippy::unwrap_used)] // A test.
fn tour_5_compare_the_model_with_a_week_measured_on_the_line() {
    let walk = walk(&Page::Tour.step(5));
    let compares: Vec<_> = walk
        .ran
        .iter()
        .filter(|r| r.line.starts_with("taktsim compare"))
        .map(|r| &r.outcome)
        .collect();
    assert_eq!(compares.len(), 2);
    let (before, after) = (compares[0], compares[1]);
    assert_eq!(before.code, 5, "{}", before.stderr);
    // The answer first, then the one value that does not match: the welder's share
    // waiting for parts (ADR-0049 §1, §4).
    assert!(
        before
            .stdout
            .starts_with("The model does not match the data on 1 of 7 values.\n\nDoesn't match\n  weld   waiting for parts "),
        "{}",
        before.stdout
    );
    // Nothing is said twice: the warnings are in the view, not again on stderr.
    assert_eq!(before.stderr, "");
    insta::assert_snapshot!("compare_try_it_before", walk.dir.masked(before));
    assert_eq!(after.code, 0, "{}", after.stderr);
    assert!(
        after
            .stdout
            .starts_with("Nothing in the data contradicts the model, but "),
        "{}",
        after.stdout
    );
    assert_eq!(after.stderr, "");
    insta::assert_snapshot!("compare_try_it_after", walk.dir.masked(after));
    // `--details` adds the technical lines to the same view: the metric's name, the
    // document's units, the gap's interval and what more data would do.
    let mut args = walk
        .ran
        .iter()
        .rfind(|r| r.line.starts_with("taktsim compare"))
        .unwrap()
        .args
        .clone();
    args.push("--details".to_owned());
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let details = walk.dir.taktsim(&args);
    assert_eq!(details.code, 0, "{}", details.stderr);
    assert!(details.stdout.starts_with(&after.stdout.replace(
        "\nEvery interval, what more data would do, and what the comparison assumes: --details\n",
        "",
    )), "{}", details.stdout);
    insta::assert_snapshot!("compare_try_it_after_details", walk.dir.masked(&details));

    // The welder's time set with `--set` is the file edited the same way.
    let dir = folder();
    dir.write(
        "line.yaml",
        &try_it("line.yaml").replace("mean: 45s", "mean: 55s"),
    );
    let id = experiment(&dir, "1..10");
    assert_eq!(&id, walk.experiments.last().unwrap());

    let json = dir.taktsim(&[
        "compare",
        &id,
        "week.csv",
        "--checks",
        "line.checks.yaml",
        "--format",
        "json",
    ]);
    assert_eq!(json.code, 0);
    // `--details` changes only the text: the JSON and its stderr are the same bytes.
    let detailed = dir.taktsim(&[
        "compare",
        &id,
        "week.csv",
        "--checks",
        "line.checks.yaml",
        "--format",
        "json",
        "--details",
    ]);
    assert_eq!(
        (&detailed.stdout, &detailed.stderr, detailed.code),
        (&json.stdout, &json.stderr, json.code)
    );
    let document = json.json();
    assert_eq!(document["format"], "taktsim-comparison/2");
    assert_eq!(document["passed"], true);
    let warnings = json.lines();
    assert_ne!(warnings.len(), 0);
    for line in &warnings {
        assert_eq!(line["kind"], "warning");
        assert_eq!(line["type"], "compare.not_shown_within");
    }
}

/// The four sample lines of the measured week, saved as `week.csv` (the header and
/// three readings within the first three minutes of Monday): the view says once, after
/// the answer, that the data cover only part of the time compared, with the facts; the
/// JSON gives them as fields of a `compare.beyond_readings` warning, also on stderr
/// (ADR-0051); and the one shift with readings is left out, so no value says that the
/// model is wrong (ADR-0052 §2). The whole week says nothing of the kind.
#[test]
#[allow(clippy::unwrap_used)] // A test.
fn four_lines_of_the_week_say_how_little_they_cover() {
    let dir = folder();
    let week = try_it("week.csv");
    let four: Vec<&str> = week.lines().take(4).collect();
    dir.write("week.csv", &format!("{}\n", four.join("\n")));
    let id = experiment(&dir, "1..10");
    let args = ["compare", &id, "week.csv", "--checks", "line.checks.yaml"];

    let text = dir.taktsim(&args);
    assert_eq!(text.code, 5, "{}", text.stderr);
    assert_eq!(text.stderr, "");
    let statement = "The data cover only part of the time compared: their readings run from 2026-03-02 06:00 to 06:02, the comparison from 2026-03-02 06:00 to 2026-03-06 14:00. 4 of the 5 periods have no readings and are left out. Of the 8 h left, 7 h 58 min come after the last reading. That is more than twice the longest time between two readings, 1 min 28 s, so 1 period more is left out.";
    assert!(
        text.stdout.starts_with(&format!(
            "1 of 7 values could not be checked, and the data are too few to check 6, so the comparison does not pass.\n\n{statement}\n\nCouldn't check\n"
        )),
        "{}",
        text.stdout
    );
    assert_eq!(text.stdout.matches("cover only part").count(), 1);
    assert!(!text.stdout.contains("ADR-"), "{}", text.stdout);

    let json = dir.taktsim(&[&args[..], &["--format", "json"]].concat());
    assert_eq!(json.code, 5);
    let document = json.json();
    assert_eq!(
        document["counts"],
        parse(r#"{"agrees": 0, "cannot_tell_yet": 6, "differs": 0, "not_judged": 1}"#)
    );
    assert_eq!(
        document["failed_because"],
        parse(r#"["not_judged", "readings_fall_short"]"#)
    );
    assert_eq!(
        document["against"]["observations"]["readings"],
        Json::Integer(0)
    );
    let warnings = document["warnings"].as_array().unwrap();
    let beyond: Vec<_> = warnings
        .iter()
        .filter(|w| w["type"] == "compare.beyond_readings")
        .collect();
    assert_eq!(beyond.len(), 1, "{warnings:?}");
    let coverage = &beyond[0]["coverage"];
    assert_eq!(
        coverage,
        &parse(
            r#"{
            "readings": 3,
            "first": "2026-03-02T06:00:00+01:00",
            "last": "2026-03-02T06:02:23.656955302+01:00",
            "time_compared": 28800.0,
            "before_first": 0.0,
            "after_last": 28656.343044698,
            "longest_between": 87.662385568,
            "periods_compared": 5,
            "periods_without_readings": [1, 2, 3, 4],
            "periods_left_out": [0],
            "checks_affected": [
                {"index": 0, "metric": "throughput(sink)",
                 "data": {"entity": "Line 1", "signal": "good", "kind": "events"}},
                {"index": 1, "metric": "state_shares(weld)",
                 "data": {"entity": "Weld", "signal": "state", "kind": "held"}}
            ],
            "wanted": {"from": "2026-03-02T06:00:00+01:00", "to": "2026-03-06T14:00:00+01:00"}
        }"#
        )
    );
    assert_eq!(beyond[0]["path"], "observations");
    assert_eq!(
        beyond[0]["example"],
        "readings from 2026-03-02T06:00:00+01:00 to 2026-03-06T14:00:00+01:00"
    );
    // stderr carries the same warning, as a line of its own.
    let lines = json.lines();
    assert!(
        lines
            .iter()
            .any(|l| l["type"] == "compare.beyond_readings" && l["coverage"] == *coverage),
        "{lines:?}"
    );

    // The whole week reaches across the time compared: nothing is said.
    dir.write("week.csv", &week);
    let whole = dir.taktsim(&[&args[..], &["--format", "json"]].concat());
    assert_eq!(whole.code, 5);
    assert!(
        !whole.stdout.contains("beyond_readings") && !whole.stderr.contains("beyond_readings"),
        "{}",
        whole.stdout
    );
    let whole_text = dir.taktsim(&args);
    assert!(!whole_text.stdout.contains("cover only part"));
}

/// The measured week's comparison of `csv` under its checks, as JSON, against ten runs
/// of its model: the document, and whether it gives `compare.beyond_readings`.
#[allow(clippy::unwrap_used)] // Test helper.
fn week_as(csv: &str) -> (taktsim_model::Json, bool) {
    let dir = folder();
    dir.write("week.csv", csv);
    let id = experiment(&dir, "1..10");
    let json = dir.taktsim(&[
        "compare",
        &id,
        "week.csv",
        "--checks",
        "line.checks.yaml",
        "--format",
        "json",
    ]);
    assert!(json.code == 0 || json.code == 5, "{}", json.stderr);
    let said = json.stdout.contains("compare.beyond_readings");
    (json.json(), said)
}

/// The rows of `csv` whose instant, to the minute, is not in `[from, to)`.
fn without(csv: &str, from: &str, to: &str) -> String {
    let mut kept = String::new();
    for line in csv.lines().filter(|line| {
        let minute = line.get(..16).unwrap_or("");
        line.starts_with("timestamp") || !(from..to).contains(&minute)
    }) {
        kept.push_str(line);
        kept.push('\n');
    }
    kept
}

/// Readings sparse everywhere, which reach across the time compared, so that no warning
/// is given (ADR-0051 §7): two rows, the first state at Monday 06:00 and the last good
/// part on Friday at 13:59. They answered with full confidence; now they are too few
/// (ADR-0052 §2, rule 2): each value keeps its gap, without an interval, and counts
/// towards no error rate.
#[test]
#[allow(clippy::unwrap_used)] // A test.
fn two_readings_far_apart_are_too_few() {
    let (document, said) = week_as(
        "timestamp,entity,signal,value,unit\n\
         2026-03-02T06:00:00+01:00,Weld,state,3,1\n\
         2026-03-06T13:59:18.545616113+01:00,Line 1,good,1,parts\n",
    );
    assert!(!said);
    assert_eq!(
        document["counts"],
        parse(r#"{"agrees": 0, "cannot_tell_yet": 6, "differs": 0, "not_judged": 1}"#)
    );
    assert_eq!(document["passed"], false);
    assert_eq!(
        document["failed_because"],
        parse(r#"["not_judged", "too_few_readings"]"#)
    );
    assert_eq!(document["error_rate"]["judged"], Json::Integer(0));
    assert_eq!(
        document["against"]["observations"]["readings"],
        Json::Integer(2)
    );
    let few: Vec<&Json> = document["checks"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c["reason"] == "too_few_readings")
        .collect();
    assert_eq!(few.len(), 6);
    for value in few {
        assert_ne!(value["gap"]["value"], Json::Null, "{value}");
        assert_eq!(value["gap"]["half_width"], Json::Null, "{value}");
        assert_eq!(
            value["next_step"]["needs"],
            parse(r#"["more_readings", "more_periods"]"#)
        );
    }
}

/// One state row at 06:00 on each of the five days: after the last reading come 8 h,
/// equal to the longest gap between two readings, so no warning is given (ADR-0051 §7);
/// five readings are too few all the same (ADR-0052 §2, rule 2).
#[test]
fn one_reading_a_day_is_too_few() {
    let csv: String = std::iter::once("timestamp,entity,signal,value,unit\n".to_owned())
        .chain((2..=6).map(|day| format!("2026-03-0{day}T06:00:00+01:00,Weld,state,1,1\n")))
        .collect();
    let (document, said) = week_as(&csv);
    assert!(!said);
    assert_eq!(document["counts"]["differs"], Json::Integer(0));
    assert_eq!(document["counts"]["agrees"], Json::Integer(0));
    assert_eq!(
        document["against"]["observations"]["readings"],
        Json::Integer(5)
    );
}

/// A blind spot, pinned as it is (ADR-0051 §7): a breakdown of 4 h 30 min without a row
/// on Wednesday is the longest gap between readings, so the file cut at Friday 11:00,
/// 3 h short, says nothing. Cut the same way without the breakdown, it is said.
#[test]
fn blind_spot_a_long_breakdown_hides_a_cut() {
    let week = try_it("week.csv");
    let (_, said) = week_as(&without(&week, "2026-03-06T11:00", "9999"));
    assert!(said, "a cut of 3 h, against gaps of minutes, is said");
    let breakdown = without(&week, "2026-03-04T08:00", "2026-03-04T12:30").replacen(
        "\n2026-03-04T12:30",
        "\n2026-03-04T08:00:00+01:00,Weld,state,5,1\n2026-03-04T12:30",
        1,
    );
    // The state goes to 5 at 08:00 and the next row of any kind is at 12:30.
    assert_eq!(
        breakdown
            .matches("\n2026-03-04T08:00:00+01:00,Weld,state,5,1\n2026-03-04T12:30")
            .count(),
        1
    );
    let both = without(&breakdown, "2026-03-06T11:00", "9999");
    let (_, said) = week_as(&both);
    assert!(!said);
}

/// Keeps only `keys` of an object; a key it lacks is no matter.
#[allow(clippy::panic)] // Test helper.
fn keep(value: &mut Json, keys: &[&str]) {
    let Json::Object(map) = value else {
        panic!("not an object: {value}");
    };
    map.retain(|key, _| keys.contains(&key.as_str()));
}

/// The entry at `key`, to change, if there is one.
#[allow(clippy::panic)] // Test helper.
fn at<'a>(value: &'a mut Json, key: &str) -> Option<&'a mut Json> {
    let Json::Object(map) = value else {
        panic!("not an object: {value}");
    };
    map.get_mut(key)
}

/// The part of a `compare` document its summary is, written out from ADR-0052 §1 and
/// not from the code.
#[allow(clippy::unwrap_used)] // Test helper.
fn part_of_a_comparison(full: &Json) -> Json {
    let mut part = full.clone();
    keep(
        &mut part,
        &[
            "format",
            "passed",
            "failed_because",
            "compared",
            "against",
            "checks",
            "counts",
            "gaps_beyond_threshold",
            "error_rate",
            "score",
            "warnings",
        ],
    );
    *at(&mut part, "format").unwrap() = Json::from("taktsim-comparison-summary/1");
    let compared = at(&mut part, "compared").unwrap();
    keep(
        compared,
        &[
            "id",
            "complete",
            "stop_reason",
            "replications",
            "provenance",
        ],
    );
    keep(at(compared, "provenance").unwrap(), &["model_hash"]);
    let observations = at(at(&mut part, "against").unwrap(), "observations").unwrap();
    keep(observations, &["rows", "used", "unused", "readings"]);
    keep(at(&mut part, "error_rate").unwrap(), &["stated", "judged"]);
    if let Some(Json::Array(values)) = at(&mut part, "checks") {
        for value in values {
            keep(
                value,
                &[
                    "metric",
                    "data",
                    "row",
                    "unit",
                    "simulated",
                    "measured",
                    "gap",
                    "threshold",
                    "score",
                    "verdict",
                    "reason",
                    "gap_beyond_threshold",
                    "next_step",
                ],
            );
            for side in ["simulated", "measured"] {
                keep(at(value, side).unwrap(), &["value"]);
            }
            if let Some(gap) = at(value, "gap") {
                keep(gap, &["value", "lower", "upper"]);
            }
        }
    }
    // A value not shown within says so itself, with its next step.
    let mut left = false;
    if let Some(Json::Array(warnings)) = at(&mut part, "warnings") {
        warnings.retain(|w| w["type"] != "compare.not_shown_within");
        for warning in &mut *warnings {
            keep(
                warning,
                &["kind", "type", "path", "message", "coverage", "check"],
            );
        }
        left = !warnings.is_empty();
    }
    if !left {
        keep(
            &mut part,
            &[
                "format",
                "passed",
                "failed_because",
                "compared",
                "against",
                "checks",
                "counts",
                "gaps_beyond_threshold",
                "error_rate",
                "score",
            ],
        );
    }
    part
}

/// C13 and C14 for `compare`: its summary is the stated part of its document, for the
/// whole week, a file that stops early and one with too few readings; it has the same
/// exit code, its size does not grow with the seeds, and stderr repeats nothing.
#[test]
#[allow(clippy::unwrap_used)] // A test.
fn a_comparisons_summary_is_the_stated_part_of_its_document() {
    let dir = folder();
    let schema = dir.taktsim(&["schema", "comparison-summary"]).json();
    let checker = Checker { root: &schema };
    let week = try_it("week.csv");
    let four: Vec<&str> = week.lines().take(4).collect();
    let few: Vec<&str> = week.lines().step_by(4000).collect();
    let files = [
        week.clone(),
        format!("{}\n", four.join("\n")),
        format!("{}\n", few.join("\n")),
        without(&week, "2026-03-06T11:00", "9999"),
    ];
    let ids = [experiment(&dir, "1..10"), experiment(&dir, "1..60")];
    for csv in &files {
        dir.write("week.csv", csv);
        let mut sizes = Vec::new();
        for id in &ids {
            let args = ["compare", id, "week.csv", "--checks", "line.checks.yaml"];
            let full = dir.taktsim(&[&args[..], &["--format", "json"]].concat());
            let short = dir.taktsim(&[&args[..], &["--format", "json-summary"]].concat());
            assert_eq!((full.code, short.code), (5, 5), "{}", short.stderr);
            assert_eq!(short.stderr, "");
            let summary = short.json();
            assert_eq!(summary, part_of_a_comparison(&full.json()));
            assert!(checker.valid(&schema, &summary), "{summary}");
            assert!(short.stdout.len() < 15_000, "{}", short.stdout.len());
            let longest = short.stdout.lines().map(str::len).max().unwrap();
            assert!(longest < 2_500, "{longest}");
            sizes.push(short.stdout.len());
        }
        // The verdicts, and so the advice, may differ with six times the seeds.
        assert!(sizes[0].abs_diff(sizes[1]) < 1_000, "{sizes:?}");
    }
}

/// C16 for the advice of `compare`: each value's `next_step.run_arguments`, followed as
/// it stands, is accepted by `run`, gives a new experiment with the seeds it names, and
/// `compare` takes it.
#[test]
#[allow(clippy::unwrap_used)] // A test.
fn every_advice_on_more_seeds_is_accepted_when_followed() {
    let dir = folder();
    let set = [
        "--set",
        "components.weld.cycle_time={dist: normal, mean: 55s, sd: 5s}",
    ];
    // Wider thresholds: three seeds are too few to show one value within, and a fourth
    // would do.
    let checks = try_it("line.checks.yaml").replace("relative: 5%", "relative: 10%");
    let checks = checks.replace("absolute: 5%", "absolute: 8%");
    dir.write("wider.checks.yaml", &checks);
    // Down to one seed, which has no spread.
    let mut followed = std::collections::BTreeSet::new();
    for seeds in ["1..10", "1..3", "1..2", "1"] {
        let ran = dir.taktsim(
            &[
                &["run", "line.yaml", "--seed", seeds, "--format", "json"][..],
                &set,
            ]
            .concat(),
        );
        let id = ran.json()["experiment_id"].as_str().unwrap().to_owned();
        let compared = |checks: &str| {
            let args = ["compare", &id, "week.csv", "--checks", checks];
            dir.taktsim(&[&args[..], &["--format", "json-summary"]].concat())
                .json()
        };
        let documents = [compared("line.checks.yaml"), compared("wider.checks.yaml")];
        for value in documents
            .iter()
            .flat_map(|d| d["checks"].as_array().unwrap())
        {
            let step = &value["next_step"];
            let wants = value["verdict"] == "cannot_tell_yet" || value["verdict"] == "not_judged";
            assert_eq!(step.as_object().is_some(), wants, "{value}");
            if let Some(arguments) = step["run_arguments"].as_array() {
                let arguments: Vec<String> = arguments
                    .iter()
                    .map(|a| a.as_str().unwrap().to_owned())
                    .collect();
                followed.insert(arguments);
            }
        }
    }
    assert!(followed.len() > 1, "{followed:?}");
    for arguments in &followed {
        let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
        let ran = dir.taktsim(
            &[
                &["run", "line.yaml", "--format", "json"][..],
                &set,
                &arguments,
            ]
            .concat(),
        );
        assert_eq!(ran.code, 0, "{arguments:?}: {}", ran.stderr);
        let count: usize = arguments[1].strip_prefix("1..").unwrap().parse().unwrap();
        assert_eq!(ran.json()["runs"].as_array().unwrap().len(), count);
    }
}

/// One row of B2: the files changed, the arguments after `compare`, and what is
/// expected.
struct Case {
    name: &'static str,
    files: &'static [(&'static str, &'static str, &'static str)],
    args: &'static [&'static str],
    error: &'static str,
    path: &'static str,
    exit: i32,
}

/// `{id}` in an argument stands for the experiment's id.
const CASES: &[Case] = &[
    Case {
        name: "a checks file of another format",
        files: &[("line.checks.yaml", "taktsim-checks/1", "taktsim-checks/2")],
        args: &["{id}", "week.csv", "--checks", "line.checks.yaml"],
        error: "checks.unsupported_format",
        path: "format",
        exit: 1,
    },
    Case {
        name: "an unknown key",
        files: &[("line.checks.yaml", "periods:", "periodz:")],
        args: &["{id}", "week.csv", "--checks", "line.checks.yaml"],
        error: "checks.unknown_field",
        path: "periodz",
        exit: 1,
    },
    Case {
        name: "a metric that cannot be compared",
        files: &[(
            "line.checks.yaml",
            "metric: throughput(sink)",
            "metric: utilization(weld)",
        )],
        args: &["{id}", "week.csv", "--checks", "line.checks.yaml"],
        error: "checks.not_comparable",
        path: "checks[0].metric",
        exit: 1,
    },
    Case {
        name: "an unknown component",
        files: &[(
            "line.checks.yaml",
            "metric: throughput(sink)",
            "metric: throughput(sinq)",
        )],
        args: &["{id}", "week.csv", "--checks", "line.checks.yaml"],
        error: "checks.unknown_component",
        path: "checks[0].metric",
        exit: 1,
    },
    Case {
        name: "an unknown state",
        files: &[("line.checks.yaml", "\"2\": idle", "\"2\": asleep")],
        args: &["{id}", "week.csv", "--checks", "line.checks.yaml"],
        error: "checks.unknown_state",
        path: "checks[1].states[\"2\"]",
        exit: 1,
    },
    Case {
        name: "states read as events",
        files: &[(
            "line.checks.yaml",
            "signal: state, kind: held",
            "signal: state, kind: events",
        )],
        args: &["{id}", "week.csv", "--checks", "line.checks.yaml"],
        error: "checks.not_allowed",
        path: "checks[1].data.kind",
        exit: 1,
    },
    Case {
        name: "a period shorter than the horizon",
        files: &[("line.checks.yaml", "every: 24h", "every: 1h")],
        args: &["{id}", "week.csv", "--checks", "line.checks.yaml"],
        error: "checks.periods",
        path: "periods.every",
        exit: 1,
    },
    Case {
        name: "an except out of range",
        files: &[("line.checks.yaml", "count: 5}", "count: 5, except: [5]}")],
        args: &["{id}", "week.csv", "--checks", "line.checks.yaml"],
        error: "checks.periods",
        path: "periods.except[0]",
        exit: 1,
    },
    Case {
        name: "no checks file",
        files: &[],
        args: &["{id}", "week.csv", "--checks", "missing.yaml"],
        error: "checks.io",
        path: "--checks",
        exit: 7,
    },
    Case {
        name: "a table with another header",
        files: &[("week.csv", "timestamp,entity", "time,entity")],
        args: &["{id}", "week.csv", "--checks", "line.checks.yaml"],
        error: "observations.unknown_column",
        path: "observations[1].field 1",
        exit: 1,
    },
    Case {
        name: "a timestamp without its offset",
        files: &[(
            "week.csv",
            "2026-03-02T06:00:00+01:00,Weld",
            "2026-03-02T06:00:00,Weld",
        )],
        args: &["{id}", "week.csv", "--checks", "line.checks.yaml"],
        error: "observations.timestamp",
        path: "observations[2].timestamp",
        exit: 1,
    },
    Case {
        name: "no table",
        files: &[],
        args: &["{id}", "missing.csv", "--checks", "line.checks.yaml"],
        error: "observations.io",
        path: "<observations>",
        exit: 7,
    },
    Case {
        name: "a state in a unit of time",
        files: &[(
            "week.csv",
            "2026-03-02T06:00:00+01:00,Weld,state,3,1",
            "2026-03-02T06:00:00+01:00,Weld,state,3,s",
        )],
        args: &["{id}", "week.csv", "--checks", "line.checks.yaml"],
        error: "compare.unit_mismatch",
        path: "observations[2].unit",
        exit: 1,
    },
    Case {
        name: "a state code the checks file does not map",
        files: &[(
            "week.csv",
            "2026-03-02T06:00:00+01:00,Weld,state,3,1",
            "2026-03-02T06:00:00+01:00,Weld,state,9,1",
        )],
        args: &["{id}", "week.csv", "--checks", "line.checks.yaml"],
        error: "compare.unmapped_state",
        path: "observations[2].value",
        exit: 1,
    },
    Case {
        name: "an id that is not one",
        files: &[],
        args: &["exp-123", "week.csv", "--checks", "line.checks.yaml"],
        error: "args.invalid_value",
        path: "<id>",
        exit: 1,
    },
    Case {
        name: "an id not in the store",
        files: &[],
        args: &[
            "exp-0000000000000000000000000000000000000000000000000000000000000000",
            "week.csv",
            "--checks",
            "line.checks.yaml",
        ],
        error: "store.unknown_id",
        path: "<id>",
        exit: 1,
    },
    Case {
        name: "a model without a start",
        files: &[("line.yaml", ", start: \"2026-03-02T06:00:00+01:00\"", "")],
        args: &["{id}", "week.csv", "--checks", "line.checks.yaml"],
        error: "compare.no_start",
        path: "<id>",
        exit: 1,
    },
];

/// B2: every malformed input is refused before anything is compared, with its type,
/// its field path, what was found, what is allowed and an example (a file that cannot
/// be read: its name instead), in text and JSON.
#[test]
fn every_malformed_input_names_its_field() {
    let mut wrong = Vec::new();
    for case in CASES {
        let dir = folder();
        for (file, from, to) in case.files {
            let text = try_it(file);
            assert!(text.contains(from), "{}: {from}", case.name);
            dir.write(file, &text.replacen(from, to, 1));
        }
        let id = experiment(&dir, "1..3");
        let args: Vec<String> = std::iter::once("compare".to_owned())
            .chain(case.args.iter().map(|a| a.replace("{id}", &id)))
            .chain(["--format".to_owned(), "json".to_owned()])
            .collect();
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let outcome = dir.taktsim(&args);
        let first = outcome.lines().into_iter().next();
        let got = first.as_ref().map(|line| {
            (
                line["type"].as_str().unwrap_or_default().to_owned(),
                line["path"].as_str().unwrap_or_default().to_owned(),
            )
        });
        let complete = first.as_ref().is_some_and(|line| {
            // A file that cannot be read has no valid value to offer (ADR-0024 §9).
            let keys: &[&str] = if case.exit == 7 {
                &["message", "found", "allowed", "file"]
            } else {
                &["message", "found", "allowed", "example"]
            };
            keys.iter().all(|key| line[*key].as_str().is_some())
        });
        if outcome.code != case.exit
            || !outcome.stdout.is_empty()
            || got != Some((case.error.to_owned(), case.path.to_owned()))
            || !complete
        {
            wrong.push(format!(
                "{}: exit {}, {got:?}\n{}",
                case.name, outcome.code, outcome.stderr
            ));
        }
        let text = dir.taktsim(&args[..args.len() - 2]);
        if !text.stderr.starts_with(&format!("error[{}]", case.error)) {
            wrong.push(format!("{} in text: {}", case.name, text.stderr));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// B2 through the binary: a stored result without its provenance is refused, exit 1,
/// `compare.provenance` at `<id>` (ADR-0036 §10).
#[test]
fn a_result_without_provenance_exits_1() {
    let dir = folder();
    let outcome = dir.taktsim(&["run", "line.yaml", "--format", "json"]);
    assert_eq!(outcome.code, 0, "{}", outcome.stderr);
    let id = outcome.json()["runs"][0]["run_id"]
        .as_str()
        .unwrap()
        .to_owned();
    let path = dir
        .path()
        .join(".taktsim")
        .join("runs")
        .join(&id)
        .join("result.json");
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("\"provenance\":"));
    std::fs::write(
        &path,
        text.replacen("\"provenance\":", "\"provenance_was\":", 1),
    )
    .unwrap();
    let json = dir.taktsim(&[
        "compare",
        &id,
        "week.csv",
        "--checks",
        "line.checks.yaml",
        "--format",
        "json",
    ]);
    assert_eq!(json.code, 1, "{}", json.stderr);
    assert_eq!(json.stdout, "");
    let line = &json.lines()[0];
    assert_eq!(line["type"], "compare.provenance");
    assert_eq!(line["path"], "<id>");
    for key in ["found", "allowed", "example"] {
        assert!(line[key].as_str().is_some(), "{key}: {}", json.stderr);
    }
}

/// Issue #181, finding 25: `run line.yaml --seed 1` prints an `experiment_id`, and
/// every command that takes an experiment id takes it, as the one run it names
/// (ADR-0024 §8, ADR-0025 §4). Before, `store show`, `compare` and `what-if` refused
/// it with `store.unknown_id`, though `compare --help` names a result's
/// `experiment_id` as its input.
#[test]
#[allow(clippy::unwrap_used)] // A test.
fn a_one_seed_runs_experiment_id_is_taken_where_an_experiment_id_is() {
    let dir = folder();
    let ran = dir.taktsim(&["run", "line.yaml", "--seed", "1", "--format", "json"]);
    assert_eq!(ran.code, 0, "{}", ran.stderr);
    let experiment = ran.json()["experiment_id"].as_str().unwrap().to_owned();
    let run = ran.json()["runs"][0]["run_id"].as_str().unwrap().to_owned();
    // `store show` prints what `run` printed.
    let shown = dir.taktsim(&["store", "show", &experiment, "--format", "json"]);
    assert_eq!(shown.code, 0, "{}", shown.stderr);
    assert_eq!(shown.stdout, ran.stdout);
    // `compare` gives what it gives for the run id, under the id as given.
    let compare = |id: &str| {
        dir.taktsim(&[
            "compare",
            id,
            "week.csv",
            "--checks",
            "line.checks.yaml",
            "--format",
            "json",
        ])
    };
    let (by_experiment, by_run) = (compare(&experiment), compare(&run));
    assert!(
        !by_experiment.stderr.contains("store.unknown_id"),
        "{}",
        by_experiment.stderr
    );
    assert_eq!(by_experiment.code, by_run.code, "{}", by_experiment.stderr);
    assert_eq!(
        by_experiment.stdout.replace(&experiment, &run),
        by_run.stdout
    );
    assert!(
        by_experiment
            .stdout
            .contains(&format!("\"id\": \"{experiment}\""))
    );
    // `what-if` reads it on either side.
    let what_if = dir.taktsim(&["what-if", &experiment, &run, "--format", "json"]);
    assert_eq!(what_if.code, 0, "{}", what_if.stderr);
    assert_eq!(
        what_if.json()["base"]["id"].as_str(),
        Some(experiment.as_str())
    );
    // `store remove` removes the run.
    let removed = dir.taktsim(&["store", "remove", &experiment, "--format", "json"]);
    assert_eq!(removed.code, 0, "{}", removed.stderr);
    assert_eq!(
        removed.json()["removed"]["runs"][0].as_str(),
        Some(run.as_str())
    );
    let listed = dir.taktsim(&["store", "list", "--format", "json"]);
    assert_eq!(listed.json()["runs"].as_array().map(<[_]>::len), Some(0));
}

/// The measured week's line with a precision target, `precise.yaml`, run to it, and
/// `day.checks.yaml`, one measured day with wider thresholds, where the model's own
/// spread is what more seeds narrow: the folder and `run`'s outcome.
#[allow(clippy::unwrap_used)] // Test helper.
fn precise_run() -> (Dir, support::Outcome) {
    let dir = folder();
    let start = "start: \"2026-03-02T06:00:00+01:00\"}";
    let line = try_it("line.yaml");
    assert!(line.contains(start));
    dir.write(
        "precise.yaml",
        &line.replacen(
            start,
            "start: \"2026-03-02T06:00:00+01:00\", precision: {\"throughput(sink)\": 5%}}",
            1,
        ),
    );
    let checks = try_it("line.checks.yaml")
        .replacen("count: 5", "count: 1", 1)
        .replace("relative: 5%", "relative: 12%")
        .replace("absolute: 5%", "absolute: 12%")
        .replace("relative: 20%", "relative: 12%");
    dir.write("day.checks.yaml", &checks);
    let ran = dir.taktsim(&[
        "run",
        "precise.yaml",
        "--max-runs",
        "100",
        "--max-seconds",
        "600",
        "--format",
        "json",
    ]);
    assert_eq!(ran.code, 0, "{}", ran.stderr);
    assert_eq!(
        ran.json()["stop_reason"].as_str(),
        Some("precision_reached")
    );
    (dir, ran)
}

/// Issue #181, finding 14: on a model that states `experiment.precision`, the advice
/// to run more seeds names a step `run` accepts. A seed list is refused there
/// (ADR-0025 §4, `run.seed_list_with_precision`), so the advice adds
/// `--set experiment.precision={}`, which takes the target away; followed as printed,
/// it runs. Before, it said only `--seed 1..N`, which `run` refused.
#[test]
#[allow(clippy::unwrap_used)] // A test.
fn seed_advice_on_a_precision_model_is_a_step_run_accepts() {
    let (dir, ran) = precise_run();
    let id = ran.json()["experiment_id"].as_str().unwrap().to_owned();
    let compared = dir.taktsim(&[
        "compare",
        &id,
        "week.csv",
        "--checks",
        "day.checks.yaml",
        "--format",
        "json",
    ]);
    let examples: Vec<String> = compared
        .lines()
        .iter()
        .filter(|line| line["type"].as_str() == Some("compare.not_shown_within"))
        .filter_map(|line| line["example"].as_str().map(str::to_owned))
        .filter(|example| example.starts_with("--seed"))
        .collect();
    assert!(!examples.is_empty(), "{}", compared.stderr);
    for example in &examples {
        assert!(
            example.ends_with(" --set experiment.precision={}"),
            "{example}"
        );
    }
    // The same as fields, one string an argument.
    let fields: Vec<String> = compared.json()["checks"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|value| value["next_step"]["seeds"] != Json::Null)
        .map(|value| {
            let arguments = value["next_step"]["run_arguments"].as_array().unwrap();
            let arguments: Vec<&str> = arguments.iter().filter_map(Json::as_str).collect();
            arguments.join(" ")
        })
        .collect();
    assert_eq!(fields, examples);
    // The fewest seeds advised, followed as printed.
    let fewest = examples
        .iter()
        .min_by_key(|example| example.len())
        .unwrap()
        .clone();
    let step: Vec<&str> = fewest.split(' ').collect();
    let followed = dir.taktsim(
        &[
            &["run", "precise.yaml"][..],
            &step,
            &["--no-traces", "--format", "json"],
        ]
        .concat(),
    );
    assert_eq!(followed.code, 0, "{fewest}: {}", followed.stderr);
    assert_eq!(
        followed.json()["stop_reason"].as_str(),
        Some("seeds_finished")
    );
    // The seeds alone are what `run` refuses on this model.
    let refused = dir.taktsim(&["run", "precise.yaml", step[0], step[1], "--format", "json"]);
    assert_eq!(refused.code, 1);
    assert_eq!(
        refused.lines()[0]["type"].as_str(),
        Some("run.seed_list_with_precision")
    );
    // The text view's technical lines name the same step.
    let details = dir.taktsim(&[
        "compare",
        &id,
        "week.csv",
        "--checks",
        "day.checks.yaml",
        "--details",
    ]);
    assert!(
        details.stdout.contains(&format!("({fewest})")),
        "{}",
        details.stdout
    );
}

/// Review of #188, finding 14 by another path: one run of a precision experiment, by
/// its run id, is of the same model, so the advice for one replication names seeds that
/// model accepts too. Before, it said `--seed 1..10`, which `run` refused there.
#[test]
#[allow(clippy::unwrap_used)] // A test.
fn seed_advice_for_one_run_of_a_precision_model_takes_the_target_away() {
    let (dir, ran) = precise_run();
    let run = ran.json()["runs"][0]["run_id"].as_str().unwrap().to_owned();
    let one = dir.taktsim(&[
        "compare",
        &run,
        "week.csv",
        "--checks",
        "line.checks.yaml",
        "--format",
        "json",
    ]);
    let examples: Vec<String> = one
        .lines()
        .iter()
        .filter_map(|line| line["example"].as_str().map(str::to_owned))
        .filter(|example| example.contains("--seed"))
        .collect();
    assert!(!examples.is_empty(), "{}", one.stderr);
    for example in &examples {
        assert!(
            example.ends_with("--set experiment.precision={}"),
            "{example}"
        );
    }
    let details = dir.taktsim(&[
        "compare",
        &run,
        "week.csv",
        "--checks",
        "line.checks.yaml",
        "--details",
    ]);
    assert!(
        !details.stdout.contains("--seed")
            || details.stdout.contains("--set experiment.precision={}"),
        "{}",
        details.stdout
    );
}
