//! Which files a model is made of (`Loader::read_file`): what a client watches while the
//! model is edited, above all after a load that failed.

mod support;

use std::path::{Path, PathBuf};

use support::catalog;
use taktsim_model::{Loader, ReadModel};

const MODEL: &str = "format: \"1.0\"\nmodel: {name: m}\nexperiment: {type: terminating, horizon: 8h, start: \"2026-03-02T06:00:00Z\"}\n\
                     include: [lib/line.yaml, lib/observe.yaml]\norders: {from: orders/w10.csv}\n";
const LINE: &str = "components:\n  - {id: source, type: Source}\n  - {id: sink, type: Sink}\n\
                    flow: [[source, sink]]\n";
const ORDERS: &str = "id,quantity,release,due\nA,4 parts,2026-03-02T06:00,2026-03-02T10:00\n";

/// A directory of its own, removed when dropped.
struct Dir(PathBuf);

#[allow(clippy::unwrap_used)] // test helper
impl Dir {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("taktsim-files-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn write(&self, path: &str, text: &str) {
        let file = self.0.join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    }

    /// What reading `line.yaml` gave, and its files relative to the directory, with `/`.
    fn read(&self) -> (ReadModel, Vec<String>) {
        let catalog = catalog().with_orders().with_materials();
        let read = Loader::new(&catalog).read_file(&self.0.join("line.yaml"));
        let names = read
            .files
            .iter()
            .map(|file| {
                let parts = file.strip_prefix(&self.0).unwrap().components();
                let parts: Vec<_> = parts
                    .map(|c| c.as_os_str().to_str().unwrap().to_owned())
                    .collect();
                parts.join("/")
            })
            .collect();
        (read, names)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const ALL: [&str; 4] = [
    "line.yaml",
    "lib/line.yaml",
    "lib/observe.yaml",
    "orders/w10.csv",
];

#[test]
fn a_model_that_loads_names_its_includes_and_its_orders() {
    let dir = Dir::new("loads");
    dir.write("line.yaml", MODEL);
    dir.write("lib/line.yaml", LINE);
    dir.write("lib/observe.yaml", "observe: []\n");
    dir.write("orders/w10.csv", ORDERS);
    let (read, files) = dir.read();
    assert!(read.model.is_ok(), "{:?}", read.model);
    assert_eq!(files, ALL);
}

/// Each file in turn is broken or missing: it is named, so its repair is noticed.
#[test]
fn a_model_that_does_not_load_names_the_file_to_repair() {
    for (index, broken) in ALL.iter().enumerate() {
        for text in [Some("}"), None] {
            let dir = Dir::new(&format!("broken-{index}-{}", text.is_some()));
            for (path, good) in ALL.iter().zip([MODEL, LINE, "observe: []\n", ORDERS]) {
                match (path == broken, text) {
                    (true, Some(text)) => dir.write(path, text),
                    (true, None) => {}
                    (false, _) => dir.write(path, good),
                }
            }
            let (read, files) = dir.read();
            assert!(read.model.is_err(), "{broken} {text:?}");
            assert!(
                files.iter().any(|file| file == broken),
                "{broken}: {files:?}"
            );
            assert_eq!(files[0], "line.yaml");
        }
    }
}

/// A list of orders with an error of its own, which no syntax error hides.
#[test]
fn an_order_that_is_refused_leaves_every_file_named() {
    let dir = Dir::new("orders");
    dir.write("line.yaml", MODEL);
    dir.write("lib/line.yaml", LINE);
    dir.write("lib/observe.yaml", "observe: []\n");
    dir.write(
        "orders/w10.csv",
        "id,quantity,release,due\nA,many,2026-03-02T06:00,2026-03-02T10:00\n",
    );
    let (read, files) = dir.read();
    assert!(read.model.is_err());
    assert_eq!(files, ALL);
}

/// A missing include ends the reading before the orders: they matter once it is there.
#[test]
fn a_file_that_was_not_reached_is_not_named() {
    let dir = Dir::new("reached");
    dir.write("line.yaml", MODEL);
    dir.write("lib/observe.yaml", "observe: []\n");
    dir.write("orders/w10.csv", ORDERS);
    let (read, files) = dir.read();
    assert!(read.model.is_err());
    assert_eq!(files, ["line.yaml", "lib/line.yaml", "lib/observe.yaml"]);
}

/// The loader tries a fix with a file that the model as written does not get to: that file
/// can change the fix, but not the error or its place.
#[test]
fn a_file_that_is_not_named_changes_only_the_fix() {
    let dir = Dir::new("fix");
    dir.write(
        "line.yaml",
        &MODEL.replace("lib/observe.yaml", "lib/line.yaml"),
    );
    dir.write("orders/w10.csv", ORDERS);
    let (before, files) = dir.read();
    assert_eq!(files, ["line.yaml"]);
    dir.write("lib/line.yaml", LINE);
    let (after, files) = dir.read();
    assert_eq!(files, ["line.yaml"]);
    let said = |read: &ReadModel| {
        let errors = read.model.as_ref().unwrap_err();
        let error = errors.first();
        let place = (error.file().map(str::to_owned), error.path().to_string());
        (place, error.kind().clone())
    };
    assert_eq!(said(&before), said(&after));
    let fix = |read: &ReadModel| read.model.as_ref().unwrap_err().first().fix().is_some();
    assert_eq!((fix(&before), fix(&after)), (false, true));
}

#[test]
fn a_file_with_another_ending_is_named_alone() {
    let catalog = catalog();
    let read = Loader::new(&catalog).read_file(Path::new("line.txt"));
    assert!(read.model.is_err());
    assert_eq!(read.files, [Path::new("line.txt")]);
}
