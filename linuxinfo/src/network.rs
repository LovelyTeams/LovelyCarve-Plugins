//! 网络信息: NetworkManager keyfiles, OpenWrt UCI, RedHat ifcfg-* and hosts.

use std::collections::HashMap;

use lovelycarve_plugin::{text::split_lines, Result, View};

use crate::{
    list_or_empty,
    records::{present, present_optional, Found, Host, Network, Origin},
    text::{cidr_to_mask, is_digits, or_else, split_whitespace_max, strip, strip_quotes},
};

type Section = HashMap<String, String>;

/// NetworkManager keyfile (INI) sections; keys before any header land in
/// the "" section.
pub fn parse_keyfile(text: &str) -> HashMap<String, Section> {
    let mut sections: HashMap<String, Section> = HashMap::new();
    let mut current = String::new();
    for line in split_lines(text) {
        let line = strip(line);
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(name) = line
            .strip_prefix('[')
            .and_then(|line| line.strip_suffix(']'))
        {
            current = name.to_owned();
            sections.entry(current.clone()).or_default();
        } else if let Some((key, value)) = line.split_once('=') {
            sections
                .entry(current.clone())
                .or_default()
                .insert(strip(key).to_owned(), strip_quotes(value).to_owned());
        }
    }
    sections
}

/// OpenWrt `/etc/config/network` blocks as `uci.*` maps.
pub fn parse_uci_network(text: &str) -> Vec<Section> {
    let mut blocks = Vec::new();
    let mut current: Option<Section> = None;
    for line in split_lines(text) {
        let line = strip(line);
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with("config ") {
            blocks.extend(current.take());
            let parts = split_whitespace_max(line, 2);
            let mut block = Section::new();
            block.insert(
                "uci.type".to_owned(),
                parts.get(1).copied().unwrap_or_default().to_owned(),
            );
            block.insert(
                "uci.name".to_owned(),
                parts
                    .get(2)
                    .map_or("", |name| strip_quotes(name))
                    .to_owned(),
            );
            current = Some(block);
        } else if line.starts_with("option ") {
            if let Some(block) = current.as_mut() {
                if let [_, key, value] = split_whitespace_max(line, 2).as_slice() {
                    block.insert(format!("uci.{key}"), strip_quotes(value).to_owned());
                }
            }
        }
    }
    blocks.extend(current);
    blocks
}

/// `KEY=value` shell assignments (RedHat ifcfg files).
pub fn parse_shell_assignments(text: &str) -> Section {
    let mut values = Section::new();
    for line in split_lines(text) {
        let line = strip(line);
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some((key, value)) = line.split_once('=') {
            values.insert(strip(key).to_owned(), strip_quotes(value).to_owned());
        }
    }
    values
}

pub fn collect(volume: &View) -> Result<Vec<Found<Network>>> {
    let mut found = Vec::new();

    for node in list_or_empty(volume, "etc/NetworkManager/system-connections")? {
        if !node.is_file() {
            continue;
        }
        let path = format!("etc/NetworkManager/system-connections/{}", node.name);
        let sections =
            parse_keyfile(&crate::evidence::text(volume, &path, 256 * 1024)?.unwrap_or_default());
        let empty = Section::new();
        let connection = sections.get("connection").unwrap_or(&empty);
        let ethernet = sections.get("ethernet").unwrap_or(&empty);
        let ipv4 = sections.get("ipv4").unwrap_or(&empty);
        let mut network = Network {
            origin: Some("NetworkManager".to_owned()),
            iface: present_optional(or_else(
                field(connection, "interface-name"),
                field(connection, "id"),
            )),
            connection: present_optional(field(connection, "id")),
            kind: present_optional(field(connection, "type")),
            mac: present_optional(field(ethernet, "mac-address")),
            method: present_optional(field(ipv4, "method")),
            autoconnect: present_optional(field(connection, "autoconnect")),
            gateway: present_optional(field(ipv4, "gateway")),
            dns: present_optional(field(ipv4, "dns")),
            ..Network::default()
        };
        if let Some((address, prefix)) =
            field(ipv4, "address1").and_then(|address| address.split_once('/'))
        {
            network.ipv4 = present(address);
            if is_digits(prefix) {
                network.mask = present(cidr_to_mask(prefix));
            }
        }
        found.push(Found::new(network, vec![Origin::file(path)]));
    }

    let uci = crate::evidence::text(volume, "etc/config/network", 1024 * 1024)?;
    for block in parse_uci_network(uci.as_deref().unwrap_or_default()) {
        if !matches!(
            block.get("uci.type").map(String::as_str),
            Some("interface" | "device")
        ) {
            continue;
        }
        found.push(Found::new(
            Network {
                origin: Some("OpenWrt".to_owned()),
                iface: present_optional(or_else(
                    field(&block, "uci.name"),
                    field(&block, "uci.device"),
                )),
                proto: present_optional(field(&block, "uci.proto")),
                ipv4: present_optional(field(&block, "uci.ipaddr")),
                mask: present_optional(field(&block, "uci.netmask")),
                gateway: present_optional(field(&block, "uci.gateway")),
                dns: present_optional(field(&block, "uci.dns")),
                mac: present_optional(field(&block, "uci.macaddr")),
                ..Network::default()
            },
            vec![Origin::file("etc/config/network")],
        ));
    }

    for node in list_or_empty(volume, "etc/sysconfig/network-scripts")? {
        let Some(device) = node.name.strip_prefix("ifcfg-") else {
            continue;
        };
        if !node.is_file() {
            continue;
        }
        let path = format!("etc/sysconfig/network-scripts/{}", node.name);
        let values = parse_shell_assignments(
            &crate::evidence::text(volume, &path, 64 * 1024)?.unwrap_or_default(),
        );
        found.push(Found::new(
            Network {
                origin: Some("RedHat".to_owned()),
                iface: present_optional(or_else(field(&values, "DEVICE"), Some(device))),
                mac: present_optional(field(&values, "HWADDR")),
                bootproto: present_optional(field(&values, "BOOTPROTO")),
                onboot: present_optional(field(&values, "ONBOOT")),
                ipv4: present_optional(field(&values, "IPADDR")),
                mask: present_optional(field(&values, "NETMASK")),
                gateway: present_optional(field(&values, "GATEWAY")),
                dns: present_optional(field(&values, "DNS1")),
                ..Network::default()
            },
            vec![Origin::file(path)],
        ));
    }
    Ok(found)
}

fn field<'a>(section: &'a Section, key: &str) -> Option<&'a str> {
    section.get(key).map(String::as_str)
}

/// Keep every hosts mapping, including IPv6 and aliases, with its source line.
pub fn hosts(volume: &View) -> Result<Vec<Found<Host>>> {
    let mut found = Vec::new();
    for (index, line) in crate::evidence::text(volume, "etc/hosts", 1024 * 1024)?
        .unwrap_or_default()
        .lines()
        .enumerate()
    {
        let fields: Vec<_> = line
            .split('#')
            .next()
            .unwrap_or_default()
            .split_whitespace()
            .collect();
        if fields.len() < 2 {
            continue;
        }
        if fields[0].parse::<std::net::IpAddr>().is_err() {
            continue;
        }
        let line = index as u64 + 1;
        found.push(Found::new(
            Host {
                hostname: fields[1].to_owned(),
                address: fields[0].to_owned(),
                aliases: present(fields[2..].join(" ")),
                line,
            },
            vec![Origin::line("etc/hosts", line)],
        ));
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keyfile_and_uci_parsers() {
        let sections = parse_keyfile(
            "[connection]\nid = 'Wired 1'\n[ipv4]\nmethod=manual\n\
             address1=192.168.1.10/24\ngateway=192.168.1.1\ndns=8.8.8.8;\n",
        );
        assert_eq!(sections["connection"]["id"], "Wired 1");
        assert_eq!(sections["ipv4"]["address1"], "192.168.1.10/24");

        let blocks = parse_uci_network(
            "config interface 'wan'\n  option proto 'static'\n  option ipaddr '192.168.3.1'\n\
             option netmask '255.255.255.0'\nconfig device\n",
        );
        assert_eq!(blocks.len(), 2);
        assert_eq!(blocks[0]["uci.type"], "interface");
        assert_eq!(blocks[0]["uci.name"], "wan");
        assert_eq!(blocks[0]["uci.proto"], "static");
        assert_eq!(blocks[1]["uci.name"], "");
    }

    #[test]
    fn shell_assignments_strip_quotes() {
        let values = parse_shell_assignments("# c\nDEVICE=\"eth0\"\nONBOOT=yes\nbad line\n");
        assert_eq!(values["DEVICE"], "eth0");
        assert_eq!(values["ONBOOT"], "yes");
        assert_eq!(values.len(), 2);
    }
}
