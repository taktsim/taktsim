//! The Claude Code plugin, `plugins/claude-code/` (roadmap, "The Claude Code plugin"):
//! what it tells Claude to type is what the command takes, so a rename it does not
//! follow fails here.
//!
//! - Every `taktsim` command in the skill is one of `describe`, with only flags it
//!   lists; those of its `sh` blocks run.
//! - The downloads and the Rust version it names are those of the release workflow and
//!   the workspace.
//! - The manifest and the skill's header have what Claude Code needs to load them.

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

/// The skill's header and its instructions.
#[allow(clippy::unwrap_used)] // Test helper.
fn skill() -> (String, String) {
    let text = plugin(&["skills", "simulate", "SKILL.md"]);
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

#[test]
fn every_command_in_the_skill_is_in_describe_and_its_blocks_run() {
    let dir = Dir::new();
    let manual = Manual::read(|args| dir.taktsim(args).stdout);
    let (_, body) = skill();
    let blocks = sh_lines(&body);
    assert!(blocks.len() >= 5, "{blocks:?}");
    for line in &blocks {
        let words = shell_words(line);
        assert_eq!(words[0], "taktsim", "{line}");
        let args: Vec<&str> = words[1..].iter().map(String::as_str).collect();
        let outcome = dir.taktsim(&args);
        assert_eq!(outcome.code, 0, "`{line}`: {}", outcome.stderr);
    }
    let mut seen = Vec::new();
    for code in blocks.iter().chain(&quoted(&body)) {
        // In its prose the skill also writes a command or a flag of `run` alone.
        let line = match code.split(' ').next().unwrap() {
            "taktsim" => code.clone(),
            "describe" | "schema" => format!("taktsim {code}"),
            flag if flag.starts_with("--") => format!("taktsim run {code}"),
            _ => continue,
        };
        let words = shell_words(&line);
        if words.get(1).is_none_or(|w| w == "--version") {
            continue;
        }
        seen.push(manual.assert_lists(&words));
    }
    for needed in [
        "describe", "schema", "validate", "render", "run", "compare", "what-if",
    ] {
        assert!(
            seen.iter().any(|s| s == needed),
            "no `{needed}` in {seen:?}"
        );
    }
}

#[test]
fn the_skill_s_short_format_and_seed_range_are_accepted() {
    let (_, body) = skill();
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

    let (header, body) = skill();
    let header = parse_yaml(&header);
    // The name of the skill's folder.
    assert_eq!(header["name"].as_str(), Some("simulate"));
    // Claude chooses the skill by it, and Claude Code cuts a long one off (at 1,536).
    let description = header["description"].as_str().unwrap();
    assert!(description.chars().count() <= 1024, "{description}");

    let link = Regex::new(r"\]\(([^)#]+)\)").unwrap();
    for text in [body, plugin(&["skills", "simulate", "install.md"])] {
        for found in link.captures_iter(&text) {
            plugin(&["skills", "simulate", &found[1]]);
        }
    }
}
