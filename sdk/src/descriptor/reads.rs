//! What an analyzer reads from other analyzers (`reads`), and the plugin
//! packages and host services a package requires.
//!
//! A read names a record type (`wechat.key`) or a trait (`@account`) and
//! the fields it uses with their kinds. The host finds the analyzers that
//! emit the type, runs the ones that have not run yet before the reader,
//! checks the fields against the producers' schemas and pins the runs the
//! reader sees when it starts.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use crate::schema::{traits, validate_identifier, validate_record_type, FieldKind, MAX_FIELDS};

/// Most reads one analyzer declares.
pub const MAX_READS: usize = 32;

/// The host services this SDK knows, with their versions.
pub const SERVICES: &[&str] = &["sqlite@1", "text@1", "plist@1", "registry@1"];

/// One record type, or one trait, an analyzer reads.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ReadDescriptor {
    /// A record type (`wechat.key`), or a trait prefixed with `@`
    /// (`@account`).
    #[serde(rename = "type")]
    pub source: String,
    /// The fields the analyzer uses (for a trait: its roles), with the kind
    /// each must have in the producers' schemas.
    pub fields: Vec<ReadField>,
    /// The analyzer runs without the records when no producer is installed
    /// or a producer fails; it then reads nothing.
    #[serde(default, skip_serializing_if = "is_false")]
    pub optional: bool,
    #[serde(default, skip_serializing_if = "ReadScope::is_target")]
    pub scope: ReadScope,
    /// The package expected to produce the records; listed in the package's
    /// `requires.plugins`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provided_by: Option<PluginRequirement>,
}

/// One field a read uses.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ReadField {
    pub id: String,
    pub kind: FieldKind,
}

/// Whose records a read sees.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ReadScope {
    /// The run's target and the targets it was found on (an application
    /// reads the records of its system and of the evidence).
    #[default]
    Target,
    /// Every target of the evidence.
    Evidence,
}

impl ReadScope {
    pub fn is_target(&self) -> bool {
        *self == Self::Target
    }
}

/// A plugin package and the versions of it that will do.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PluginRequirement {
    pub id: String,
    /// A semantic version requirement (`>=1.2`, `^2`).
    pub version: String,
}

fn is_false(value: &bool) -> bool {
    !*value
}

impl ReadDescriptor {
    /// The trait a trait read names (`account` for `@account`).
    pub fn trait_name(&self) -> Option<&str> {
        self.source.strip_prefix('@')
    }

    /// The kind field `id` must have.
    pub fn field_kind(&self, id: &str) -> Option<FieldKind> {
        self.fields
            .iter()
            .find(|field| field.id == id)
            .map(|field| field.kind)
    }

    pub(super) fn validate(&self) -> Result<(), String> {
        match self.trait_name() {
            Some(name) => {
                let definition = traits::definition(name)
                    .ok_or_else(|| format!("reads unknown trait {name}"))?;
                for field in &self.fields {
                    let role = definition
                        .roles
                        .iter()
                        .find(|role| role.name == field.id)
                        .ok_or_else(|| format!("trait {name} has no role {}", field.id))?;
                    if !role.kinds.iter().any(|kind| kind_reads(field.kind, *kind)) {
                        return Err(format!(
                            "trait {name} role {} cannot be read as {}",
                            field.id,
                            field.kind.as_str()
                        ));
                    }
                }
            }
            None => validate_record_type(&self.source)
                .map_err(|error| format!("reads {}: {error}", self.source))?,
        }
        if self.fields.is_empty() || self.fields.len() > MAX_FIELDS {
            return Err(format!(
                "a read of {} uses 1..={MAX_FIELDS} fields",
                self.source
            ));
        }
        let mut seen = HashSet::new();
        for field in &self.fields {
            validate_identifier("read field", &field.id)?;
            if !seen.insert(field.id.as_str()) {
                return Err(format!(
                    "a read of {} lists {} twice",
                    self.source, field.id
                ));
            }
        }
        if let Some(provider) = &self.provided_by {
            provider.validate()?;
        }
        Ok(())
    }
}

impl PluginRequirement {
    pub(super) fn validate(&self) -> Result<(), String> {
        super::validate_plugin_id(&self.id)?;
        let version = self.version.trim();
        if version.is_empty()
            || version.len() > 128
            || !version.bytes().all(|byte| {
                byte.is_ascii_alphanumeric()
                    || matches!(
                        byte,
                        b'.' | b'*' | b'^' | b'~' | b'<' | b'>' | b'=' | b',' | b' ' | b'-' | b'+'
                    )
            })
        {
            return Err(format!(
                "{}: {:?} is not a version requirement such as >=1.2",
                self.id, self.version
            ));
        }
        Ok(())
    }
}

/// Whether a read field of kind `wanted` reads values a producer stores
/// as `stored`: the same kind, or any text-like kind read as `text`.
pub fn kind_reads(wanted: FieldKind, stored: FieldKind) -> bool {
    wanted == stored
        || (wanted == FieldKind::Text
            && matches!(
                stored,
                FieldKind::Path
                    | FieldKind::Hash
                    | FieldKind::Ip
                    | FieldKind::Enum
                    | FieldKind::Url
            ))
}

/// Checks a package's requirements: known services, each once; required
/// plugins once each, other than the package itself.
pub(super) fn validate_requirements(
    package: &str,
    plugins: &[PluginRequirement],
    services: &[String],
) -> Result<(), String> {
    let mut seen = HashSet::new();
    for service in services {
        if !SERVICES.contains(&service.as_str()) {
            return Err(format!(
                "requires unknown service {service}; this SDK knows {}",
                SERVICES.join(", ")
            ));
        }
        if !seen.insert(service.as_str()) {
            return Err(format!("requires service {service} twice"));
        }
    }
    let mut seen = HashSet::new();
    for plugin in plugins {
        plugin.validate()?;
        if plugin.id == package {
            return Err("a package does not require itself".to_owned());
        }
        if !seen.insert(plugin.id.as_str()) {
            return Err(format!("requires plugin {} twice", plugin.id));
        }
    }
    Ok(())
}
