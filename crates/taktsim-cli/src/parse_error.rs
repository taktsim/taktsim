//! Argument errors go through the same typed line as every other error, so a
//! misspelt flag is also a path-level JSON error, and exit 1, not the parser's 2
//! (ADR-0019 item 3, ADR-0024 §9).

use std::ffi::OsString;

use clap::error::{ContextKind, ContextValue, ErrorKind};
use taktsim_run::Diagnostic;

use crate::args::Format;
use crate::describe::{built_parser, value_type};
use crate::render;

/// The format the raw arguments ask for: a failed parse has no value.
pub(crate) fn format_in(args: &[OsString]) -> Format {
    let mut format = Format::Text;
    let mut words = args.iter().filter_map(|word| word.to_str());
    while let Some(word) = words.next() {
        let value = if word == "--format" {
            words.next()
        } else {
            word.strip_prefix("--format=")
        };
        match value {
            Some("json") => format = Format::Json,
            Some("json-summary") => format = Format::JsonSummary,
            Some("text") => format = Format::Text,
            Some(_) | None => {}
        }
    }
    format
}

/// A word with one leading hyphen right after a flag that takes a value is that
/// flag's value, as in `--seed -1`. The parser would read it as a flag of its own and
/// report it as unknown, so it is attached (`--seed=-1`) and the flag's own rule
/// answers, at the flag and with what was typed (ADR-0024 §9). A word with two
/// hyphens stays a flag, so `--seed --no-reuse` still says `--seed` needs a value.
pub(crate) fn attach_hyphen_values(args: &[OsString]) -> Vec<OsString> {
    let Some(command) = subcommand_in(args) else {
        return args.to_vec();
    };
    let takes_value = |word: &str| {
        word.strip_prefix("--").is_some_and(|long| {
            command
                .get_arguments()
                .any(|arg| arg.get_long() == Some(long) && arg.get_action().takes_values())
        })
    };
    let one_hyphen =
        |word: &str| word.len() > 1 && word.starts_with('-') && !word.starts_with("--");
    let mut attached = Vec::with_capacity(args.len());
    let mut words = args.iter().peekable();
    while let Some(word) = words.next() {
        if word == "--" {
            attached.push(word.clone());
            attached.extend(words.cloned());
            break;
        }
        let value = words
            .peek()
            .and_then(|next| next.to_str())
            .filter(|next| one_hyphen(next));
        match (word.to_str(), value) {
            (Some(flag), Some(value)) if takes_value(flag) => {
                attached.push(format!("{flag}={value}").into());
                words.next();
            }
            _ => attached.push(word.clone()),
        }
    }
    attached
}

/// What the parser said about `kind`, as text.
fn context(error: &clap::Error, kind: ContextKind) -> Vec<String> {
    match error.get(kind) {
        Some(ContextValue::String(text)) => vec![text.clone()],
        Some(ContextValue::Strings(texts)) => texts.clone(),
        Some(_) | None => Vec::new(),
    }
}

/// The subcommand the raw arguments name, if they name one: the deepest, so
/// `trace query` gives `query`, and `trace` alone the group.
fn subcommand_in(args: &[OsString]) -> Option<clap::Command> {
    let mut command = built_parser();
    let mut found = None;
    for word in args.iter().skip(1).filter_map(|w| w.to_str()) {
        if let Some(sub) = command.find_subcommand(word).cloned() {
            found = Some(sub.clone());
            command = sub;
        }
    }
    found
}

/// The flags of a command, for what is allowed.
fn flags_of(command: &clap::Command) -> Vec<String> {
    command
        .get_arguments()
        .filter_map(clap::Arg::get_long)
        .filter(|long| !matches!(*long, "help" | "version"))
        .map(|long| format!("--{long}"))
        .collect()
}

/// The positional arguments of a command, as paths: `<model>`.
fn positionals_of(command: &clap::Command) -> Vec<String> {
    command
        .get_positionals()
        .map(|arg| {
            let name = arg
                .get_value_names()
                .and_then(<[clap::builder::Str]>::first)
                .map_or_else(|| arg.get_id().to_string(), ToString::to_string);
            path_of(&format!("<{name}>"))
        })
        .collect()
}

/// A word that is not a flag, after the command's positional arguments are all
/// taken. The path is the argument it would be another of (ADR-0024 §9: "the flag
/// or argument"), not the word itself, which is what was found.
fn extra_positional(found: &str, command: &clap::Command, example: String) -> Diagnostic {
    let name = command.get_name();
    let positionals = positionals_of(command);
    let (path, message) = match positionals.last() {
        Some(last) => (
            last.clone(),
            format!("`{name}` takes one {last}, and `{found}` is another"),
        ),
        None => (
            "<arguments>".to_owned(),
            format!("`{name}` takes no argument, and `{found}` is one"),
        ),
    };
    let allowed = positionals
        .iter()
        .map(|p| format!("one {p}"))
        .chain(flags_of(command))
        .collect::<Vec<_>>()
        .join(", ");
    Diagnostic::error("args.unknown_argument", message)
        .at(path)
        .found(found)
        .allowed(allowed)
        .example(example)
}

/// `--horizon <DURATION>` as `--horizon`, `<MODEL>` as `<model>`, `<RUN_ID>` as
/// `<run-id>`, `<ID>...`, an argument that takes one or more, as `<id>`, and
/// `[OTHER]`, an argument that may be left out, as `<other>`, as `describe` names it.
fn path_of(argument: &str) -> String {
    let word = argument.split_whitespace().next().unwrap_or(argument);
    let word = word.strip_suffix("...").unwrap_or(word);
    if word.starts_with('-') {
        word.to_owned()
    } else if let Some(name) = word.strip_prefix('[').and_then(|w| w.strip_suffix(']')) {
        format!("<{}>", name.to_lowercase().replace('_', "-"))
    } else {
        word.to_lowercase().replace('_', "-")
    }
}

/// `--horizon <DURATION>` as `DURATION`, and `[OTHER]` as `OTHER`.
fn value_name_of(argument: &str) -> Option<&str> {
    if let Some(name) = argument
        .strip_prefix('[')
        .and_then(|rest| rest.split(']').next())
    {
        return Some(name);
    }
    let start = argument.find('<')? + 1;
    let end = argument[start..].find('>')? + start;
    Some(&argument[start..end])
}

/// An invocation that works, for an example.
fn example_for(command: Option<&clap::Command>) -> String {
    let name = command.map_or("describe", clap::Command::get_name);
    match name {
        "run" => "taktsim run line.yaml --seed 42".to_owned(),
        "validate" => "taktsim validate line.yaml".to_owned(),
        "schema" => "taktsim schema Machine".to_owned(),
        "render" => "taktsim render line.yaml".to_owned(),
        "query" | "trace" => format!(
            "taktsim trace query {} --filter \"kind == 'item_disposed'\"",
            <taktsim_run::RunId as taktsim_model::Decode>::EXAMPLE
        ),
        "list" | "store" => "taktsim store list".to_owned(),
        "show" => format!(
            "taktsim store show {}",
            <taktsim_run::ExperimentId as taktsim_model::Decode>::EXAMPLE
        ),
        "remove" => format!(
            "taktsim store remove {}",
            <taktsim_run::ExperimentId as taktsim_model::Decode>::EXAMPLE
        ),
        "check-data" => {
            "taktsim check-data line.yaml measured.csv --checks line.checks.yaml".to_owned()
        }
        "stop-costs" => {
            "taktsim stop-costs line.yaml measured.csv --checks line.checks.yaml".to_owned()
        }
        "compare" => format!(
            "taktsim compare {} measured.csv --checks line.checks.yaml",
            <taktsim_run::ExperimentId as taktsim_model::Decode>::EXAMPLE
        ),
        "calibrate" => "taktsim calibrate line.yaml measured.csv --checks line.checks.yaml --seed 1..20 --max-runs 5000 --max-seconds 600 --out line.fitted.yaml".to_owned(),
        "view" => "taktsim view line.yaml".to_owned(),
        "focus" => "taktsim view focus weld --at 2h".to_owned(),
        "sweep" => {
            "taktsim sweep line.yaml --vary components.pallets.count=2..6 --seed 1..20".to_owned()
        }
        "explain" => format!(
            "taktsim explain {}",
            <taktsim_run::ExperimentId as taktsim_model::Decode>::EXAMPLE
        ),
        "what-if" => format!(
            "taktsim what-if {} --target \"throughput(sink) >= 50 parts/h\"",
            <taktsim_run::ExperimentId as taktsim_model::Decode>::EXAMPLE
        ),
        other => format!("taktsim {other}"),
    }
}

/// The commands, for what is allowed.
fn commands() -> String {
    crate::describe::leaves(&built_parser())
        .into_iter()
        .map(|(name, _)| name)
        .collect::<Vec<_>>()
        .join(", ")
}

/// A command that is missing or unknown; in a group such as `trace`, the commands
/// allowed are its own (ADR-0033 §1).
fn command_error(
    error: &clap::Error,
    no_command: bool,
    command: Option<&clap::Command>,
    example: String,
) -> Diagnostic {
    let kind = error.kind();
    // With no command, clap's context holds the binary's own name, which the
    // user did not type as a command.
    let words = context(error, ContextKind::InvalidSubcommand);
    let found = if no_command {
        "nothing"
    } else {
        words.first().map_or("nothing", String::as_str)
    };
    let (type_name, message) = if kind == ErrorKind::InvalidSubcommand {
        ("args.unknown_command", format!("no command `{found}`"))
    } else {
        ("args.missing_command", "a command is missing".to_owned())
    };
    // In a group such as `trace`, the commands are its own (ADR-0033 §1).
    if let Some(group) = command.filter(|c| c.has_subcommands()) {
        let leaves = group
            .get_subcommands()
            .map(|leaf| format!("{} {}", group.get_name(), leaf.get_name()))
            .collect::<Vec<_>>()
            .join(", ");
        return Diagnostic::error(type_name, message)
            .at("<command>")
            .found(found)
            .allowed(leaves)
            .example(example);
    }
    Diagnostic::error(type_name, message)
        .at("<command>")
        .found(found)
        .allowed(commands())
        .example("taktsim describe")
}

/// A command that stands beside arguments, given with them: `view <model>` or `view focus`.
pub(crate) fn stands_apart(name: &str, example: &str) -> Diagnostic {
    Diagnostic::error(
        "args.unknown_argument",
        format!(
            "`{name}` is a command of its own, and what stands before it is an argument of another"
        ),
    )
    .at("<command>")
    .found(name)
    .allowed("the arguments of one command")
    .example(example)
}

/// Two arguments that do not go together, or one given twice.
fn conflict(error: &clap::Error, repeated: &str, example: String) -> Diagnostic {
    let other = context(error, ContextKind::PriorArg);
    if let Some(other) = other.first().filter(|other| *other != repeated) {
        let (one, other) = (path_of(repeated), path_of(other));
        return Diagnostic::error("args.conflict", format!("{one} does not go with {other}"))
            .at(one)
            .found("both")
            .allowed("one of the two")
            .example(example);
    }
    Diagnostic::error(
        "args.repeated",
        format!("{} can be given once", path_of(repeated)),
    )
    .at(path_of(repeated))
    .found("more than one value")
    .allowed("one value")
    .example(example)
}

/// The typed line of a parse error.
fn diagnostic(error: &clap::Error, args: &[OsString]) -> Diagnostic {
    let kind = error.kind();
    let command = subcommand_in(args);
    let argument = context(error, ContextKind::InvalidArg);
    let argument = argument.first().map(String::as_str);
    let value = context(error, ContextKind::InvalidValue);
    let value = value.first().map(String::as_str);
    let valid = context(error, ContextKind::ValidValue);
    let example = example_for(command.as_ref());
    let no_command = kind == ErrorKind::MissingSubcommand
        || kind == ErrorKind::DisplayHelpOnMissingArgumentOrSubcommand;
    if kind == ErrorKind::InvalidSubcommand || no_command {
        return command_error(error, no_command, command.as_ref(), example);
    }
    if kind == ErrorKind::UnknownArgument {
        let found = argument.unwrap_or("an unknown argument");
        if let Some(command) = command.as_ref().filter(|_| !found.starts_with('-')) {
            return extra_positional(found, command, example);
        }
        let allowed = command.as_ref().map_or_else(
            || "--help, --version, --format".to_owned(),
            |c| flags_of(c).join(", "),
        );
        return Diagnostic::error("args.unknown_argument", format!("no argument `{found}`"))
            .at(path_of(found))
            .found(found)
            .allowed(allowed)
            .example(example);
    }
    if kind == ErrorKind::MissingRequiredArgument {
        let missing = argument.unwrap_or("<argument>");
        let name = value_name_of(missing).unwrap_or(missing);
        let allowed = value_type(name).map_or("a value", |t| t.allowed);
        return Diagnostic::error(
            "args.missing_argument",
            format!("the required argument {} is missing", path_of(missing)),
        )
        .at(path_of(missing))
        .found("nothing")
        .allowed(allowed)
        .example(example);
    }
    if kind == ErrorKind::ArgumentConflict {
        return conflict(error, argument.unwrap_or("an argument"), example);
    }
    if kind == ErrorKind::InvalidValue || kind == ErrorKind::ValueValidation {
        let named = argument.unwrap_or("<argument>");
        let found = value.filter(|v| !v.is_empty()).unwrap_or("nothing");
        let promise = value_name_of(named).and_then(value_type);
        let allowed = if valid.is_empty() {
            promise.map_or_else(|| "another value".to_owned(), |t| t.allowed.to_owned())
        } else {
            valid.join(", ")
        };
        let good = valid
            .first()
            .map(String::as_str)
            .or_else(|| promise.map(|t| t.example))
            .unwrap_or("1");
        let message = if found == "nothing" {
            format!("{} needs a value", path_of(named))
        } else {
            format!("`{found}` is not a value of {}", path_of(named))
        };
        return Diagnostic::error("args.invalid_value", message)
            .at(path_of(named))
            .found(found)
            .allowed(allowed)
            .example(good);
    }
    Diagnostic::error("args.invalid", "the arguments cannot be read")
        .at(argument.map_or_else(|| "<arguments>".to_owned(), path_of))
        .found(argument.or(value).unwrap_or("these arguments"))
        .allowed("what `taktsim describe` lists")
        .example(example)
}

/// `--version` takes nothing beside it; a flag or a command after it is a mistake
/// the parser's early exit would otherwise hide.
fn version_is_alone(args: &[OsString]) -> bool {
    args.len() == 2
}

/// Prints what the parser has to say, and returns the exit code.
pub(crate) fn handle(error: &clap::Error, args: &[OsString], format: Format) -> u8 {
    let kind = error.kind();
    // Help and version go to stdout like any result, so a stdout that cannot be
    // written is the same `io.stdout` error (ADR-0024 §9).
    if kind == ErrorKind::DisplayHelp {
        return crate::print(&error.render().to_string(), format);
    }
    if kind == ErrorKind::DisplayVersion {
        if version_is_alone(args) {
            return crate::print(&error.render().to_string(), format);
        }
        let line = Diagnostic::error("args.unknown_argument", "`--version` stands alone")
            .at("--version")
            .found(
                args.iter()
                    .skip(1)
                    .map(|word| word.to_string_lossy().into_owned())
                    .collect::<Vec<_>>()
                    .join(" "),
            )
            .allowed("`--version` with nothing beside it")
            .example("taktsim --version");
        crate::write_stderr(&render::line(&line, format));
        return 1;
    }
    crate::write_stderr(&render::line(&diagnostic(error, args), format));
    1
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(args: &[&str]) -> Vec<OsString> {
        args.iter().map(OsString::from).collect()
    }

    #[test]
    fn the_format_comes_from_the_raw_arguments() {
        assert_eq!(format_in(&words(&["taktsim"])), Format::Text);
        assert_eq!(
            format_in(&words(&["taktsim", "--format", "json"])),
            Format::Json
        );
        assert_eq!(
            format_in(&words(&["taktsim", "--format=json", "bad"])),
            Format::Json
        );
        assert_eq!(
            format_in(&words(&["taktsim", "--format", "yaml"])),
            Format::Text
        );
        assert_eq!(
            format_in(&words(&["taktsim", "--format", "json", "--format", "text"])),
            Format::Text
        );
        assert_eq!(format_in(&words(&["taktsim", "--format"])), Format::Text);
        assert_eq!(
            format_in(&words(&["taktsim", "--format", "json-summary"])),
            Format::JsonSummary
        );
    }

    #[test]
    fn a_value_with_one_hyphen_is_attached_to_its_flag() {
        let attached = |args: &[&str]| attach_hyphen_values(&words(args));
        assert_eq!(
            attached(&["taktsim", "run", "m.yaml", "--seed", "-1", "--no-reuse"]),
            words(&["taktsim", "run", "m.yaml", "--seed=-1", "--no-reuse"])
        );
        assert_eq!(
            attached(&["taktsim", "run", "m.yaml", "--horizon", "-5s"]),
            words(&["taktsim", "run", "m.yaml", "--horizon=-5s"])
        );
        for unchanged in [
            &["taktsim", "run", "m.yaml", "--seed", "1"][..],
            // Two hyphens: a flag, so `--seed` has no value.
            &["taktsim", "run", "m.yaml", "--seed", "--no-reuse"],
            // Takes no value.
            &["taktsim", "run", "m.yaml", "--no-reuse", "-1"],
            // Not a flag of this command.
            &["taktsim", "validate", "m.yaml", "--seed", "-1"],
            // After `--` nothing is a flag.
            &["taktsim", "run", "--", "--seed", "-1"],
            // No command to know the flags of.
            &["taktsim", "--seed", "-1"],
            // A lone hyphen is the parser's value already.
            &["taktsim", "run", "m.yaml", "--store", "-"],
        ] {
            assert_eq!(attached(unchanged), words(unchanged));
        }
    }

    #[test]
    fn a_path_is_the_flag_or_the_argument() {
        assert_eq!(path_of("--horizon <DURATION>"), "--horizon");
        assert_eq!(path_of("<MODEL>"), "<model>");
        assert_eq!(value_name_of("--horizon <DURATION>"), Some("DURATION"));
        assert_eq!(value_name_of("--no-reuse"), None);
        assert_eq!(path_of("<ID>..."), "<id>");
        assert_eq!(path_of("[OTHER]"), "<other>");
        assert_eq!(value_name_of("[OTHER]"), Some("OTHER"));
    }
}
