//! The CLI reference, `docs/cli-reference.md`, rendered from `taktsim describe`
//! (roadmap M19, ADR-0044 §4): a person reads the same contract an agent reads, and
//! the page cannot drift from it.

mod support;

use std::fmt::Write as _;

use support::{Dir, repo};
use taktsim_model::Json;

/// `text` fit for a Markdown table cell: pipes escaped, line ends as spaces.
fn cell(text: &str) -> String {
    text.replace('|', "\\|").replace('\n', " ")
}

/// A JSON scalar as the page shows it.
fn scalar(value: &Json) -> String {
    value
        .as_str()
        .map_or_else(|| value.to_pretty(), str::to_owned)
}

/// The text of `items`, each in backticks, joined by commas; `none` if empty.
fn listed(items: &[Json]) -> String {
    if items.is_empty() {
        return "none".to_owned();
    }
    items
        .iter()
        .map(|i| format!("`{}`", scalar(i)))
        .collect::<Vec<_>>()
        .join(", ")
}

/// The line of a command's budget, if it has one.
#[allow(clippy::unwrap_used)] // Test helper.
fn budget_line(out: &mut String, budget: &Json) {
    let Some(flags) = budget["flags"].as_array() else {
        return;
    };
    let required = budget["required"].as_str().unwrap();
    let _ = write!(out, "- Budget: {} ({required})", listed(flags));
    let most = &budget["max_seeds"];
    if *most != Json::Null {
        let _ = write!(out, "; at most {} seeds", scalar(most));
    }
    out.push_str(".\n");
}

/// One command's section.
#[allow(clippy::unwrap_used)] // Test helper.
fn command_section(out: &mut String, command: &Json, meanings: &[(String, String)]) {
    let name = command["name"].as_str().unwrap();
    let _ = writeln!(out, "## `taktsim {name}`\n");
    let _ = writeln!(out, "{}.\n", command["purpose"].as_str().unwrap());
    let _ = writeln!(out, "- Writes: {}.", command["writes"].as_str().unwrap());
    let long = command["long_running"] == true;
    let _ = writeln!(out, "- Long-running: {}.", if long { "yes" } else { "no" });
    if command["needs_person"] == true {
        let _ = writeln!(out, "- Needs a person's confirmation.");
    }
    budget_line(out, &command["budget"]);
    for result in command["result_schemas"].as_array().unwrap() {
        let format = result["format"].as_str().unwrap();
        let document = result["document"].as_str().unwrap();
        let _ = write!(out, "- With `--format {format}`: `{document}`");
        let _ = match result["schema_command"].as_str() {
            Some(schema) => writeln!(out, " (`{schema}`)."),
            None => writeln!(out, "."),
        };
    }
    let _ = writeln!(
        out,
        "\n| Argument | Type | Required | Default | Allowed | Help |"
    );
    let _ = writeln!(out, "| --- | --- | --- | --- | --- | --- |");
    for argument in command["arguments"].as_array().unwrap() {
        let mut word = argument["name"].as_str().unwrap().to_owned();
        if argument["repeatable"] == true {
            word.push_str(" …");
        }
        let default = if argument["default"] == Json::Null {
            String::new()
        } else {
            format!("`{}`", scalar(&argument["default"]))
        };
        let allowed = argument["allowed"].as_array().unwrap();
        let _ = writeln!(
            out,
            "| `{word}` | {} | {} | {default} | {} | {} |",
            argument["type"].as_str().unwrap(),
            if argument["required"] == true {
                "yes"
            } else {
                "no"
            },
            if allowed.is_empty() {
                String::new()
            } else {
                listed(allowed)
            },
            cell(argument["help"].as_str().unwrap()),
        );
    }
    let schemas = command["input_schemas"].as_array().unwrap();
    if !schemas.is_empty() {
        let _ = writeln!(out, "\nInput schemas:\n");
        for schema in schemas {
            let _ = writeln!(
                out,
                "- `{}`: `{}`",
                schema["argument"].as_str().unwrap(),
                schema["schema_command"].as_str().unwrap()
            );
        }
    }
    let _ = writeln!(out, "\nExit codes:\n");
    for exit in command["exit_codes"].as_array().unwrap() {
        let code = scalar(&exit["code"]);
        let meaning = meanings
            .iter()
            .find(|(c, _)| *c == code)
            .map_or("", |(_, m)| m.as_str());
        let errors = exit["error_types"].as_array().unwrap();
        if errors.is_empty() {
            let _ = writeln!(out, "- **{code}**: {meaning}.");
        } else {
            let _ = writeln!(out, "- **{code}**: {meaning}. Errors: {}.", listed(errors));
        }
    }
    let _ = writeln!(
        out,
        "\nWarnings: {}.\n",
        listed(command["warning_types"].as_array().unwrap())
    );
    if let Some(progress) = command["progress_types"].as_array() {
        let _ = writeln!(out, "Progress lines: {}.\n", listed(progress));
    }
    let _ = writeln!(
        out,
        "```sh\n{}\n```\n",
        command["example"].as_str().unwrap()
    );
}

/// The page, from `describe`'s output.
#[allow(clippy::unwrap_used)] // Test helper.
fn render(description: &Json) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "# CLI reference\n");
    let _ = writeln!(
        out,
        "<!-- Generated from `taktsim describe all` by `the_cli_reference_is_fresh` \
         (crates/taktsim-cli/tests/cli_reference.rs); do not edit. -->\n"
    );
    let _ = writeln!(
        out,
        "Every command of `taktsim` {}, as `taktsim describe all` prints it (format `{}`). \
         An agent reads the same in JSON; `taktsim schema <name>` prints the schemas \
         named below. The tutorial uses them in order: [the agent tutorial](tutorial.md).\n",
        scalar(&description["package_version"]),
        scalar(&description["format"]),
    );
    let _ = writeln!(out, "## Exit codes\n");
    let _ = writeln!(out, "| Code | Meaning |");
    let _ = writeln!(out, "| --- | --- |");
    let mut meanings = Vec::new();
    for exit in description["exit_codes"].as_array().unwrap() {
        let code = scalar(&exit["code"]);
        let meaning = exit["meaning"].as_str().unwrap().to_owned();
        let _ = writeln!(out, "| {code} | {} |", cell(&meaning));
        meanings.push((code, meaning));
    }
    let _ = writeln!(
        out,
        "\nWith `--format json`, an error is one JSON line on stderr, with its `type`, \
         `path`, `found`, `allowed` and `example` or `fix` (`taktsim schema error`). \
         As text, the default, it is a line `error[<type>] <path>: <message>` followed by \
         `found`, `allowed` and `example` or `fix`, one per line.\n"
    );
    let _ = writeln!(out, "## Metrics\n");
    let _ = writeln!(
        out,
        "What a run reports, by kind: its forms, the component types it takes, its unit, \
         whether `compare` can check it, and what its name does not say. A check names one form, such as \
         `throughput(sink)`.\n"
    );
    let _ = writeln!(
        out,
        "| Metric | Forms | Takes | Unit | Comparable | Meaning |"
    );
    let _ = writeln!(out, "| --- | --- | --- | --- | --- | --- |");
    for metric in description["metrics"].as_array().unwrap() {
        let takes = metric["takes"].as_array().unwrap();
        let _ = writeln!(
            out,
            "| `{}` | {} | {} | {} | {} | {} |",
            metric["name"].as_str().unwrap(),
            listed(metric["forms"].as_array().unwrap()),
            if takes.is_empty() {
                "any".to_owned()
            } else {
                listed(takes)
            },
            metric["unit"].as_str().unwrap(),
            if metric["comparable"] == true {
                "yes"
            } else {
                "no"
            },
            metric["meaning"].as_str().unwrap_or_default(),
        );
    }
    out.push('\n');
    let _ = writeln!(out, "## Commands\n");
    for command in description["commands"].as_array().unwrap() {
        let name = command["name"].as_str().unwrap();
        let _ = writeln!(
            out,
            "- [`{name}`](#taktsim-{}): {}",
            name.replace(' ', "-"),
            command["purpose"].as_str().unwrap()
        );
    }
    out.push('\n');
    for command in description["commands"].as_array().unwrap() {
        command_section(&mut out, command, &meanings);
    }
    while out.ends_with("\n\n") {
        out.pop();
    }
    out
}

/// The committed page is what `describe` renders to. Set `TAKTSIM_RECORD=1` to write
/// it again after a change to `describe`.
#[test]
fn the_cli_reference_is_fresh() {
    let outcome = Dir::new().taktsim(&["describe", "all"]);
    assert_eq!(outcome.code, 0);
    let page = render(&outcome.json());
    let path = repo(&["docs", "cli-reference.md"]);
    if std::env::var_os("TAKTSIM_RECORD").is_some() {
        std::fs::write(&path, &page).unwrap();
    }
    let committed = std::fs::read_to_string(&path)
        .unwrap_or_default()
        .replace("\r\n", "\n");
    assert!(
        committed == page,
        "docs/cli-reference.md is stale; write it again with\n  \
         TAKTSIM_RECORD=1 cargo nextest run -p taktsim-cli --test cli_reference"
    );
}

/// Every command `describe` lists has its section, every flag its row, and every
/// metric its row.
#[test]
fn the_cli_reference_names_every_command_and_flag() {
    let description = Dir::new().taktsim(&["describe", "all"]).json();
    let page = render(&description);
    for command in description["commands"].as_array().unwrap() {
        let name = command["name"].as_str().unwrap();
        assert!(page.contains(&format!("## `taktsim {name}`")), "{name}");
        for argument in command["arguments"].as_array().unwrap() {
            let word = argument["name"].as_str().unwrap();
            assert!(page.contains(&format!("| `{word}")), "{name} {word}");
        }
    }
    for metric in description["metrics"].as_array().unwrap() {
        let name = metric["name"].as_str().unwrap();
        assert!(page.contains(&format!("| `{name}` |")), "{name}");
    }
}
