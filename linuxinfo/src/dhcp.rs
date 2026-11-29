//! NetworkManager DHCP and Avahi IPv6 addresses retained as historical observations.
//! Explicit epoch timestamps in NM messages are UTC; the syslog clock is not.
use lovelycarve_plugin::{Error, Result, View};
use std::{collections::BTreeMap, io::Read};

use crate::{
    records::{present, timestamp, Found, Network, Origin},
    text::rfc3339,
};

const DHCP_ORIGIN: &str = "NetworkManager DHCP 日志历史记录";
const AVAHI_ORIGIN: &str = "Avahi IPv6 日志历史记录";

/// A lease being read: the options seen so far and the lines they span.
struct Lease {
    network: Network,
    /// The options already set; a repeated one starts the next lease.
    options: Vec<&'static str>,
    first_line: u64,
    last_line: u64,
}

impl Lease {
    fn finish(self, interface: &str, source: &str) -> Option<Found<Network>> {
        if !self.options.contains(&"ip_address") {
            return None;
        }
        Some(Found::new(
            Network {
                iface: present(interface),
                origin: Some(DHCP_ORIGIN.to_owned()),
                ..self.network
            },
            vec![Origin::lines(source, self.first_line, self.last_line)],
        ))
    }
}

fn parse(
    contents: &str,
    source: &str,
    mut cancelled: impl FnMut() -> Result<()>,
) -> Result<Vec<Found<Network>>> {
    let mut pending: BTreeMap<String, Lease> = BTreeMap::new();
    let mut records = Vec::new();
    for (index, line) in contents.lines().enumerate() {
        cancelled()?;
        let line_number = index as u64 + 1;
        if line.contains("avahi-daemon[") {
            if let Some((prefix, address)) = line.split_once(".IPv6 with address ") {
                if let Some((_, interface)) =
                    prefix.rsplit_once("Joining mDNS multicast group on interface ")
                {
                    let address = address.strip_suffix('.').unwrap_or(address);
                    if address.parse::<std::net::Ipv6Addr>().is_ok() {
                        records.push(Found::new(
                            Network {
                                iface: present(interface),
                                origin: Some(AVAHI_ORIGIN.to_owned()),
                                ipv6: present(address),
                                local_time_raw: present(line.get(..15).unwrap_or_default()),
                                ..Network::default()
                            },
                            vec![Origin::line(source, line_number)],
                        ));
                    }
                }
            }
        }
        let Some((prefix, message)) = line.split_once("dhcp4 (") else {
            continue;
        };
        if !prefix.contains("NetworkManager[") {
            continue;
        }
        let Some((interface, message)) = message.split_once("): ") else {
            continue;
        };
        if let Some(option) = message.strip_prefix("option ") {
            let Some((key, value)) = option.split_once("=>") else {
                continue;
            };
            let key = key.trim();
            let value = value
                .trim()
                .strip_prefix('\'')
                .and_then(|value| value.strip_suffix('\''))
                .unwrap_or(value.trim());
            let option = match key {
                "ip_address" => "ip_address",
                "domain_name_servers" => "domain_name_servers",
                "routers" => "routers",
                "subnet_mask" => "subnet_mask",
                "dhcp_lease_time" => "dhcp_lease_time",
                "expiry" => "expiry",
                "domain_name" => "domain_name",
                "next_server" => "next_server",
                _ => continue,
            };
            // Repeated options begin a new lease, never overwrite an older observation.
            if pending
                .get(interface)
                .is_some_and(|lease| lease.options.contains(&option))
            {
                if let Some(lease) = pending.remove(interface) {
                    records.extend(lease.finish(interface, source));
                }
            }
            let lease = pending.entry(interface.to_owned()).or_insert_with(|| {
                let epoch = prefix
                    .rsplit_once('[')
                    .and_then(|(_, epoch)| epoch.split_once(']'))
                    .and_then(|(epoch, _)| epoch.split('.').next())
                    .and_then(|epoch| epoch.parse::<i64>().ok());
                Lease {
                    network: Network {
                        lease_observed: timestamp(epoch.and_then(rfc3339).as_deref()),
                        ..Network::default()
                    },
                    options: Vec::new(),
                    first_line: line_number,
                    last_line: line_number,
                }
            });
            lease.last_line = line_number;
            lease.options.push(option);
            let network = &mut lease.network;
            match option {
                "ip_address" => network.ipv4 = present(value),
                "domain_name_servers" => network.dns = present(value),
                "routers" => network.gateway = present(value),
                "subnet_mask" => network.mask = present(value),
                "dhcp_lease_time" => {
                    network.lease_seconds = value
                        .parse::<f64>()
                        .ok()
                        .filter(|seconds| seconds.is_finite() && *seconds >= 0.0);
                }
                "expiry" => {
                    network.lease_expiry_raw = present(value);
                    network.lease_expiry =
                        timestamp(value.parse::<i64>().ok().and_then(rfc3339).as_deref());
                }
                "domain_name" => network.domain = present(value),
                _ => network.dhcp_server = present(value),
            }
        } else if message.contains("-> bound")
            || message.starts_with("activation:")
            || message.contains("cancelled")
        {
            if let Some(lease) = pending.remove(interface) {
                records.extend(lease.finish(interface, source));
            }
        }
    }
    for (interface, lease) in pending {
        records.extend(lease.finish(&interface, source));
    }
    Ok(records)
}

pub fn collect(volume: &View) -> Result<Vec<Found<Network>>> {
    let mut records = Vec::new();
    for file in crate::list_or_empty(volume, "var/log")? {
        if file.deleted
            || !file.is_file()
            || !["syslog", "messages"]
                .iter()
                .any(|prefix| file.name == *prefix || file.name.starts_with(&format!("{prefix}.")))
        {
            continue;
        }
        let path = format!("var/log/{}", file.name);
        let Some(bytes) = crate::evidence::read(volume, &path, 32 * 1024 * 1024)? else {
            continue;
        };
        let bytes = if file.name.ends_with(".gz") {
            let mut output = Vec::new();
            flate2::read::MultiGzDecoder::new(bytes.as_slice())
                .take(32 * 1024 * 1024 + 1)
                .read_to_end(&mut output)
                .map_err(|error| Error::plugin(format!("{path}: {error}")))?;
            if output.len() > 32 * 1024 * 1024 {
                return Err(Error::new("RESOURCE_LIMIT", "DHCP 日志解压超过 32 MiB"));
            }
            output
        } else {
            bytes
        };
        records.extend(parse(
            &lovelycarve_plugin::text::decode_lossy(&bytes),
            &path,
            || volume.context().check_cancelled(),
        )?);
    }
    Ok(records)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn leases_remain_separate_and_sources_use_real_lines() {
        let contents = "Mar 11 08:17:42 h NetworkManager[719]: <info> [1773188262.6159] dhcp4 (ens33): option dhcp_lease_time => '1800'\nMar 11 08:17:42 h NetworkManager[719]: <info> [1773188262.6159] dhcp4 (ens33): option ip_address => '192.168.146.154'\nMar 11 08:17:42 h NetworkManager[719]: <info> [1773188262.6159] dhcp4 (ens33): option expiry => '1773190062'\nMar 11 08:17:42 h NetworkManager[719]: <info> [1773188262.6159] dhcp4 (ens33): state changed unknown -> bound\nMar 11 08:47:42 h NetworkManager[719]: <info> [1773190062.0] dhcp4 (ens33): option ip_address => '192.168.146.155'";
        let records = parse(contents, "var/log/syslog.1", || Ok(())).unwrap();
        assert_eq!(records.len(), 2);
        let first = &records[0].record;
        assert_eq!(
            first.lease_observed.as_ref().map(|time| time.as_str()),
            Some("2026-03-11T00:17:42+00:00")
        );
        assert_eq!(
            first.lease_expiry.as_ref().map(|time| time.as_str()),
            Some("2026-03-11T00:47:42+00:00")
        );
        assert_eq!(first.lease_seconds, Some(1800.0));
        assert_eq!(first.lease_expiry_raw.as_deref(), Some("1773190062"));
        assert_eq!(first.origin.as_deref(), Some(DHCP_ORIGIN));
        assert_eq!(
            records[0].origins,
            vec![Origin::lines("var/log/syslog.1", 1, 3)]
        );
        assert_eq!(
            records[1].origins,
            vec![Origin::line("var/log/syslog.1", 5)]
        );
        assert!(parse(contents, "x", || Err(Error::new("CANCELLED", "stop"))).is_err());
    }
    #[test]
    fn ipv6_observations_keep_interface_and_local_clock() {
        let records = parse("Mar 11 08:17:42 h avahi-daemon[713]: Joining mDNS multicast group on interface ens33.IPv6 with address fe80::308f:50a4:d0f9:8162.", "var/log/syslog.1", || Ok(())).unwrap();
        let record = &records[0].record;
        assert_eq!(record.ipv6.as_deref(), Some("fe80::308f:50a4:d0f9:8162"));
        assert_eq!(record.iface.as_deref(), Some("ens33"));
        assert_eq!(record.local_time_raw.as_deref(), Some("Mar 11 08:17:42"));
    }
}
