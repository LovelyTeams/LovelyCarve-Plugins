//! Finding the files of many records.

use std::{
    cell::RefCell,
    collections::{BTreeSet, HashMap},
};

use lovelycarve_plugin::{FileLocation, Result, View};

/// Paths of the files below `directory`, a few levels deep: apps sort attachments
/// by conversation or date.
pub fn files_below(view: &View, directory: &str) -> Result<Vec<String>> {
    fn collect(view: &View, directory: &str, levels: u8, paths: &mut Vec<String>) -> Result<()> {
        for node in view.list_or_empty(directory)? {
            let path = format!("{directory}/{}", node.name);
            if node.is_file() {
                paths.push(path);
            } else if node.is_dir() && levels > 0 {
                collect(view, &path, levels - 1, paths)?;
            }
        }
        Ok(())
    }
    let mut paths = Vec::new();
    collect(view, directory, 4, &mut paths)?;
    Ok(paths)
}

/// Directories of a view, each listed once: attachments are looked up by the
/// names their messages could have given them, and most have none.
pub struct Directories<'a> {
    view: &'a View,
    listed: RefCell<HashMap<String, BTreeSet<String>>>,
}

impl<'a> Directories<'a> {
    pub fn new(view: &'a View) -> Self {
        Self {
            view,
            listed: RefCell::default(),
        }
    }

    /// The first file of `names` in `directory`.
    pub fn file(&self, directory: &str, names: &[String]) -> Result<Option<FileLocation>> {
        if !self.listed.borrow().contains_key(directory) {
            let files = self
                .view
                .list_or_empty(directory)?
                .into_iter()
                .filter(|node| node.is_file())
                .map(|node| node.name)
                .collect();
            self.listed.borrow_mut().insert(directory.to_owned(), files);
        }
        let listed = self.listed.borrow();
        let found = listed
            .get(directory)
            .and_then(|files| names.iter().find(|name| files.contains(*name)));
        match found {
            Some(name) => self.view.file(&format!("{directory}/{name}")),
            None => Ok(None),
        }
    }

    /// The first file of `directory` whose name before the extension is `stem`.
    pub fn named(&self, directory: &str, stem: &str) -> Result<Option<FileLocation>> {
        self.file(directory, &[])?;
        let name = self.listed.borrow().get(directory).and_then(|files| {
            files
                .range(stem.to_owned()..)
                .take_while(|name| name.starts_with(stem))
                .find(|name| name[stem.len()..].is_empty() || name[stem.len()..].starts_with('.'))
                .cloned()
        });
        match name {
            Some(name) => self.view.file(&format!("{directory}/{name}")),
            None => Ok(None),
        }
    }
}
