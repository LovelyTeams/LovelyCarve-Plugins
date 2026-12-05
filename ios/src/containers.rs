//! The apps behind the containers of a device.

use std::{cell::RefCell, collections::HashMap};

use lovelycarve_plugin::{Result, Run};

use crate::{property_list, Dictionary, APPS};

/// Which app each container belongs to; looked up once for each.
#[derive(Default)]
pub struct Containers(RefCell<HashMap<String, Option<String>>>);

impl Containers {
    /// The identifier of the app or group whose container holds `path`
    /// (`private/var/mobile/Containers/Data/Application/<container>/…`).
    pub fn owner(&self, run: &Run, path: &str) -> Result<Option<String>> {
        let Some(container) = container(path) else {
            return Ok(None);
        };
        if let Some(owner) = self.0.borrow().get(container) {
            return Ok(owner.clone());
        }
        let metadata = property_list(
            run,
            &format!("{container}/.com.apple.mobile_container_manager.metadata.plist"),
        )?;
        let owner = metadata
            .as_ref()
            .and_then(|metadata| Dictionary::of(metadata.value()))
            .and_then(|metadata| metadata.text("MCMMetadataIdentifier"))
            .or_else(|| {
                // A backup names containers after their apps.
                let name = container.rsplit('/').next()?;
                name.contains('.').then(|| name.to_owned())
            });
        self.0
            .borrow_mut()
            .insert(container.to_owned(), owner.clone());
        Ok(owner)
    }

    /// The data container of the app `identifier`.
    pub fn data(&self, run: &Run, identifier: &str) -> Result<Option<String>> {
        for node in run.require_view()?.list_or_empty(APPS)? {
            let container = format!("{APPS}/{}", node.name);
            if node.is_dir() && self.owner(run, &container)?.as_deref() == Some(identifier) {
                return Ok(Some(container));
            }
        }
        Ok(None)
    }
}

/// The container directory `path` is in.
fn container(path: &str) -> Option<&str> {
    const DIRECTORY: &str = "/containers/";
    let start = path.to_ascii_lowercase().find(DIRECTORY)? + DIRECTORY.len();
    // `Data/Application/<container>`, `Shared/AppGroup/<container>`, …
    let end = path[start..]
        .match_indices('/')
        .nth(2)
        .map_or(path.len(), |(end, _)| start + end);
    Some(&path[..end])
}

#[cfg(test)]
mod tests {
    use super::container;

    #[test]
    fn a_container_is_three_directories_below_containers() {
        assert_eq!(
            container("private/var/mobile/Containers/Data/Application/ID/Library/a.db"),
            Some("private/var/mobile/Containers/Data/Application/ID")
        );
        assert_eq!(
            container("private/var/containers/Bundle/Application/ID"),
            Some("private/var/containers/Bundle/Application/ID")
        );
        assert_eq!(container("private/var/mobile/Library/a.db"), None);
    }
}
