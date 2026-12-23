//! What `view focus` prints: a document of its own (ADR-0064 §2).

use taktsim_model::{Decode, Decoder, Encode, Fields, Json, Node, Record, Schemas, record_schema};
use taktsim_units::SimDuration;

/// The format of the document.
pub(crate) const VIEW_FOCUS_FORMAT: &str = "taktsim-view-focus/1";

/// Where the pages of a running `taktsim view` were sent.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Focused {
    /// What that program shows.
    pub(super) shown: String,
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
            shown,
            component,
            at,
            pages,
        } = self;
        let at = at.map_or_else(String::new, |at| format!(" at {at}"));
        if *pages == 0 {
            format!("No page of {shown} is open: the next one opens at `{component}`{at}.\n")
        } else {
            format!("The page of {shown} goes to `{component}`{at}.\n")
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
            .with("shown", &self.shown)
            .with("component", &self.component)
            .with_optional("at", self.at.as_ref())
            .with("pages", &self.pages)
    }
}

impl Record for Focused {
    const EXPECTED: &'static str = "where the pages of a running `taktsim view` were sent";
    const EXAMPLE: &'static str = "{format: taktsim-view-focus/1, shown: line.yaml}";
    const DESCRIPTION: Option<&'static str> =
        Some("Where the pages of a running `taktsim view` were sent. Readers ignore unknown keys.");
    const OPEN: bool = true;

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let format = fields.required::<ViewFocusFormat>("format");
        let shown = fields.required("shown");
        fields.describe_key("shown", "What that program shows: the model's file name.");
        let component = fields.required("component");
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
            shown: shown?,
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
        for (at, pages) in [(None, 0), (Some("2h".parse().unwrap()), 3)] {
            let focused = Focused {
                shown: "line.yaml".to_owned(),
                component: "weld".to_owned(),
                at,
                pages,
            };
            let read: Focused = decode_str(&focused.to_text(), Format::Json).unwrap();
            assert_eq!(read, focused);
        }
    }
}
