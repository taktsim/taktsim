//! What `view focus` prints: a document of its own (ADR-0064 §2).

use taktsim_model::{Decode, Decoder, Encode, Fields, Json, Node, Record, Schemas, record_schema};
use taktsim_units::SimDuration;

use super::shown::Source;

/// The format of the document.
pub(crate) const VIEW_FOCUS_FORMAT: &str = "taktsim-view-focus/1";

/// Where the pages of a running `taktsim view` were sent.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Focused {
    /// The model's file or the stored run that program shows.
    pub(super) source: Source,
    pub(super) component: String,
    pub(super) at: Option<SimDuration>,
    /// How many pages are open.
    pub(super) pages: u64,
}

impl Focused {
    /// The document as printed.
    pub(super) fn to_text(&self) -> String {
        let mut text = self.encode().to_pretty();
        text.push('\n');
        text
    }

    /// The same for a person.
    pub(super) fn sentence(&self) -> String {
        let Self {
            source,
            component,
            at,
            pages,
        } = self;
        let of = match (&source.file, &source.run) {
            (Some(file), _) => format!(" of {file}"),
            (None, Some(run)) => format!(" of run {run}"),
            (None, None) => String::new(),
        };
        let at = at.map_or_else(String::new, |at| format!(" at {at}"));
        if *pages == 0 {
            format!("No page{of} is open: the next one opens at `{component}`{at}.\n")
        } else {
            format!("The page{of} goes to `{component}`{at}.\n")
        }
    }
}

/// The value of the document's `format`.
struct ViewFocusFormat;

impl Decode for ViewFocusFormat {
    const EXPECTED: &'static str = VIEW_FOCUS_FORMAT;
    const EXAMPLE: &'static str = VIEW_FOCUS_FORMAT;

    fn decode(node: &Node, cx: &mut Decoder) -> Option<Self> {
        if String::decode(node, cx)? == VIEW_FOCUS_FORMAT {
            return Some(Self);
        }
        cx.wrong_type::<Self>(node);
        None
    }

    fn schema(_: &mut Schemas) -> Json {
        Json::object([("const", Json::from(VIEW_FOCUS_FORMAT))])
    }
}

impl Encode for Focused {
    fn encode(&self) -> Json {
        Json::object([])
            .with("format", &VIEW_FOCUS_FORMAT)
            .with_optional("file", self.source.file.as_ref())
            .with_optional("run", self.source.run.as_ref())
            .with("component", &self.component)
            .with_optional("at", self.at.as_ref())
            .with("pages", &self.pages)
    }
}

impl Record for Focused {
    const EXPECTED: &'static str = "where the pages of a running `taktsim view` were sent";
    const EXAMPLE: &'static str =
        "{format: taktsim-view-focus/1, file: line.yaml, component: weld, pages: 1}";
    const DESCRIPTION: Option<&'static str> =
        Some("Where the pages of a running `taktsim view` were sent. Readers ignore unknown keys.");
    const OPEN: bool = true;

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let format = fields.required::<ViewFocusFormat>("format");
        let file = fields.optional("file");
        fields.describe_key(
            "file",
            "The name of the model's file that is shown; absent if a stored run is shown.",
        );
        let run = fields.optional("run");
        fields.describe_key("run", "The id of the stored run that is shown, if one is.");
        let component = fields.required("component");
        fields.describe_key("component", "The `id` of the component they go to.");
        let at = fields.optional("at");
        fields.describe_key(
            "at",
            "The moment, as the time since the start of the run; absent if the pages stay at theirs.",
        );
        let pages = fields.required("pages");
        fields.describe_key(
            "pages",
            "How many pages are open and go there. With 0, the next page that is opened, or seen again, does.",
        );
        format?;
        Some(Self {
            source: Source {
                file: file?,
                run: run?,
            },
            component: component?,
            at: at?,
            pages: pages?,
        })
    }
}

/// The schema of the document.
pub(crate) fn view_focus_schema() -> Json {
    record_schema::<Focused>().with("title", &VIEW_FOCUS_FORMAT)
}

#[cfg(test)]
mod tests {
    use taktsim_model::{Format, decode_str};

    use super::*;

    #[test]
    fn the_document_is_read_as_it_was_written() {
        let file = Source {
            file: Some("line.yaml".to_owned()),
            run: None,
        };
        let run = Source {
            file: None,
            run: Some("core-1".to_owned()),
        };
        for (source, at, pages) in [(run, None, 0), (file, Some("2h".parse().unwrap()), 3)] {
            let focused = Focused {
                source,
                component: "weld".to_owned(),
                at,
                pages,
            };
            let read: Focused = decode_str(&focused.to_text(), Format::Json).unwrap();
            assert_eq!(read, focused);
        }
    }
}
