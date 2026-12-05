//! A device built file by file, to run analyzers on (feature `testing`).

use std::{
    fs,
    path::{Path, PathBuf},
};

use lovelycarve_plugin::{
    testing::{Fixture, Harness, TestRun},
    Plugin,
};

/// The files of a device, at their paths on it.
pub struct Device {
    root: PathBuf,
    /// The data volume of an extraction that keeps it apart.
    data: Option<PathBuf>,
    _directory: Option<tempfile::TempDir>,
}

impl Default for Device {
    fn default() -> Self {
        Self::new()
    }
}

impl Device {
    /// A device without files.
    pub fn new() -> Self {
        let directory = tempfile::tempdir().expect("device directory");
        Self {
            root: directory.path().to_owned(),
            data: None,
            _directory: Some(directory),
        }
    }

    /// An extraction in `directory`, laid out as tools write them.
    pub fn extracted(directory: &Path) -> Self {
        let data = directory.join("filesystem2");
        let root = ["filesystem1", "iOS_Filesystem"]
            .iter()
            .map(|name| directory.join(name))
            .find(|root| root.is_dir())
            .unwrap_or_else(|| directory.to_owned());
        Self {
            root,
            data: data.is_dir().then_some(data),
            _directory: None,
        }
    }

    pub fn file(self, path: &str, content: impl AsRef<[u8]>) -> Self {
        let path = self.root.join(path);
        fs::create_dir_all(path.parent().expect("parent directory")).expect("directories");
        fs::write(path, content).expect("file");
        self
    }

    /// A property list; `entries` is XML.
    pub fn plist(self, path: &str, entries: &str) -> Self {
        let content = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<plist version=\"1.0\">{entries}</plist>"
        );
        self.file(path, content)
    }

    /// A database made by the statements of `sql`.
    pub fn database(self, path: &str, sql: &str) -> Self {
        let device = self.file(path, b"");
        let database = rusqlite::Connection::open(device.root.join(path)).expect("database");
        database.execute_batch(sql).expect("statements");
        device
    }

    /// Runs `analyzer` of `plugin` on the device.
    pub fn run(&self, plugin: fn() -> Plugin, analyzer: &str) -> TestRun {
        let mut fixture = Fixture::system("ios", &self.root);
        if let Some(data) = &self.data {
            fixture = fixture.mount("private/var", data);
        }
        Harness::new(plugin)
            .run(analyzer, fixture)
            .unwrap_or_else(|error| panic!("{analyzer}: {}", error.message))
    }

    /// What every analyzer of `plugin` finds, as text for a snapshot.
    pub fn snapshot(&self, plugin: fn() -> Plugin) -> String {
        let harness = Harness::new(plugin);
        harness
            .descriptor()
            .analyzers
            .iter()
            .map(|analyzer| {
                let run = self.run(plugin, &analyzer.id);
                format!("== {}\n{}", analyzer.id, run.snapshot())
            })
            .collect()
    }
}

/// Runs every analyzer of `plugin` on the extractions in the directory
/// `LOVELYCARVE_IOS_CORPUS` names, and writes what each finds to
/// `<that directory>/../found/<plugin>/<extraction>.txt`.
pub fn run_corpus(plugin: fn() -> Plugin) {
    let corpus = std::env::var_os("LOVELYCARVE_IOS_CORPUS").expect("LOVELYCARVE_IOS_CORPUS");
    let corpus = PathBuf::from(corpus);
    let id = Harness::new(plugin).descriptor().id.clone();
    let output = corpus.with_file_name("found").join(id);
    fs::create_dir_all(&output).expect("output directory");
    for entry in fs::read_dir(&corpus).expect("corpus") {
        let directory = entry.expect("extraction").path();
        let name = directory.file_name().expect("name").to_string_lossy();
        let found = Device::extracted(&directory).snapshot(plugin);
        fs::write(output.join(format!("{name}.txt")), &found).expect("output");
        let mut counts = Vec::new();
        for section in found.split("== ").skip(1) {
            let (analyzer, records) = section.split_once('\n').unwrap_or((section, ""));
            let lines = || records.lines().filter(|line| !line.starts_with(' '));
            let warnings = lines().filter(|line| line.starts_with("warning")).count();
            let records = lines().count() - warnings;
            if records + warnings > 0 {
                counts.push(format!("{analyzer} {records}/{warnings}"));
            }
        }
        println!("{name}: {}", counts.join("  "));
    }
}
