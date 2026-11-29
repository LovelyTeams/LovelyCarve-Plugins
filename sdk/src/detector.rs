//! Detectors: declarative rules that find targets on the evidence.
//!
//! The host identifies operating systems itself (`os.linux`, `os.ios`); a
//! plugin adds kinds of its own (`app.chrome`) with a detector. A detector
//! looks in the view of a parent target — the whole evidence, or an
//! identified system — for directories matching its `roots` that hold every
//! one of its `markers`; each such directory becomes a target of its kind,
//! found under that parent:
//!
//! ```ignore
//! Detector::new("app.chrome")
//!     .on("os.windows")
//!     .roots(["Users/*/AppData/Local/Google/Chrome/User Data/*"])
//!     .marker("History")
//!     .label("Chrome {1}/{2}")
//! ```
//!
//! Root patterns are view paths; `*` and `?` match inside one name and
//! letters match ASCII case-insensitively, `**` is not allowed. `{n}` in the
//! label is the name the n-th segment with a wildcard matched. The host
//! evaluates detectors without running plugin code, by the rules in
//! [`DetectorDescriptor::find`], and so does the SDK's test harness.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use crate::{
    descriptor::{TargetPattern, SYSTEM_NAMESPACE},
    glob::Glob,
};

/// Most detectors one plugin declares.
pub const MAX_DETECTORS: usize = 64;
/// Most root patterns (and most markers) of one detector.
pub const MAX_PATTERNS: usize = 16;
/// Most targets one detector finds on one parent target.
pub const MAX_TARGETS: usize = 1024;
/// Most directory listings one detector reads on one parent target.
pub const MAX_LISTINGS: usize = 4096;
/// Longest label template.
const MAX_LABEL_CHARS: usize = 256;

/// A detector as `plugin.json` declares it.
#[derive(Clone, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DetectorDescriptor {
    /// The kind of the targets found (`app.chrome`): a namespaced kind
    /// outside the `os` namespace.
    pub kind: String,
    /// Where to look: `evidence`, `os.*` or `os.<family>`.
    pub on: String,
    /// Directory patterns in the parent's view.
    pub roots: Vec<String>,
    /// Paths, relative to a matching directory, that must all exist.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub markers: Vec<String>,
    /// The target's display name; `{n}` is the name the n-th wildcard
    /// segment matched.
    pub label: String,
}

impl DetectorDescriptor {
    /// Checks the kind, the parent pattern, the roots, the markers and the
    /// label's placeholders.
    pub fn validate(&self) -> Result<(), String> {
        match TargetPattern::parse(&self.kind)? {
            TargetPattern::Kind {
                namespace,
                name: Some(_),
            } if namespace != SYSTEM_NAMESPACE => {}
            TargetPattern::Kind { .. } | TargetPattern::Evidence | TargetPattern::File => {
                return Err(format!(
                    "kind {:?} must be one <namespace>.<kind> outside the {SYSTEM_NAMESPACE} namespace",
                    self.kind
                ));
            }
        }
        match TargetPattern::parse(&self.on)? {
            TargetPattern::Evidence => {}
            TargetPattern::Kind { namespace, .. } if namespace == SYSTEM_NAMESPACE => {}
            TargetPattern::Kind { .. } | TargetPattern::File => {
                return Err(format!(
                    "on {:?} must be evidence, {SYSTEM_NAMESPACE}.* or {SYSTEM_NAMESPACE}.<family>",
                    self.on
                ));
            }
        }
        if self.roots.is_empty() || self.roots.len() > MAX_PATTERNS {
            return Err(format!(
                "a detector declares 1..={MAX_PATTERNS} root patterns"
            ));
        }
        let mut wildcards = usize::MAX;
        for root in &self.roots {
            let glob = Glob::new(root).map_err(|error| format!("root {root:?}: {error}"))?;
            if glob.is_recursive() {
                return Err(format!("root {root:?}: ** is not allowed"));
            }
            wildcards = wildcards.min(segments(root).filter(|part| is_wildcard(part)).count());
        }
        if self.markers.len() > MAX_PATTERNS {
            return Err(format!(
                "a detector declares at most {MAX_PATTERNS} markers"
            ));
        }
        for marker in &self.markers {
            let valid = !marker.trim().is_empty()
                && segments(marker).all(|part| {
                    !part.is_empty()
                        && part != "."
                        && part != ".."
                        && !is_wildcard(part)
                        && !part.contains(['\\', '\0'])
                });
            if !valid {
                return Err(format!(
                    "marker {marker:?} must be a relative path without wildcards"
                ));
            }
        }
        if self.label.trim().is_empty() || self.label.chars().count() > MAX_LABEL_CHARS {
            return Err(format!("label must be 1..={MAX_LABEL_CHARS} characters"));
        }
        for placeholder in placeholders(&self.label) {
            if placeholder == 0 || placeholder > wildcards {
                return Err(format!(
                    "label {:?}: {{{placeholder}}} names no wildcard segment of every root",
                    self.label
                ));
            }
        }
        Ok(())
    }

    /// Whether the detector looks in targets of `kind` (`evidence`,
    /// `os.linux`).
    pub fn looks_in(&self, kind: &str) -> bool {
        TargetPattern::parse(&self.on).is_ok_and(|pattern| pattern.matches(kind))
    }

    /// The directories of `tree` this detector finds, in path order: every
    /// directory a root pattern matches that holds all markers, at most
    /// [`MAX_TARGETS`] of them, after at most [`MAX_LISTINGS`] directory
    /// listings.
    pub fn find(&self, tree: &dyn DirectoryTree) -> Findings {
        let mut findings = Findings::default();
        let mut seen = HashSet::new();
        let mut listings = 0;
        'roots: for root in &self.roots {
            let Some(candidates) = expand(root, tree, &mut listings) else {
                findings.truncated = true;
                break;
            };
            for (path, captures) in candidates {
                if !seen.insert(path.clone()) {
                    continue;
                }
                let marked = self
                    .markers
                    .iter()
                    .all(|marker| tree.exists(&join(&path, marker)));
                if !marked {
                    continue;
                }
                if findings.found.len() == MAX_TARGETS {
                    findings.truncated = true;
                    break 'roots;
                }
                findings.found.push(Found {
                    label: render_label(&self.label, &captures),
                    path,
                });
            }
        }
        findings
            .found
            .sort_by(|left, right| left.path.cmp(&right.path));
        findings
    }
}

/// A directory tree a detector walks: the parent target's view.
pub trait DirectoryTree {
    /// The names of the directories directly in `path` (`""` is the root);
    /// none when it cannot be listed.
    fn directories(&self, path: &str) -> Vec<String>;
    /// Whether something exists at `path`.
    fn exists(&self, path: &str) -> bool;
}

/// What one detector found on one parent target.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Findings {
    pub found: Vec<Found>,
    /// The target or listing limit cut the search short.
    pub truncated: bool,
}

/// One directory a detector found.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Found {
    /// The directory's path in the parent's view.
    pub path: String,
    pub label: String,
}

/// Every directory matching `root`, with the names its wildcard segments
/// matched; `None` once the listing budget runs out.
fn expand(
    root: &str,
    tree: &dyn DirectoryTree,
    listings: &mut usize,
) -> Option<Vec<(String, Vec<String>)>> {
    let mut frontier: Vec<(String, Vec<String>)> = vec![(String::new(), Vec::new())];
    for segment in segments(root) {
        let glob = Glob::new(segment).ok()?;
        let wildcard = is_wildcard(segment);
        let mut next = Vec::new();
        for (path, captures) in &frontier {
            if *listings == MAX_LISTINGS {
                return None;
            }
            *listings += 1;
            for name in tree.directories(path) {
                if glob.matches(&name) {
                    let mut captures = captures.clone();
                    if wildcard {
                        captures.push(name.clone());
                    }
                    next.push((join(path, &name), captures));
                }
            }
        }
        if next.is_empty() {
            return Some(Vec::new());
        }
        frontier = next;
    }
    Some(frontier)
}

fn segments(path: &str) -> impl Iterator<Item = &str> {
    path.trim_matches('/').split('/')
}

fn is_wildcard(segment: &str) -> bool {
    segment.contains(['*', '?'])
}

fn join(path: &str, name: &str) -> String {
    let name = name.trim_matches('/');
    if path.is_empty() {
        name.to_owned()
    } else {
        format!("{path}/{name}")
    }
}

/// The `{n}` placeholders of a label template.
fn placeholders(template: &str) -> Vec<usize> {
    let mut found = Vec::new();
    let mut rest = template;
    while let Some(start) = rest.find('{') {
        rest = &rest[start + 1..];
        let Some(end) = rest.find('}') else {
            break;
        };
        if let Ok(index) = rest[..end].parse() {
            found.push(index);
        }
        rest = &rest[end + 1..];
    }
    found
}

fn render_label(template: &str, captures: &[String]) -> String {
    let mut label = template.to_owned();
    for (index, capture) in captures.iter().enumerate() {
        label = label.replace(&format!("{{{}}}", index + 1), capture);
    }
    label
}

/// A detector of a plugin (see the module docs): `Plugin::detector`.
#[derive(Clone, Debug, PartialEq)]
pub struct Detector(pub(crate) DetectorDescriptor);

impl Detector {
    /// A detector of targets of `kind` (`app.chrome`). Give it where to
    /// look, its root patterns and a label.
    pub fn new(kind: impl Into<String>) -> Self {
        let kind = kind.into();
        Self(DetectorDescriptor {
            label: kind.clone(),
            kind,
            on: String::new(),
            roots: Vec::new(),
            markers: Vec::new(),
        })
    }

    /// Where to look: `evidence`, `os.*` or `os.<family>`.
    pub fn on(mut self, target: impl Into<String>) -> Self {
        self.0.on = target.into();
        self
    }

    /// Directory patterns in the parent's view.
    pub fn roots<I, S>(mut self, patterns: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.0.roots.extend(patterns.into_iter().map(Into::into));
        self
    }

    /// A path a matching directory must hold.
    pub fn marker(mut self, path: impl Into<String>) -> Self {
        self.0.markers.push(path.into());
        self
    }

    /// The target's display name (`Chrome {1}/{2}`).
    pub fn label(mut self, template: impl Into<String>) -> Self {
        self.0.label = template.into();
        self
    }

    pub fn descriptor(&self) -> &DetectorDescriptor {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    /// Directories by path, and the files that exist.
    #[derive(Default)]
    struct Tree {
        directories: BTreeMap<String, Vec<String>>,
        files: HashSet<String>,
    }

    impl Tree {
        /// Paths ending in `/` are directories, the others files.
        fn new(paths: &[&str]) -> Self {
            let mut tree = Self::default();
            for path in paths {
                let (path, file) = match path.strip_suffix('/') {
                    Some(directory) => (directory, false),
                    None => (*path, true),
                };
                let parts: Vec<&str> = path.split('/').collect();
                for depth in 0..parts.len() {
                    let current = parts[..=depth].join("/");
                    if depth + 1 == parts.len() && file {
                        tree.files.insert(current);
                        continue;
                    }
                    tree.directories.entry(current).or_default();
                    let children = tree
                        .directories
                        .entry(parts[..depth].join("/"))
                        .or_default();
                    let name = parts[depth].to_owned();
                    if !children.contains(&name) {
                        children.push(name);
                    }
                }
            }
            tree
        }
    }

    impl DirectoryTree for Tree {
        fn directories(&self, path: &str) -> Vec<String> {
            self.directories.get(path).cloned().unwrap_or_default()
        }

        fn exists(&self, path: &str) -> bool {
            self.files.contains(path) || self.directories.contains_key(path)
        }
    }

    fn chrome() -> DetectorDescriptor {
        Detector::new("app.chrome")
            .on("os.windows")
            .roots(["Users/*/AppData/Local/Google/Chrome/User Data/*"])
            .marker("History")
            .label("Chrome {1}/{2}")
            .0
    }

    #[test]
    fn detectors_validate_kinds_roots_markers_and_labels() {
        chrome().validate().expect("valid");
        let invalid = [
            DetectorDescriptor {
                kind: "os.android".to_owned(),
                ..chrome()
            },
            DetectorDescriptor {
                kind: "app.*".to_owned(),
                ..chrome()
            },
            DetectorDescriptor {
                on: "app.chrome".to_owned(),
                ..chrome()
            },
            DetectorDescriptor {
                on: "file".to_owned(),
                ..chrome()
            },
            DetectorDescriptor {
                roots: vec!["Users/**/History".to_owned()],
                ..chrome()
            },
            DetectorDescriptor {
                roots: Vec::new(),
                ..chrome()
            },
            DetectorDescriptor {
                markers: vec!["*.db".to_owned()],
                ..chrome()
            },
            DetectorDescriptor {
                markers: vec!["../History".to_owned()],
                ..chrome()
            },
            DetectorDescriptor {
                label: "Chrome {3}".to_owned(),
                ..chrome()
            },
            DetectorDescriptor {
                label: "Chrome {0}".to_owned(),
                ..chrome()
            },
        ];
        for detector in invalid {
            assert!(detector.validate().is_err(), "{detector:?}");
        }
        let evidence = DetectorDescriptor {
            on: "evidence".to_owned(),
            roots: vec!["*/Users/*/AppData/Local/Google/Chrome/User Data/*".to_owned()],
            label: "Chrome {2}/{3}".to_owned(),
            ..chrome()
        };
        evidence.validate().expect("evidence detector");
        assert!(evidence.looks_in("evidence"));
        assert!(chrome().looks_in("os.windows"));
        assert!(!chrome().looks_in("os.linux"));
    }

    #[test]
    fn directories_with_every_marker_become_targets_named_by_their_wildcards() {
        let tree = Tree::new(&[
            "Users/alice/AppData/Local/Google/Chrome/User Data/Default/History",
            "Users/alice/AppData/Local/Google/Chrome/User Data/Profile 1/History",
            "Users/alice/AppData/Local/Google/Chrome/User Data/Crashpad/",
            "Users/bob/appdata/local/google/chrome/user data/Default/History",
            "Users/carol/Documents/",
        ]);
        let findings = chrome().find(&tree);
        assert_eq!(
            findings,
            Findings {
                found: vec![
                    Found {
                        path: "Users/alice/AppData/Local/Google/Chrome/User Data/Default"
                            .to_owned(),
                        label: "Chrome alice/Default".to_owned(),
                    },
                    Found {
                        path: "Users/alice/AppData/Local/Google/Chrome/User Data/Profile 1"
                            .to_owned(),
                        label: "Chrome alice/Profile 1".to_owned(),
                    },
                    Found {
                        path: "Users/bob/appdata/local/google/chrome/user data/Default".to_owned(),
                        label: "Chrome bob/Default".to_owned(),
                    },
                ],
                truncated: false,
            }
        );
    }

    #[test]
    fn the_target_limit_cuts_the_search_short() {
        let paths: Vec<String> = (0..=MAX_TARGETS)
            .map(|index| format!("data/{index:05}/"))
            .collect();
        let paths: Vec<&str> = paths.iter().map(String::as_str).collect();
        let detector = DetectorDescriptor {
            kind: "app.demo".to_owned(),
            on: "evidence".to_owned(),
            roots: vec!["data/*".to_owned()],
            markers: Vec::new(),
            label: "Demo {1}".to_owned(),
        };
        let findings = detector.find(&Tree::new(&paths));
        assert_eq!(findings.found.len(), MAX_TARGETS);
        assert!(findings.truncated);
    }
}
