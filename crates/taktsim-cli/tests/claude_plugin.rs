//! The Claude Code plugin, `plugins/claude-code/` (roadmap, "The Claude Code plugin"):
//! what it tells Claude to type is what the command takes, so a rename it does not
//! follow fails here.
//!
//! - Every `taktsim` command in the skills is one of `describe`, with only flags it
//!   lists; those of its `sh` blocks run.
//! - The downloads and the Rust version it names are those of the release workflow and
//!   the workspace.
//! - The manifest and the headers of the skills have what Claude Code needs to load them.

mod support;

use regex::Regex;
use support::manual::Manual;
use support::pages::{read, shell_words};
use support::{Dir, parse, parse_yaml, repo};

/// A file of the plugin.
fn plugin(parts: &[&str]) -> String {
    let below = [&["plugins", "claude-code"], parts].concat();
    read(&repo(&below))
}

/// The header and the instructions of the skill `name`.
#[allow(clippy::unwrap_used)] // Test helper.
fn skill(name: &str) -> (String, String) {
    let text = plugin(&["skills", name, "SKILL.md"]);
    let (header, body) = text
        .strip_prefix("---\n")
        .and_then(|t| t.split_once("\n---\n"))
        .unwrap();
    (header.to_owned(), body.to_owned())
}

/// The lines of the `sh` blocks of `markdown`.
#[allow(clippy::unwrap_used)] // Test helper.
fn sh_lines(markdown: &str) -> Vec<String> {
    markdown
        .split("```sh\n")
        .skip(1)
        .flat_map(|rest| rest.split("```").next().unwrap().lines())
        .map(str::to_owned)
        .collect()
}

/// What stands between single backticks in the prose of `markdown`.
#[allow(clippy::unwrap_used)] // Test helper.
fn quoted(markdown: &str) -> Vec<String> {
    let blocks = Regex::new(r"(?s)```.*?```").unwrap();
    let prose = blocks.replace_all(markdown, "");
    let code = Regex::new(r"`([^`]+)`").unwrap();
    code.captures_iter(&prose)
        .map(|c| c[1].replace('\n', " "))
        .collect()
}

/// Asserts that every command the skill `name` writes is one of `describe`, that its `sh`
/// blocks run and have at least `lines` lines, and that it names each of `needed`. A flag
/// that its prose writes alone is one of the command `flags_of`.
#[allow(clippy::unwrap_used)] // Test helper.
fn assert_commands(name: &str, flags_of: &str, lines: usize, needed: &[&str]) {
    let dir = Dir::new().with_line();
    let manual = Manual::read(|args| dir.taktsim(args).stdout);
    let (_, body) = skill(name);
    let blocks = sh_lines(&body);
    assert!(blocks.len() >= lines, "{blocks:?}");
    for line in &blocks {
        let words = shell_words(line);
        assert_eq!(words[0], "taktsim", "{line}");
        let args: Vec<&str> = words[1..].iter().map(String::as_str).collect();
        let outcome = dir.taktsim(&args);
        assert_eq!(outcome.code, 0, "`{line}`: {}", outcome.stderr);
    }
    let mut seen = Vec::new();
    for code in blocks.iter().chain(&quoted(&body)) {
        // In its prose the skill also writes a command or a flag alone.
        let line = match code.split(' ').next().unwrap() {
            "taktsim" => code.clone(),
            "describe" | "schema" => format!("taktsim {code}"),
            flag if flag.starts_with("--") => format!("taktsim {flags_of} {code}"),
            _ => continue,
        };
        let words = shell_words(&line);
        if words.get(1).is_none_or(|w| w == "--version") {
            continue;
        }
        seen.push(manual.assert_lists(&words));
    }
    for command in needed {
        assert!(
            seen.iter().any(|s| s == command),
            "no `{command}` in {seen:?}"
        );
    }
}

#[test]
fn every_command_of_simulate_is_in_describe_and_its_blocks_run() {
    let needed = [
        "describe", "schema", "validate", "render", "run", "compare", "what-if",
    ];
    assert_commands("simulate", "run", 5, &needed);
}

#[test]
fn every_command_of_view_is_in_describe_and_its_blocks_run() {
    let needed = ["describe", "view", "view focus", "trace query"];
    assert_commands("view", "view focus", 2, &needed);
}

/// What the skill `view` tells Claude to look for in what the program prints.
#[test]
fn what_the_view_skill_reads_is_what_the_program_says() {
    let (_, body) = skill("view");
    let named = quoted(&body);
    let dir = Dir::new();
    let manual = Manual::read(|args| dir.taktsim(args).stdout);
    let view = manual.named("view").unwrap();
    let progress = view["progress_types"].as_array().unwrap();
    assert!(progress.iter().any(|t| t.as_str() == Some("view.ready")));
    let schema = dir.taktsim(&["schema", "view-focus"]).stdout;
    assert!(parse(&schema)["properties"]["pages"].as_object().is_some());
    for word in ["view.ready", "url", "pages"] {
        assert!(named.iter().any(|c| c == word), "the skill names {word}");
    }
}

#[test]
fn the_skill_s_short_format_and_seed_range_are_accepted() {
    let (_, body) = skill("simulate");
    let named = quoted(&body);
    let dir = Dir::new().with_line();
    for flags in ["--format json-summary", "--format json", "--seed 1..20"] {
        assert!(named.iter().any(|c| c == flags), "the skill names {flags}");
        let mut args = vec!["run", "line.yaml", "--horizon", "10min"];
        args.extend(flags.split(' '));
        let outcome = dir.taktsim(&args);
        assert_eq!(outcome.code, 0, "{flags}: {}", outcome.stderr);
    }
}

#[test]
fn the_install_advice_names_what_a_release_builds() {
    let advice = plugin(&["skills", "simulate", "install.md"]);
    let workflow = read(&repo(&[".github", "workflows", "release.yml"]));
    let targets = |pattern: &str, text: &str| {
        let mut found: Vec<String> = Regex::new(pattern)
            .unwrap()
            .captures_iter(text)
            .map(|c| c[1].to_owned())
            .collect();
        found.sort();
        found.dedup();
        found
    };
    let advised = targets(
        r"`taktsim-<version>-([a-z0-9_-]+)\.(?:zip|tar\.gz)`",
        &advice,
    );
    assert_eq!(advised.len(), 3, "{advised:?}");
    assert_eq!(advised, targets(r"target: ([a-z0-9_-]+)", &workflow));

    let workspace = read(&repo(&["Cargo.toml"]));
    let rust = targets(r#"rust-version = "([0-9.]+)""#, &workspace);
    assert!(
        advice.contains(&format!("Rust {} or newer", rust[0])),
        "the workspace needs Rust {rust:?}"
    );
    // A version written here would be old at the next release.
    let version = Regex::new(r"\b\d+\.\d+\.\d+\b").unwrap();
    assert_eq!(version.find(&advice).map(|m| m.as_str()), None);
}

#[test]
fn claude_code_can_load_the_plugin() {
    let manifest = parse(&plugin(&[".claude-plugin", "plugin.json"]));
    assert_eq!(manifest["name"].as_str(), Some("taktsim"));
    assert!(manifest["description"].as_str().is_some());

    let link = Regex::new(r"\]\(([^)#]+)\)").unwrap();
    let links = |skill: &str, text: &str| {
        for found in link.captures_iter(text) {
            // Relative to the folder of one skill.
            let path = found[1]
                .strip_prefix("../")
                .map_or_else(|| format!("{skill}/{}", &found[1]), str::to_owned);
            let parts: Vec<&str> = std::iter::once("skills").chain(path.split('/')).collect();
            plugin(&parts);
        }
    };
    for name in ["simulate", "view"] {
        let (header, body) = skill(name);
        let header = parse_yaml(&header);
        // The name of the skill's folder.
        assert_eq!(header["name"].as_str(), Some(name));
        // Claude chooses the skill by it, and Claude Code cuts a long one off (at 1,536).
        let description = header["description"].as_str().unwrap();
        assert!(description.chars().count() <= 1024, "{description}");
        links(name, &body);
    }
    links("simulate", &plugin(&["skills", "simulate", "install.md"]));
}
