//! The file of shapes beside the model (ADR-0066): the pages get what it says, and hear of
//! it when that changes. It is only read.

use std::path::{Path, PathBuf};

use taktsim_model::{Encode, Json};
use taktsim_run::{Diagnostic, Shapes, shapes_file};

use super::say::Voice;
use super::shown::{Aside, Shown};
use super::watch::Watch;
use super::{Encoded, file_name};

/// The file of shapes of the model that is shown.
pub(super) struct ShapesFile {
    path: PathBuf,
    watch: Watch,
    /// The shapes that the pages draw: those of the last file that loaded.
    drawn: Shapes,
    /// Why the file does not load, if it does not; `None` before it was read.
    errors: Option<Vec<Diagnostic>>,
}

impl ShapesFile {
    /// The one beside `model`, whether or not it is there.
    pub(super) fn beside(model: &Path) -> Self {
        Self {
            path: shapes_file(model),
            watch: Watch::default(),
            drawn: Shapes::default(),
            errors: None,
        }
    }

    /// Tells the pages what the file says, if that is new.
    pub(super) fn look(&mut self, shown: &Shown, voice: &Voice) {
        if self.errors.is_some() && !self.watch.changed() {
            return;
        }
        let began = self.watch.before_reading();
        let read = Shapes::read_file(&self.path);
        let files = std::slice::from_ref(&self.path);
        self.watch.after_reading(files, began);
        // While the file does not load, the last shapes that did stay.
        let (drawn, errors) = match read {
            Ok(shapes) => (shapes.unwrap_or_default(), Vec::new()),
            Err(failure) => (self.drawn.clone(), failure.diagnostics),
        };
        if self.errors.as_ref() == Some(&errors) && self.drawn == drawn {
            return;
        }
        voice.say(&errors);
        self.drawn = drawn;
        self.errors = Some(errors);
        shown.says(Aside::Shapes, &self.payload());
    }

    /// Whether the file was fine when it was last looked at; one that is not there is.
    pub(super) fn loads(&self) -> bool {
        self.errors.as_ref().is_none_or(Vec::is_empty)
    }

    /// The payload of a frame of shapes.
    fn payload(&self) -> Vec<u8> {
        let errors = self.errors.iter().flatten().map(Encode::encode).collect();
        self.drawn
            .drawn()
            .with("file", &file_name(&self.path))
            .with("errors", &Encoded(Json::Array(errors)))
            .to_string()
            .into_bytes()
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, SystemTime};

    use super::*;
    use crate::args::Format;

    /// The pages keep the last shapes that loaded, and hear why the new ones do not.
    #[test]
    fn a_file_that_does_not_load_changes_no_shape() {
        let name = format!("taktsim-view-shapes-{}", std::process::id());
        let dir = std::env::temp_dir().join(name);
        std::fs::create_dir_all(&dir).unwrap();
        let mut file = ShapesFile::beside(&dir.join("line.yaml"));
        let shown = Shown::new(b"");
        let voice = Voice::new(std::io::sink(), Format::Text);
        // Each one is a second later, as two that follow at once can have the same time.
        let mut time = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000_000);
        let mut said = |text: Option<&str>| {
            time += Duration::from_secs(1);
            match text {
                Some(text) => {
                    std::fs::write(&file.path, text).unwrap();
                    let written = std::fs::File::options().write(true).open(&file.path);
                    written.unwrap().set_modified(time).unwrap();
                }
                None => std::fs::remove_file(&file.path).unwrap_or_default(),
            }
            // Two looks alike, as a file is not read while it is written.
            for _ in 0..3 {
                file.look(&shown, &voice);
            }
            let payload = String::from_utf8(file.payload()).unwrap();
            let read = taktsim_model::parse(&payload, taktsim_model::Format::Json);
            let read = read.unwrap().to_json();
            assert_eq!(read["file"], "line.shapes.yaml");
            let errors = read["errors"].as_array().unwrap().len();
            let units = read["units"].as_object().unwrap().len();
            (units, errors)
        };
        assert_eq!(said(None), (0, 0));
        let good = "format: \"0.1\"\nunits: {a: {parts: {p: {box: {width: 0.3, depth: 0.3, height: 0.3}}}}}\n";
        assert_eq!(said(Some(good)), (1, 0));
        assert_eq!(said(Some(&good.replace("0.1", "0.7"))), (1, 1));
        assert_eq!(said(Some(&good.replace("p: ", "p: [}"))), (1, 1));
        assert_eq!(said(Some("format: \"0.1\"")), (0, 0));
        assert_eq!(said(Some(good)), (1, 0));
        assert_eq!(said(None), (0, 0));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
