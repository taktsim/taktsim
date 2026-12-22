//! The `orders` section (ADR-0056 §1): the list in the model and in a CSV file, its
//! errors with their place, its dates, and its part in the hashes.

mod support;

use std::collections::BTreeMap;

use support::{catalog, summary};
use taktsim_model::{Catalog, Format, LoadErrors, Loader, Model, ModelHash};

const START: &str = "start: \"2026-03-02T06:00:00+01:00\"";

fn text(experiment: &str, orders: &str) -> String {
    format!(
        "format: \"1.0\"\nmodel: {{name: m}}\n\
         experiment: {{type: terminating, horizon: 120h, {experiment}}}\n\
         components: [{{id: source, type: Source}}, {{id: sink, type: Sink}}]\n\
         flow: [[source, sink]]\norders: {orders}\n"
    )
}

fn with_orders() -> Catalog {
    catalog().with_orders().with_materials()
}

fn load(text: &str) -> Result<Model, LoadErrors> {
    Loader::new(&with_orders()).load_str(text, Format::Yaml)
}

fn from_file(csv: &str) -> Result<Model, LoadErrors> {
    let files = BTreeMap::from([("orders/w10.csv".to_owned(), csv.to_owned())]);
    Loader::new(&with_orders())
        .with_resolver(&files)
        .load_str(&text(START, "{from: orders/w10.csv}"), Format::Yaml)
}

const LIST: &str = "[{id: W10-1, quantity: 40 parts, release: \"2026-03-02\", due: \"2026-03-03T14:00\"}, \
     {id: \"4500012345\", variant: heavy, quantity: 1 part, release: \"2026-03-02T08:30\", due: \"2026-03-02\", priority: 1}]";

const CSV: &str = "id,variant,quantity,release,due,priority\n\
     W10-1,,40,2026-03-02,2026-03-03T14:00,\n\
     4500012345,heavy,1 part,2026-03-02T08:30,2026-03-02,1\n";

#[test]
fn a_list_and_its_file_are_the_same_model() {
    let list = load(&text(START, LIST)).unwrap();
    let orders = list.document().orders();
    assert_eq!(orders.len(), 2);
    assert_eq!(orders[0].id().id(), "W10-1");
    assert_eq!(orders[0].quantity().get(), 40);
    assert_eq!(
        orders[0].variant().map(taktsim_model::ComponentRef::id),
        None
    );
    assert_eq!(orders[1].priority(), 1);
    assert_eq!(orders[1].key_path("due").to_string(), "orders[1].due");

    let file = from_file(CSV).unwrap();
    assert_eq!(file.canonical_json(), list.canonical_json());
    // Quotes, a byte order mark, Windows line ends, another column order and empty lines
    // are other spellings of the same list.
    let other = "\u{feff}quantity,id,due,release,variant,priority\r\n\r\n\
                 \"40\",\"W10-1\",2026-03-03T14:00,2026-03-02,,0\r\n\
                 1,4500012345,2026-03-02,2026-03-02T08:30,heavy,1";
    assert_eq!(from_file(other).unwrap().hash(), list.hash());
    // The normalized model holds the list, and loads to itself.
    let again = Loader::new(&with_orders())
        .load_str(list.canonical_json(), Format::Json)
        .unwrap();
    assert_eq!(again.hash(), list.hash());
}

#[test]
fn another_list_is_the_same_system() {
    let one = load(&text(START, LIST)).unwrap();
    let two = load(&text(START, &LIST.replace("40 parts", "41 parts"))).unwrap();
    assert_ne!(one.hash(), two.hash());
    assert_eq!(one.system_hash(), two.system_hash());
}

/// A day is its start as a release and its end as a due date, in local time, also where
/// the clocks change.
#[test]
fn days_are_local() {
    let experiment =
        "start: \"2026-03-27T06:00:00+01:00\", offset_changes: [\"2026-03-29T03:00:00+02:00\"]";
    let list = "[{id: a, quantity: 1 part, release: \"2026-03-29\", due: \"2026-03-29\"}]";
    let model = load(&text(experiment, list)).unwrap();
    let local = model.document().experiment().local_time().unwrap();
    let order = &model.document().orders()[0];
    assert_eq!(
        order.release().as_release(&local).to_string(),
        "2026-03-28T23:00:00Z"
    );
    assert_eq!(
        order.due().as_due(&local).to_string(),
        "2026-03-29T22:00:00Z"
    );
}

#[allow(clippy::unwrap_used)] // Test helper.
fn errors(list: &str) -> Vec<String> {
    summary(&load(&text(START, list)).unwrap_err())
}

#[test]
fn what_an_order_must_say() {
    let order = |change: (&str, &str)| {
        let whole = "[{id: a, quantity: 4 parts, release: \"2026-03-02\", due: \"2026-03-03\"}]";
        assert!(whole.contains(change.0), "{change:?}");
        errors(&whole.replace(change.0, change.1))
    };
    for (change, error) in [
        (("id: a", "id: 45"), "orders[0].id @ 6:15 WrongType"),
        (("id: a", "id: a--b"), "orders[0].id @ 6:15 NotAllowed"),
        (
            ("4 parts", "0 parts"),
            "orders[0].quantity @ 6:28 NotAllowed",
        ),
        (("4 parts", "4"), "orders[0].quantity @ 6:28 WrongType"),
        (
            ("4 parts", "4294967296 parts"),
            "orders[0].quantity @ 6:28 NotAllowed",
        ),
        (
            ("\"2026-03-02\"", "\"2.3.2026\""),
            "orders[0].release @ 6:46 NotAllowed",
        ),
        (
            ("\"2026-03-02\"", "\"2026-02-30\""),
            "orders[0].release @ 6:46 NotAllowed",
        ),
        (
            ("\"2026-03-02\"", "\"2026-03-02T24:00\""),
            "orders[0].release @ 6:46 NotAllowed",
        ),
        (
            ("due: \"2026-03-03\"", "due: \"9999-12-31\""),
            "orders[0].due @ 6:60 NotAllowed",
        ),
        (
            ("due: \"2026-03-03\"", "due: \"2026-02-28\""),
            "orders[0].due @ 6:60 NotAllowed",
        ),
        (
            // The end of the 1st is the start of the 2nd, but the 1st is before it.
            ("due: \"2026-03-03\"", "due: \"2026-03-01\""),
            "orders[0].due @ 6:60 NotAllowed",
        ),
        (
            ("due: \"2026-03-03\"", "until: x"),
            "orders[0].due @ 6:10 MissingField",
        ),
        (
            ("id: a", "id: a, priority: 256"),
            "orders[0].priority @ 6:28 NotAllowed",
        ),
        (
            ("id: a", "id: a, product: frame"),
            "orders[0].product @ 6:27 NotAllowed",
        ),
    ] {
        let found = order(change);
        assert_eq!(found[0], error, "{change:?}: {found:?}");
    }
    assert_eq!(errors("[]"), ["orders @ 6:9 TooFew"]);
    assert_eq!(errors("week-10"), ["orders @ 6:9 WrongType"]);
    let twice = LIST.replace("\"4500012345\"", "w10-1");
    assert!(
        errors(&twice)[0].starts_with("orders[1].id @ 6:"),
        "{:?}",
        errors(&twice)
    );
}

#[test]
fn what_a_list_needs_of_the_experiment() {
    let list = "[{id: a, quantity: 4 parts, release: \"2026-03-02\", due: \"2026-03-03\"}]";
    let found = summary(&load(&text("", list).replace("120h, ", "120h")).unwrap_err());
    assert_eq!(found, ["experiment.start @ 6:15 MissingField"]);
    let steady =
        text(&format!("{START}, warm_up: 2h"), list).replace("terminating", "steady_state");
    assert_eq!(
        summary(&load(&steady).unwrap_err()),
        ["experiment.type @ 6:15 NotAllowed"]
    );
}

#[test]
fn a_product_where_there_are_materials() {
    let materials = "materials: [{id: frame, unit: parts}]\n";
    let list = |product: &str| {
        format!(
            "[{{id: a, {product}quantity: 4 parts, release: \"2026-03-02\", due: \"2026-03-03\"}}]"
        )
    };
    let of = |product: &str| load(&format!("{}{materials}", text(START, &list(product))));
    assert!(of("product: frame, ").is_ok());
    assert_eq!(
        summary(&of("").unwrap_err()),
        ["orders[0].product @ 6:15 MissingField"]
    );
    assert_eq!(
        summary(&of("product: fram, ").unwrap_err()),
        ["orders[0].product @ 6:27 UnknownValue"]
    );
}

#[allow(clippy::unwrap_used)] // Test helper.
fn in_file(csv: &str) -> Vec<String> {
    let errors = from_file(csv).unwrap_err();
    assert!(
        errors.iter().all(|e| e.file() == Some("orders/w10.csv")),
        "{errors}"
    );
    summary(&errors)
}

#[test]
fn an_error_in_a_file_names_its_line_and_column() {
    let head = "id,quantity,release,due\n";
    let row = "a,4,2026-03-02,2026-03-03\n";
    for (csv, error) in [
        (String::new(), "orders @ 1:1 NotAllowed"),
        (head.to_owned(), "orders @ 1:1 NotAllowed"),
        (
            format!("id;quantity;release;due\n{row}"),
            "orders @ 1:1 NotAllowed",
        ),
        (
            format!("id,qty,release,due\n{row}"),
            "orders.qty @ 1:4 UnknownField",
        ),
        (
            format!("id,id,release,due\n{row}"),
            "orders.id @ 1:4 DuplicateKey",
        ),
        (
            "id,quantity,release\na,4,2026-03-02\n".to_owned(),
            "orders.due @ 1:1 MissingField",
        ),
        (format!("{head}{row}b,4\n"), "orders[1] @ 3:1 NotAllowed"),
        (
            format!("{head}{row}\nb,x,2026-03-02,2026-03-03\n"),
            "orders[1].quantity @ 4:3 Unit",
        ),
        (
            format!("{head}b,4,2026-03-02,03.03.2026\n"),
            "orders[0].due @ 2:16 NotAllowed",
        ),
        (
            format!("{head}b,,2026-03-02,2026-03-03\n"),
            "orders[0].quantity @ 2:1 MissingField",
        ),
        (
            format!("{head}\"b,4,2026-03-02,2026-03-03\n"),
            "orders @ 2:1 NotAllowed",
        ),
        (
            format!("{head}\"b\"c,4,2026-03-02,2026-03-03\n"),
            "orders @ 2:4 NotAllowed",
        ),
        (
            format!("{head}b\"c,4,2026-03-02,2026-03-03\n"),
            "orders @ 2:2 NotAllowed",
        ),
        (format!("{head}{row}{row}"), "orders[1].id @ 3:1 NotAllowed"),
        (
            format!("{head}\"a\"\"b\",4,2026-03-02,2026-03-03\n"),
            "orders[0].id @ 2:1 NotAllowed",
        ),
        (
            format!("{head}\"a\nb\",4,2026-03-02,2026-03-03\n{row}"),
            "orders[0].id @ 2:1 NotAllowed",
        ),
    ] {
        assert_eq!(in_file(&csv)[0], error, "{csv:?}");
    }
    let numbers = "id,quantity,release,due,priority\n";
    for (priority, error) in [
        ("high", "WrongType"),
        ("99999999999999999999", "WrongType"),
        ("256", "NotAllowed"),
    ] {
        let found = in_file(&format!("{numbers}a,4,2026-03-02,2026-03-03,{priority}\n"));
        assert_eq!(found, [format!("orders[0].priority @ 2:27 {error}")]);
    }
}

#[test]
fn the_file_is_named_like_an_include_and_can_be_pinned() {
    let files = BTreeMap::from([("w10.csv".to_owned(), CSV.to_owned())]);
    let catalog = with_orders();
    let load = |orders: &str| {
        Loader::new(&catalog)
            .with_resolver(&files)
            .load_str(&text(START, orders), Format::Yaml)
            .map_err(|errors| summary(&errors))
    };
    let hash = ModelHash::of(CSV.as_bytes()).to_string();
    assert!(load(&format!("{{from: w10.csv, sha256: \"{hash}\"}}")).is_ok());
    let other = hash.replace(|c: char| c != '0', "0");
    assert_eq!(
        load(&format!("{{from: w10.csv, sha256: \"{other}\"}}")).unwrap_err(),
        ["orders.sha256 @ 6:33 NotAllowed"]
    );
    for path in ["../w10.csv", "w10.yaml", "/w10.csv", "\"a b.csv\""] {
        assert_eq!(
            load(&format!("{{from: {path}}}")).unwrap_err(),
            ["orders.from @ 6:16 NotAllowed"],
            "{path}"
        );
    }
    let errors = Loader::new(&catalog)
        .with_resolver(&files)
        .load_str(&text(START, "{from: w11.csv}"), Format::Yaml)
        .unwrap_err();
    assert!(errors.first().kind().is_io());
    assert_eq!(errors.first().file(), Some("w11.csv"));
    // A model given as text has no directory to read it from.
    let errors = Loader::new(&catalog)
        .load_str(&text(START, "{from: w10.csv}"), Format::Yaml)
        .unwrap_err();
    assert_eq!(summary(&errors), ["orders @ 6:16 NotAllowed"]);
}

#[test]
fn a_domain_without_orders_does_not_know_them() {
    let errors = Loader::new(&catalog())
        .load_str(&text(START, LIST), Format::Yaml)
        .unwrap_err();
    assert_eq!(summary(&errors), ["orders @ 6:1 UnknownField"]);
}

#[test]
fn a_file_with_too_many_orders_is_offered_nothing() {
    let lines: Vec<String> = (0..=65_535)
        .map(|i| format!("o{i},1,2026-03-02,2026-03-03\n"))
        .collect();
    let csv = format!("id,quantity,release,due\n{}", lines.concat());
    let errors = from_file(&csv).unwrap_err();
    assert_eq!(summary(&errors), ["orders @ 1:1 NotAllowed"]);
    assert_eq!(errors.first().example(), None);
    assert!(errors.first().fix().is_none());
}

#[test]
fn what_an_error_in_the_file_offers_works_in_its_cell() {
    let head = "id,quantity,release,due\n";
    for (cells, offered) in [
        ("a,0,2026-03-02,2026-03-03", "40 parts"),
        ("a,,2026-03-02,2026-03-03", "40 parts"),
        ("a,4,02.03.2026,2026-03-03", "\"2026-03-03T14:00\""),
        ("a,4,2026-03-02,2026-03-01", "\"2026-03-03\""),
    ] {
        let errors = from_file(&format!("{head}{cells}\n")).unwrap_err();
        assert_eq!(errors.iter().count(), 1, "{errors}");
        let error = errors.first();
        assert_eq!(error.example().as_deref(), Some(offered), "{cells}");
        let column = head
            .trim_end()
            .split(',')
            .position(|key| error.path().to_string().ends_with(key))
            .unwrap();
        let mut row: Vec<&str> = cells.split(',').collect();
        row[column] = offered.trim_matches('"');
        assert!(from_file(&format!("{head}{}\n", row.join(","))).is_ok());
    }
    // The hash of the file as it is.
    let files = BTreeMap::from([("w10.csv".to_owned(), CSV.to_owned())]);
    let pinned = format!("{{from: w10.csv, sha256: \"{}\"}}", "0".repeat(64));
    let errors = Loader::new(&with_orders())
        .with_resolver(&files)
        .load_str(&text(START, &pinned), Format::Yaml)
        .unwrap_err();
    let hash = ModelHash::of(CSV.as_bytes()).to_string();
    assert!(errors.first().example().unwrap().contains(&hash));
}
