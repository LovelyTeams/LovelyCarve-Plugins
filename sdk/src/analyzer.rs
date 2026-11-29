//! Analyzers: what a plugin can run, declared next to the code that runs it.
//!
//! An [`Analyzer`] does one thing on one kind of target and declares the
//! record types it emits. Its declaration becomes part of the package
//! descriptor ([`crate::descriptor`]); the host schedules, publishes and
//! re-runs every analyzer on its own, so re-running one never replaces the
//! results of another.
//!
//! ```ignore
//! Analyzer::new("users", users)
//!     .label("用户列表")
//!     .target("os.linux")
//!     .category("baseinfo")
//!     .emits::<User>()
//!     .provides(["users"])
//! ```

use crate::{
    descriptor::{AnalyzerDescriptor, OptionDescriptor, OptionKind, OptionValue, Trigger},
    record::{profile_fact_schema, Record, PROFILE_FACT},
    schema::{Choice, RecordSchema},
    Result, Run,
};

/// The code of an analyzer. `run` executes on a host worker thread and may
/// block. It emits records as it goes ([`Run::emit`] and friends) and
/// returns once the analysis is complete; an error discards everything the
/// run emitted. Host calls fail with `CANCELLED` once the run is cancelled;
/// CPU-only loops should poll [`Run::check_cancelled`].
pub trait Analyze: Send + Sync {
    fn run(&self, run: &Run) -> Result<()>;
}

impl<F> Analyze for F
where
    F: Fn(&Run) -> Result<()> + Send + Sync,
{
    fn run(&self, run: &Run) -> Result<()> {
        self(run)
    }
}

/// One analyzer of a plugin (see the module docs).
pub struct Analyzer {
    pub(crate) descriptor: AnalyzerDescriptor,
    /// Schemas of the record types `emits::<R>()` named.
    pub(crate) schemas: Vec<RecordSchema>,
    pub(crate) code: Box<dyn Analyze>,
}

impl Analyzer {
    /// An analyzer with id `id` (a lowercase identifier) running `code`.
    /// Give it a label, a target and the record types it emits.
    pub fn new(id: impl Into<String>, code: impl Analyze + 'static) -> Self {
        let id = id.into();
        Self {
            descriptor: AnalyzerDescriptor {
                label: id.clone(),
                id,
                target: String::new(),
                category: "analysis".to_owned(),
                trigger: Trigger::Manual,
                emits: Vec::new(),
                provides: Vec::new(),
                requires: Vec::new(),
                reads: Vec::new(),
                inputs: Vec::new(),
                extensions: Vec::new(),
                mime_types: Vec::new(),
                internal: false,
                single_instance: true,
                options: Vec::new(),
                sqlite: None,
                lines: None,
                keyvalue: None,
            },
            schemas: Vec::new(),
            code: Box::new(code),
        }
    }

    pub fn id(&self) -> &str {
        &self.descriptor.id
    }

    /// The default (Chinese) display name; `analyzer.<id>` in a locale file
    /// translates it.
    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.descriptor.label = label.into();
        self
    }

    /// What the analyzer runs on: `os.<family>` (one detected system of that
    /// family, such as `os.linux`), `os.*` (any detected system), `evidence`
    /// (every volume of the evidence) or `file` (the files the user
    /// selected).
    pub fn target(mut self, target: impl Into<String>) -> Self {
        self.descriptor.target = target.into();
        self
    }

    /// The result tree category (`baseinfo`); `analysis` by default.
    pub fn category(mut self, category: impl Into<String>) -> Self {
        self.descriptor.category = category.into();
        self
    }

    /// Runs on its own when evidence comes online, or once the facts it
    /// requires are published.
    pub fn automatic(mut self) -> Self {
        self.descriptor.trigger = Trigger::Auto;
        self
    }

    /// Declares a record type the analyzer emits and registers its schema.
    pub fn emits<R: Record>(mut self) -> Self {
        self.push_emitted(R::TYPE);
        self.schemas.push(R::schema());
        self
    }

    /// Declares a record type registered on the plugin itself
    /// ([`crate::Plugin::schema`], for run-time schemas).
    pub fn emits_type(mut self, record_type: impl Into<String>) -> Self {
        self.push_emitted(&record_type.into());
        self
    }

    /// Profile facts a successful run publishes ([`Run::provide`]). The
    /// analyzer then also emits the built-in `profile.fact` records.
    pub fn provides<I, S>(mut self, facts: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.descriptor
            .provides
            .extend(facts.into_iter().map(Into::into));
        if !self
            .descriptor
            .emits
            .iter()
            .any(|kind| kind == PROFILE_FACT)
        {
            self.descriptor.emits.push(PROFILE_FACT.to_owned());
            self.schemas.push(profile_fact_schema());
        }
        self
    }

    /// Reads the records of other analyzers ([`crate::reads`]): the host
    /// runs their producers first when they have not run on the target yet,
    /// and [`Run::read`] serves the records.
    pub fn reads(mut self, reads: crate::reads::Reads) -> Self {
        self.descriptor.reads.push(reads.into_descriptor());
        self
    }

    /// Profile facts an automatic run waits for.
    pub fn requires<I, S>(mut self, facts: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.descriptor
            .requires
            .extend(facts.into_iter().map(Into::into));
        self
    }

    /// View path patterns the host resolves into the run's inputs before it
    /// starts (`etc/passwd`, `home/*/.bash_history`).
    pub fn inputs<I, S>(mut self, patterns: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.descriptor
            .inputs
            .extend(patterns.into_iter().map(Into::into));
        self
    }

    /// File analyzers: the file name extensions accepted (lowercase, no dot).
    pub fn extensions<I, S>(mut self, extensions: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.descriptor
            .extensions
            .extend(extensions.into_iter().map(Into::into));
        self
    }

    /// File analyzers: the MIME types accepted.
    pub fn mime_types<I, S>(mut self, mime_types: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.descriptor
            .mime_types
            .extend(mime_types.into_iter().map(Into::into));
        self
    }

    /// Hidden from the default task list.
    pub fn internal(mut self) -> Self {
        self.descriptor.internal = true;
        self
    }

    /// Allows several unfinished tasks on the same target.
    pub fn multiple_instances(mut self) -> Self {
        self.descriptor.single_instance = false;
        self
    }

    /// An option the user picks before a run ([`Run::options`]).
    pub fn option(mut self, option: AnalyzerOption) -> Self {
        self.descriptor.options.push(option.0);
        self
    }

    fn push_emitted(&mut self, record_type: &str) {
        if !self.descriptor.emits.iter().any(|kind| kind == record_type) {
            self.descriptor.emits.push(record_type.to_owned());
        }
    }
}

/// An option of an analyzer (see [`Analyzer::option`]).
#[derive(Clone, Debug, PartialEq)]
pub struct AnalyzerOption(pub(crate) OptionDescriptor);

impl AnalyzerOption {
    fn new(id: impl Into<String>, label: impl Into<String>, kind: OptionKind) -> Self {
        Self(OptionDescriptor {
            id: id.into(),
            kind,
            label: label.into(),
            choices: Vec::new(),
            default: None,
        })
    }

    /// Any subset of the choices; an empty selection selects all
    /// ([`crate::Options::wants`]).
    pub fn multi(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self::new(id, label, OptionKind::Multi)
    }

    /// Exactly one of the choices.
    pub fn choice(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self::new(id, label, OptionKind::Choice)
    }

    pub fn flag(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self::new(id, label, OptionKind::Flag)
    }

    pub fn text(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self::new(id, label, OptionKind::Text)
    }

    /// Adds a choice to a `multi` or `choice` option.
    pub fn with_choice(mut self, id: impl Into<String>, label: impl Into<String>) -> Self {
        self.0.choices.push(Choice {
            id: id.into(),
            label: label.into(),
        });
        self
    }

    /// The value used when the user picks none.
    pub fn default_value(mut self, value: OptionValue) -> Self {
        self.0.default = Some(value);
        self
    }
}
