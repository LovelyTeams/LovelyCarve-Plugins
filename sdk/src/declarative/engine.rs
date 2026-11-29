//! The code of a declarative analyzer: its engine applied to every input
//! file, in input order. An input the engine cannot read (not a SQLite
//! database, an undecodable text) leaves a warning and the run goes on;
//! cancellation ends it.

use std::{collections::BTreeMap, sync::Arc};

use regex::{Captures, Regex};
use rmpv::Value;

use super::values::{self, Raw};
use crate::{
    analyzer::Analyze,
    descriptor::{
        compile_rule_pattern, AnalyzerDescriptor, Engine, FieldRule, KeyValueFormat, LineSource,
        SECTION,
    },
    schema::RecordSchema,
    Error, FileRef, Result, Run,
};

/// One schema field and where it takes its value.
struct Mapping {
    /// The column, group or key (the field's id unless the rule names one).
    from: String,
    rule: Option<FieldRule>,
}

enum Rule {
    Sqlite {
        query: String,
    },
    Lines {
        pattern: Regex,
        skip: Option<Regex>,
        encoding: Option<String>,
        source: LineSource,
    },
    KeyValue {
        format: KeyValueFormat,
        separator: String,
        encoding: Option<String>,
    },
}

/// An analyzer's engine, ready to run.
pub(super) struct EngineCode {
    schema: Arc<RecordSchema>,
    mappings: Vec<Mapping>,
    rule: Rule,
}

impl EngineCode {
    pub(super) fn new(
        analyzer: &AnalyzerDescriptor,
        schema: Arc<RecordSchema>,
    ) -> Result<Self, String> {
        let engine = analyzer
            .engine()
            .ok_or_else(|| "the analyzer has no engine".to_owned())?;
        let rules = engine.fields();
        let mappings = schema
            .fields
            .iter()
            .map(|field| {
                let rule = rules.get(&field.id).cloned();
                let from = rule
                    .as_ref()
                    .map(|rule| rule.from.clone())
                    .filter(|from| !from.is_empty())
                    .unwrap_or_else(|| field.id.clone());
                Mapping { from, rule }
            })
            .collect();
        let rule = match engine {
            Engine::Sqlite(rule) => Rule::Sqlite {
                query: rule.query.clone(),
            },
            Engine::Lines(rule) => Rule::Lines {
                pattern: compile_rule_pattern(&rule.pattern, "pattern")?,
                skip: rule
                    .skip
                    .as_deref()
                    .map(|skip| compile_rule_pattern(skip, "skip"))
                    .transpose()?,
                encoding: rule.encoding.clone(),
                source: rule.source,
            },
            Engine::KeyValue(rule) => Rule::KeyValue {
                format: rule.format,
                separator: rule.separator.clone().unwrap_or_else(|| "=".to_owned()),
                encoding: rule.encoding.clone(),
            },
        };
        Ok(Self {
            schema,
            mappings,
            rule,
        })
    }

    /// The record's values, one per schema field; `None` when every field
    /// is empty.
    fn values(&self, mut raw: impl FnMut(&str) -> Raw) -> Option<Vec<Value>> {
        let values: Vec<Value> = self
            .schema
            .fields
            .iter()
            .zip(&self.mappings)
            .map(|(field, mapping)| values::value(field, mapping.rule.as_ref(), raw(&mapping.from)))
            .collect();
        (!values.iter().all(Value::is_nil)).then_some(values)
    }

    fn sqlite(&self, run: &Run, input: &FileRef, query: &str) -> Result<()> {
        let database = input.sqlite()?;
        for row in database.query(query, ())? {
            let row = row?;
            let column = |name: &str| {
                let index = row
                    .columns()
                    .iter()
                    .position(|column| column == name)
                    .or_else(|| {
                        row.columns()
                            .iter()
                            .position(|column| column.eq_ignore_ascii_case(name))
                    });
                index
                    .and_then(|index| row.values().get(index))
                    .map_or(Raw::Missing, Raw::of_sql)
            };
            if let Some(values) = self.values(column) {
                run.record_values(&self.schema.record_type, values)
                    .from(input)
                    .emit()?;
            }
        }
        Ok(())
    }

    fn lines(
        &self,
        run: &Run,
        input: &FileRef,
        (pattern, skip, encoding, source): (&Regex, Option<&Regex>, Option<&str>, LineSource),
    ) -> Result<()> {
        let mut text = input.text(encoding)?;
        for line in text.lines() {
            let line = line?;
            if skip.is_some_and(|skip| skip.is_match(&line.text)) {
                continue;
            }
            let Some(captures) = pattern.captures(&line.text) else {
                continue;
            };
            let Some(values) = self.values(|from| group(&captures, from)) else {
                continue;
            };
            let emit = run
                .record_values(&self.schema.record_type, values)
                .from(input);
            let emit = match source {
                LineSource::Line => emit.note(format!("第 {} 行", line.number)),
                LineSource::File => emit,
            };
            emit.emit()?;
        }
        Ok(())
    }

    fn keyvalue(
        &self,
        run: &Run,
        input: &FileRef,
        (format, separator, encoding): (KeyValueFormat, &str, Option<&str>),
    ) -> Result<()> {
        let mut text = input.text(encoding)?;
        let mut current = match format {
            KeyValueFormat::Keyvalue => Some(Section::default()),
            KeyValueFormat::Ini => None,
        };
        for line in text.lines() {
            let line = line?;
            let trimmed = line.text.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with(';') {
                continue;
            }
            if format == KeyValueFormat::Ini && trimmed.starts_with('[') && trimmed.ends_with(']') {
                if let Some(section) = current.take() {
                    self.emit_section(run, input, format, section)?;
                }
                current = Some(Section {
                    name: trimmed[1..trimmed.len() - 1].trim().to_owned(),
                    lines: (line.number, line.number),
                    values: BTreeMap::new(),
                });
                continue;
            }
            let Some(section) = current.as_mut() else {
                continue;
            };
            let Some((key, value)) = trimmed.split_once(separator) else {
                continue;
            };
            section
                .values
                .insert(key.trim().to_owned(), unquote(value.trim()).to_owned());
            if section.lines.0 == 0 {
                section.lines.0 = line.number;
            }
            section.lines.1 = line.number;
        }
        if let Some(section) = current {
            self.emit_section(run, input, format, section)?;
        }
        Ok(())
    }

    fn emit_section(
        &self,
        run: &Run,
        input: &FileRef,
        format: KeyValueFormat,
        section: Section,
    ) -> Result<()> {
        let Some(values) = self.values(|from| match (from, format) {
            (SECTION, KeyValueFormat::Ini) => Raw::Text(section.name.clone()),
            _ => section
                .values
                .get(from)
                .map_or(Raw::Missing, |value| Raw::Text(value.clone())),
        }) else {
            return Ok(());
        };
        let emit = run
            .record_values(&self.schema.record_type, values)
            .from(input);
        let emit = match (format, section.lines) {
            (KeyValueFormat::Ini, (first, last)) if last > first => {
                emit.note(format!("第 {first}–{last} 行"))
            }
            (KeyValueFormat::Ini, (first, _)) => emit.note(format!("第 {first} 行")),
            (KeyValueFormat::Keyvalue, _) => emit,
        };
        emit.emit()
    }
}

/// The keys of one `keyvalue` file or ini section.
#[derive(Default)]
struct Section {
    name: String,
    /// First and last line number.
    lines: (u64, u64),
    values: BTreeMap<String, String>,
}

/// The text of group `from` (a number or a name).
fn group(captures: &Captures<'_>, from: &str) -> Raw {
    let found = match from.parse::<usize>() {
        Ok(index) => captures.get(index),
        Err(_) => captures.name(from),
    };
    found.map_or(Raw::Missing, |found| Raw::Text(found.as_str().to_owned()))
}

/// One pair of matching surrounding quotes removed.
fn unquote(value: &str) -> &str {
    let bytes = value.as_bytes();
    match (bytes.first(), bytes.last()) {
        (Some(first), Some(last))
            if bytes.len() >= 2 && first == last && matches!(first, b'"' | b'\'') =>
        {
            &value[1..value.len() - 1]
        }
        _ => value,
    }
}

impl Analyze for EngineCode {
    fn run(&self, run: &Run) -> Result<()> {
        let inputs = run.inputs();
        let total = inputs.len() as u64;
        for (index, input) in inputs.iter().enumerate() {
            run.check_cancelled()?;
            let read = match &self.rule {
                Rule::Sqlite { query } => self.sqlite(run, input, query),
                Rule::Lines {
                    pattern,
                    skip,
                    encoding,
                    source,
                } => self.lines(
                    run,
                    input,
                    (pattern, skip.as_ref(), encoding.as_deref(), *source),
                ),
                Rule::KeyValue {
                    format,
                    separator,
                    encoding,
                } => self.keyvalue(run, input, (*format, separator, encoding.as_deref())),
            };
            match read {
                Ok(()) => {}
                Err(error) if error.is_cancelled() => return Err(error),
                Err(error) => warn_unreadable(run, input, &error)?,
            }
            run.progress(index as u64 + 1, Some(total.max(1)), None)?;
        }
        if total == 0 {
            run.progress(1, Some(1), None)?;
        }
        Ok(())
    }
}

fn warn_unreadable(run: &Run, input: &FileRef, error: &Error) -> Result<()> {
    run.warn_file(
        input,
        "INPUT_UNREADABLE",
        format!("{}：{}", input.name(), error.message),
    )
}
