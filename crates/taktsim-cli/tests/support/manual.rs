//! What an agent that knows only the binary's name reads: `describe`'s output, and
//! the words it looks up in it (ADR-0019 answer 6). Shared by the walk-throughs.

use taktsim_model::Json;

/// What `describe` printed, and nothing else.
pub struct Manual(pub Json);

impl Manual {
    /// The command whose purpose says `purpose_word`; an unknown word fails the test.
    pub fn command(&self, purpose_word: &str) -> &Json {
        self.0["commands"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| {
                c["purpose"]
                    .as_str()
                    .unwrap()
                    .to_lowercase()
                    .contains(purpose_word)
            })
            .unwrap_or_else(|| panic!("no command says `{purpose_word}`"))
    }

    /// The command named `name` (one or two words), if `describe` lists it.
    pub fn named(&self, name: &str) -> Option<&Json> {
        self.0["commands"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["name"].as_str() == Some(name))
    }
}

/// The words of `command`'s name, as they are typed.
pub fn words(command: &Json) -> Vec<&str> {
    command["name"].as_str().unwrap().split(' ').collect()
}

/// The word of an argument of `command`, whose help says `help_word`.
pub fn flag<'a>(command: &'a Json, help_word: &str) -> &'a str {
    command["arguments"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| {
            a["help"]
                .as_str()
                .unwrap()
                .to_lowercase()
                .contains(help_word)
        })
        .and_then(|a| a["name"].as_str())
        .unwrap_or_else(|| panic!("no flag says `{help_word}`"))
}

/// The JSON format, as an agent reads it from a flag's allowed values.
pub fn json_format(command: &Json) -> [&str; 2] {
    let format = command["arguments"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["allowed"].as_array().is_some_and(|v| !v.is_empty()))
        .unwrap();
    let json = format["allowed"]
        .as_array()
        .unwrap()
        .iter()
        .find(|v| **v == "json")
        .and_then(Json::as_str)
        .unwrap();
    [format["name"].as_str().unwrap(), json]
}

/// Whether `command` exits with `code`, by its documented exit codes.
pub fn documents_exit(command: &Json, code: i32) -> bool {
    command["exit_codes"]
        .as_array()
        .unwrap()
        .iter()
        .any(|c| c["code"].as_f64() == Some(f64::from(code)))
}
