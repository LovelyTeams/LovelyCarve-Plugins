//! 服务列表 + 开机启动项: systemd units, `.wants` / `.requires` links and
//! SysV init.d scripts, read in one enumeration.

use std::collections::{BTreeMap, HashMap, HashSet};

use lovelycarve_plugin::{text::split_lines, Result, View};

use crate::{
    list_or_empty,
    records::{Autostart, Found, Origin, Service},
    text::{clean_optional, clean_text, strip},
};

pub struct Collected {
    pub services: Vec<Found<Service>>,
    pub autostart: Vec<Found<Autostart>>,
}

/// `Section.Key` → value; later assignments win.
pub fn parse_systemd_unit(text: &str) -> HashMap<String, String> {
    let mut values = HashMap::new();
    let mut section = "";
    for line in split_lines(text) {
        let line = strip(line);
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if let Some(name) = line
            .strip_prefix('[')
            .and_then(|line| line.strip_suffix(']'))
        {
            section = name;
            continue;
        }
        if let Some((key, value)) = line.split_once('=') {
            values.insert(format!("{section}.{}", strip(key)), strip(value).to_owned());
        }
    }
    values
}

/// LSB header fields of an init.d script head.
#[derive(Debug, Default, PartialEq)]
pub struct InitScriptHeader {
    pub description: Option<String>,
    pub default_start: Option<String>,
}

pub fn parse_init_script_header(head: &str) -> InitScriptHeader {
    let mut header = InitScriptHeader::default();
    for line in split_lines(head) {
        if let Some(value) = line.strip_prefix("# Short-Description:") {
            header.description = clean_text(value, 200);
        } else if let Some(value) = line.strip_prefix("# Description:") {
            if header.description.is_none() {
                header.description = clean_text(value, 200);
            }
        } else if let Some(value) = line.strip_prefix("# Default-Start:") {
            header.default_start = Some(strip(value).to_owned());
        }
    }
    header
}

/// A `.wants` / `.requires` link, until the unit it names is read.
struct Link {
    found: Found<Autostart>,
    /// `systemd/<target>.wants`.
    directory: String,
}

pub fn collect(volume: &View) -> Result<Collected> {
    let mut services = Vec::new();
    let mut links = Vec::new();
    let mut enabled_units = HashSet::new();

    for node in list_or_empty(volume, "etc/systemd/system")? {
        if node.deleted
            || !node.is_dir()
            || !(node.name.ends_with(".wants") || node.name.ends_with(".requires"))
        {
            continue;
        }
        for entry in volume.list(&format!("etc/systemd/system/{}", node.name))? {
            if entry.deleted {
                continue;
            }
            enabled_units.insert(entry.name.clone());
            let directory = format!("systemd/{}", node.name);
            links.push(Link {
                found: Found::new(
                    Autostart {
                        name: entry.name.clone(),
                        origin: directory.clone(),
                        runlevels: None,
                        target: None,
                        description: None,
                        exec_start: None,
                    },
                    vec![Origin::file(format!(
                        "etc/systemd/system/{}/{}",
                        node.name, entry.name
                    ))],
                ),
                directory,
            });
        }
    }

    // usr/lib units, overridden by etc ones of the same name.
    let mut unit_paths = BTreeMap::new();
    for base in ["usr/lib/systemd/system", "etc/systemd/system"] {
        for node in list_or_empty(volume, base)? {
            if !node.deleted && node.is_file() && node.name.ends_with(".service") {
                let path = format!("{base}/{}", node.name);
                unit_paths.insert(node.name, path);
            }
        }
    }
    for (unit, path) in unit_paths {
        let values = parse_systemd_unit(
            &crate::evidence::text(volume, &path, 256 * 1024)?.unwrap_or_default(),
        );
        let value = |key: &str| values.get(key).filter(|value| !value.is_empty()).cloned();
        let service = Service {
            name: unit.clone(),
            unit: path.clone(),
            description: value("Unit.Description"),
            service_type: Some(value("Service.Type").unwrap_or_else(|| "simple".to_owned())),
            exec_start: clean_optional(value("Service.ExecStart").as_deref(), 300),
            restart: Some(value("Service.Restart").unwrap_or_else(|| "no".to_owned())),
            enabled: if enabled_units.contains(&unit) {
                "是"
            } else {
                "否"
            }
            .to_owned(),
            user: value("Service.User"),
            wanted_by: value("Install.WantedBy"),
            documentation: value("Unit.Documentation"),
            after: value("Unit.After"),
            requires: value("Unit.Requires"),
            wants: value("Unit.Wants"),
            environment_file: value("Service.EnvironmentFile"),
            exec_stop: value("Service.ExecStop"),
            alias: value("Install.Alias"),
        };
        for link in &mut links {
            if link.found.record.name == unit {
                let autostart = &mut link.found.record;
                autostart.origin = path.clone();
                autostart.target = Some(link.directory.clone());
                autostart.description = service.description.clone();
                autostart.exec_start = service.exec_start.clone();
                if !link.found.origins.iter().any(|origin| origin.path == path) {
                    link.found.origins.push(Origin::file(path.as_str()));
                }
            }
        }
        services.push(Found::new(service, vec![Origin::file(path)]));
    }

    let mut autostart: Vec<_> = links.into_iter().map(|link| link.found).collect();
    for node in list_or_empty(volume, "etc/init.d")? {
        if node.deleted || !node.is_file() || node.name.starts_with('.') {
            continue;
        }
        let script = format!("etc/init.d/{}", node.name);
        let head = crate::evidence::text(volume, &script, 1024 * 1024)?.unwrap_or_default();
        let header = parse_init_script_header(&head);
        let default_start = header
            .default_start
            .filter(|runlevels| !runlevels.is_empty());
        services.push(Found::new(
            Service {
                name: node.name.clone(),
                unit: script.clone(),
                description: header.description,
                enabled: if default_start.is_some() {
                    "是"
                } else {
                    "未知"
                }
                .to_owned(),
                ..Service::default()
            },
            vec![Origin::file(script.as_str())],
        ));
        if let Some(runlevels) = default_start {
            autostart.push(Found::new(
                Autostart {
                    name: node.name.clone(),
                    origin: script.clone(),
                    runlevels: Some(runlevels),
                    target: None,
                    description: None,
                    exec_start: None,
                },
                vec![Origin::file(script)],
            ));
        }
    }
    Ok(Collected {
        services,
        autostart,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unit_sections_prefix_their_keys() {
        let values = parse_systemd_unit(
            "[Unit]\nDescription=OpenBSD Secure Shell server\n; comment\n\
             [Service]\nExecStart=/usr/sbin/sshd -D $SSHD_OPTS\nType=notify\n",
        );
        assert_eq!(values["Unit.Description"], "OpenBSD Secure Shell server");
        assert_eq!(values["Service.ExecStart"], "/usr/sbin/sshd -D $SSHD_OPTS");
        assert_eq!(values["Service.Type"], "notify");
    }

    #[test]
    fn init_script_header_keeps_values_after_the_colon() {
        let header = parse_init_script_header(
            "#!/bin/sh\n### BEGIN INIT INFO\n# Provides: apache2\n\
             # Default-Start:     2 3 4 5\n# Short-Description: Apache2 web server\n\
             # Description: Start the web server\n### END INIT INFO\n",
        );
        assert_eq!(
            header,
            InitScriptHeader {
                description: Some("Apache2 web server".to_owned()),
                default_start: Some("2 3 4 5".to_owned()),
            }
        );
        assert_eq!(
            parse_init_script_header("# Default-Start:\n")
                .default_start
                .as_deref(),
            Some("")
        );
    }
}
