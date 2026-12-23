//! Paths in the commands that an error offers: a person pastes them into a terminal.

use std::path::Path;

/// `path` as one word of a command line, in quotes only if it needs them.
///
/// On Windows no quotes serve each shell: cmd still replaces `%NAME%` between these, and
/// PowerShell `$NAME`. A folder with such a name has to be quoted by hand.
pub(crate) fn word(path: &Path) -> String {
    word_for(&path.display().to_string(), cfg!(windows))
}

fn word_for(path: &str, windows: bool) -> String {
    // Windows writes short names with `~`, as in `RUNNER~1`; only at the start is it a home.
    let also = if windows { "\\~" } else { "" };
    let plain = |c: char| c.is_alphanumeric() || "_-./:+".contains(c) || also.contains(c);
    if !path.is_empty() && !path.starts_with('~') && path.chars().all(plain) {
        return path.to_owned();
    }
    if windows {
        // No path has a double quote. A backslash before the closing one would escape it:
        // two are one there.
        let name = path.trim_end_matches('\\');
        let backslashes = &path[name.len()..];
        return format!("\"{path}{backslashes}\"");
    }
    format!("'{}'", path.replace('\'', r"'\''"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_is_one_word_on_each_system() {
        for (path, unix, windows) in [
            ("runs/a-1.yaml", "runs/a-1.yaml", "runs/a-1.yaml"),
            ("old stores", "'old stores'", "\"old stores\""),
            ("Müller", "Müller", "Müller"),
            ("$HOME", "'$HOME'", "\"$HOME\""),
            ("~/runs", "'~/runs'", "\"~/runs\""),
            (r"C:\RUNNER~1\a", r"'C:\RUNNER~1\a'", r"C:\RUNNER~1\a"),
            ("it's", r"'it'\''s'", "\"it's\""),
            (r"C:\a\", r"'C:\a\'", r"C:\a\"),
            (r"C:\a b\", r"'C:\a b\'", r#""C:\a b\\""#),
            (r"C:\a b\c", r"'C:\a b\c'", r#""C:\a b\c""#),
            ("", "''", "\"\""),
        ] {
            assert_eq!(word_for(path, false), unix);
            assert_eq!(word_for(path, true), windows);
        }
    }
}
