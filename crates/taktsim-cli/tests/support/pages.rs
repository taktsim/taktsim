//! The Try it pages, `docs/try-it.md` and `docs/try-it-more.md`, as a reader follows
//! them: each step in its own folder with the files of `benchmarks/try-it/<folder>/`,
//! each command of its `sh` blocks run in order with the ids the reader copies, and
//! each line of a `text` block found in what those commands printed.

use std::path::PathBuf;

use super::{Dir, Outcome, repo};

/// One of the two pages.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    /// `docs/try-it.md`, the main tour.
    Tour,
    /// `docs/try-it-more.md`, explore more.
    More,
}

impl Page {
    /// Both pages.
    pub const ALL: [Self; 2] = [Self::Tour, Self::More];

    /// The page's file name below `docs/`.
    pub fn file(self) -> &'static str {
        match self {
            Self::Tour => "try-it.md",
            Self::More => "try-it-more.md",
        }
    }

    /// The page's text, with Windows line ends made Unix ones.
    pub fn text(self) -> String {
        std::fs::read_to_string(repo(&["docs", self.file()]))
            .unwrap()
            .replace("\r\n", "\n")
    }

    /// The page's steps, in order: each `## n. Title` section up to the next.
    pub fn steps(self) -> Vec<Step> {
        let text = self.text();
        text.split("\n## ")
            .skip(1)
            .map(|section| {
                let (heading, body) = section.split_once('\n').unwrap();
                let (number, title) = heading.split_once(". ").unwrap();
                Step {
                    page: self,
                    number: number.parse().unwrap(),
                    title: title.to_owned(),
                    text: body.to_owned(),
                }
            })
            .collect()
    }

    /// Step `number` of the page.
    pub fn step(self, number: u32) -> Step {
        self.steps()
            .into_iter()
            .find(|s| s.number == number)
            .unwrap_or_else(|| panic!("{} has no step {number}", self.file()))
    }
}

/// A fenced block of a step, with the prose before it, since the previous block.
#[derive(Clone, Debug)]
pub struct Block {
    /// The word after the opening fence: `sh`, `yaml`, `csv`, `text`.
    pub fence: String,
    /// The block's lines, each with its line end.
    pub body: String,
    /// The prose between the previous block (or the heading) and this one.
    pub before: String,
}

/// One step of a page.
#[derive(Clone, Debug)]
pub struct Step {
    pub page: Page,
    pub number: u32,
    pub title: String,
    /// The text below the heading, up to the next step.
    pub text: String,
}

impl Step {
    /// The step's blocks, in order.
    pub fn blocks(&self) -> Vec<Block> {
        let mut blocks = Vec::new();
        let mut before = String::new();
        let mut open: Option<(String, String)> = None;
        for line in self.text.lines() {
            match &mut open {
                None => {
                    if let Some(fence) = line.strip_prefix("```") {
                        open = Some((fence.to_owned(), String::new()));
                    } else {
                        before.push_str(line);
                        before.push('\n');
                    }
                }
                Some((fence, body)) => {
                    if line == "```" {
                        blocks.push(Block {
                            fence: std::mem::take(fence),
                            body: std::mem::take(body),
                            before: std::mem::take(&mut before),
                        });
                        open = None;
                    } else {
                        body.push_str(line);
                        body.push('\n');
                    }
                }
            }
        }
        assert!(open.is_none(), "{}: a block is not closed", self.name());
        blocks
    }

    /// The step's prose, without its blocks, every run of white space one space.
    pub fn prose(&self) -> String {
        prose(&self.text)
    }

    /// `docs/try-it.md` step 3, for messages.
    pub fn name(&self) -> String {
        format!("docs/{} step {}", self.page.file(), self.number)
    }

    /// The folder of `benchmarks/try-it/` the step runs in: the first one it names.
    pub fn folder(&self) -> Option<String> {
        let start = self.text.find("`benchmarks/try-it/")?;
        let rest = &self.text[start + "`benchmarks/try-it/".len()..];
        Some(rest.split(['/', '`']).next().unwrap().to_owned())
    }

    /// Every command line of the step's `sh` blocks, as the page writes it.
    pub fn commands(&self) -> Vec<String> {
        self.blocks()
            .iter()
            .filter(|b| b.fence == "sh")
            .flat_map(|b| b.body.lines().map(str::to_owned).collect::<Vec<_>>())
            .collect()
    }
}

/// The prose of `markdown`: without its fenced blocks and HTML comments, every run of
/// white space one space.
pub fn prose(markdown: &str) -> String {
    let mut kept = Vec::new();
    let (mut in_block, mut in_comment) = (false, false);
    for line in markdown.lines() {
        if line.starts_with("```") {
            in_block = !in_block;
            continue;
        }
        if !in_block && line.trim_start().starts_with("<!--") {
            in_comment = true;
        }
        if !in_block && !in_comment {
            kept.push(line);
        }
        if in_comment && line.contains("-->") {
            in_comment = false;
        }
    }
    kept.join(" ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// The files of `benchmarks/try-it/<folder>/`, as (name, path), sorted by name.
pub fn folder_files(folder: &str) -> Vec<(String, PathBuf)> {
    let mut files: Vec<(String, PathBuf)> =
        std::fs::read_dir(repo(&["benchmarks", "try-it", folder]))
            .unwrap_or_else(|e| panic!("benchmarks/try-it/{folder}: {e}"))
            .map(|e| {
                let path = e.unwrap().path();
                (path.file_name().unwrap().to_str().unwrap().to_owned(), path)
            })
            .collect();
    files.sort();
    files
}

/// Every folder of `benchmarks/try-it/`, sorted.
pub fn folders() -> Vec<String> {
    let mut folders: Vec<String> = std::fs::read_dir(repo(&["benchmarks", "try-it"]))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_str().unwrap().to_owned())
        .collect();
    folders.sort();
    folders
}

/// A file's text with Windows line ends made Unix ones.
pub fn read(path: &std::path::Path) -> String {
    std::fs::read_to_string(path)
        .unwrap_or_else(|e| panic!("{}: {e}", path.display()))
        .replace("\r\n", "\n")
}

/// Splits a command line into words as a POSIX shell does for these pages: at spaces,
/// except inside single or double quotes, which are taken away.
pub fn shell_words(line: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let (mut quote, mut started) = (None, false);
    for c in line.chars() {
        match (quote, c) {
            (None, '"' | '\'') => {
                quote = Some(c);
                started = true;
            }
            (Some(q), _) if c == q => quote = None,
            (None, ' ') => {
                if started {
                    words.push(std::mem::take(&mut word));
                    started = false;
                }
            }
            _ => {
                word.push(c);
                started = true;
            }
        }
    }
    assert!(quote.is_none(), "an open quote in `{line}`");
    if started {
        words.push(word);
    }
    words
}

/// A command line of a page without its comment, and the exit code the comment states
/// (`# refused: exit code 1`), 0 without one. A comment starts at two spaces and `#`.
pub fn command_and_code(line: &str) -> (String, i32) {
    match line.split_once("  #") {
        None => (line.trim_end().to_owned(), 0),
        Some((command, comment)) => {
            let code = comment
                .split("exit code ")
                .nth(1)
                .unwrap_or_else(|| panic!("`{line}`: a comment states its exit code"))
                .trim()
                .parse()
                .unwrap();
            (command.trim_end().to_owned(), code)
        }
    }
}

/// Whether `printed` has a line that `shown` stands for: equal, or with each `…` of
/// `shown` standing for any text. An empty shown line stands for any.
pub fn shows(shown: &str, printed: &str) -> bool {
    if shown.trim().is_empty() {
        return true;
    }
    printed.lines().any(|line| matches(shown, line))
}

fn matches(shown: &str, line: &str) -> bool {
    if !shown.contains('…') {
        return shown == line;
    }
    let pieces: Vec<&str> = shown.split('…').collect();
    let (first, last) = (pieces[0], pieces[pieces.len() - 1]);
    if !line.starts_with(first) || !line[first.len()..].ends_with(last) {
        return false;
    }
    let mut rest = &line[first.len()..line.len() - last.len()];
    for piece in &pieces[1..pieces.len() - 1] {
        match rest.find(piece) {
            Some(at) => rest = &rest[at + piece.len()..],
            None => return false,
        }
    }
    true
}

/// A command a walk ran, as the page writes it, and what it did.
#[derive(Debug)]
pub struct Ran {
    /// The command as the page writes it, placeholders and all.
    pub line: String,
    /// The words run, ids put in.
    pub args: Vec<String>,
    pub outcome: Outcome,
}

/// A step followed as the page says.
pub struct Walk {
    /// The folder it ran in, with the step's files and what the commands left.
    pub dir: Dir,
    /// Each command, in order.
    pub ran: Vec<Ran>,
    /// The experiment ids the commands printed, in order.
    pub experiments: Vec<String>,
    /// The run ids the commands printed, in order.
    pub runs: Vec<String>,
}

impl Walk {
    /// What the command whose page line starts with `start` printed; the last such.
    pub fn output(&self, start: &str) -> &Outcome {
        &self
            .ran
            .iter()
            .rev()
            .find(|r| r.line.starts_with(start))
            .unwrap_or_else(|| panic!("no command starts with `{start}`"))
            .outcome
    }

    /// Runs `args` in the walk's folder, asserting exit 0.
    pub fn ok(&self, args: &[&str]) -> Outcome {
        let outcome = self.dir.taktsim(args);
        assert_eq!(outcome.code, 0, "{args:?}: {}", outcome.stderr);
        outcome
    }
}

/// Every command of a step printed as text names no decision record, issue or roadmap
/// version on stdout or stderr: it says the reason itself (ADR-0049 §6).
fn assert_no_reference(name: &str, line: &str, words: &[String], outcome: &Outcome) {
    if words.iter().any(|w| w == "json") {
        return;
    }
    let reference = regex::Regex::new(r"ADR-\d|\(issue #\d|\(#\d|\(v\d+\.\d").unwrap();
    for printed in [&outcome.stdout, &outcome.stderr] {
        assert!(
            !reference.is_match(printed),
            "{name}: `{line}` names a reference:\n{printed}"
        );
    }
}

/// The id a `run` printed on its last line, after `label`.
fn printed_id(outcome: &Outcome, label: &str) -> Option<String> {
    outcome
        .stdout
        .lines()
        .last()
        .and_then(|l| l.strip_prefix(label))
        .map(str::to_owned)
}

/// Follows `step`: see [`walk_with`], with each command as the page writes it.
pub fn walk(step: &Step) -> Walk {
    walk_with(step, |args| args)
}

/// Follows `step` as a reader does: a new folder with the files of the step's folder of
/// `benchmarks/try-it/`; each command of its `sh` blocks in order, with `<experiment-id>`
/// and `<run-id>` the last ids printed and `<first-id>`, `<second-id>` and `<third-id>`
/// the experiment ids in the order printed, each exiting with the code its comment
/// states (0 without one); and every line of each `text` block found in what the
/// commands of the `sh` block before it printed. What a command prints into a file with
/// `>` is there for the next one. `rewrite` may change the words run,
/// for a command too long for a test.
pub fn walk_with(step: &Step, rewrite: impl Fn(Vec<String>) -> Vec<String>) -> Walk {
    let name = step.name();
    let dir = Dir::new();
    if let Some(folder) = step.folder() {
        for (file, path) in folder_files(&folder) {
            dir.write(&file, &read(&path));
        }
    }
    let mut walk = Walk {
        dir,
        ran: Vec::new(),
        experiments: Vec::new(),
        runs: Vec::new(),
    };
    // The commands of the last `sh` block, as indices into `walk.ran`.
    let mut last_sh: Option<std::ops::Range<usize>> = None;
    for block in step.blocks() {
        match block.fence.as_str() {
            "sh" => {
                let start = walk.ran.len();
                for line in block.body.lines() {
                    let (command, code) = command_and_code(line);
                    let mut text = command.clone();
                    for (placeholder, id) in [
                        ("<experiment-id>", walk.experiments.last()),
                        ("<run-id>", walk.runs.last()),
                        ("<first-id>", walk.experiments.first()),
                        ("<second-id>", walk.experiments.get(1)),
                        ("<third-id>", walk.experiments.get(2)),
                    ] {
                        if text.contains(placeholder) {
                            let id = id.unwrap_or_else(|| {
                                panic!("{name}: `{line}`: no id yet for {placeholder}")
                            });
                            text = text.replace(placeholder, id);
                        }
                    }
                    assert!(
                        !text.contains('<'),
                        "{name}: `{line}` has an unknown placeholder"
                    );
                    let mut words = shell_words(&text);
                    assert_eq!(words.remove(0), "taktsim", "{name}: `{line}`");
                    let mut words = rewrite(words);
                    // `> gap.json` keeps in a file what the command prints, as a shell does it.
                    let file = words.iter().position(|word| word == ">").map(|at| {
                        let file = words.split_off(at).pop().unwrap();
                        assert_ne!(file, ">", "{name}: `{line}` names no file");
                        file
                    });
                    let args: Vec<&str> = words.iter().map(String::as_str).collect();
                    let outcome = walk.dir.taktsim(&args);
                    assert_eq!(
                        outcome.code, code,
                        "{name}: `{line}` exits {}, the page says {code}:\n{}{}",
                        outcome.code, outcome.stdout, outcome.stderr
                    );
                    if let Some(file) = file {
                        walk.dir.write(&file, &outcome.stdout);
                    }
                    if let Some(id) = printed_id(&outcome, "Experiment id: ") {
                        walk.experiments.push(id);
                    }
                    if let Some(id) = printed_id(&outcome, "Run id: ") {
                        walk.runs.push(id);
                    }
                    assert_no_reference(&name, line, &words, &outcome);
                    walk.ran.push(Ran {
                        line: line.to_owned(),
                        args: words,
                        outcome,
                    });
                }
                last_sh = Some(start..walk.ran.len());
            }
            "text" => {
                let range = last_sh
                    .clone()
                    .unwrap_or_else(|| panic!("{name}: output shown before any command"));
                let printed: String = walk.ran[range]
                    .iter()
                    .flat_map(|r| [r.outcome.stdout.as_str(), r.outcome.stderr.as_str()])
                    .collect();
                assert!(
                    block.body.lines().any(|l| !l.trim().is_empty()),
                    "{name}: an empty output block"
                );
                for shown in block.body.lines() {
                    assert!(
                        shows(shown, &printed),
                        "{name}: the page shows\n{shown}\nbut the commands printed:\n{printed}"
                    );
                }
            }
            "yaml" | "csv" => {}
            other => panic!("{name}: a block of `{other}`"),
        }
    }
    walk
}
