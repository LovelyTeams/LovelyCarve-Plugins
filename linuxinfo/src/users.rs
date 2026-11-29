//! 用户列表 and 用户组: passwd with the shadow password policy, and group.

use std::collections::HashMap;

use lovelycarve_plugin::{text::split_lines, Result, Value, View};

use crate::{
    records::{integer, present, timestamp, Found, Group, Origin, User},
    text::{clean_text, is_digits, rfc3339},
};

const PASSWORD_HASH_ALGORITHMS: [(&str, &str); 7] = [
    ("$1", "MD5"),
    ("$2", "Blowfish"),
    ("$5", "SHA-256"),
    ("$6", "SHA-512"),
    ("$y", "yescrypt"),
    ("$g", "gost-yescrypt"),
    ("$7", "scrypt"),
];

/// One `etc/passwd` line, as written.
#[derive(Clone, Debug, PartialEq)]
pub struct PasswdEntry {
    pub name: String,
    pub uid: String,
    pub gid: String,
    pub gecos: Option<String>,
    pub home: String,
    pub shell: String,
}

/// The `etc/shadow` password policy of one user.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ShadowPolicy {
    pub status: Option<String>,
    pub algorithm: Option<String>,
    pub hash: Option<String>,
    pub last_change: Option<String>,
    pub min_days: Option<String>,
    pub max_days: Option<String>,
    pub warn_days: Option<String>,
}

pub fn parse_passwd(text: Option<&str>) -> Vec<PasswdEntry> {
    let mut users = Vec::new();
    for line in text.map(split_lines).unwrap_or_default() {
        let parts: Vec<&str> = line.split(':').collect();
        let [name, _, uid, gid, gecos, home, shell, ..] = parts.as_slice() else {
            continue;
        };
        users.push(PasswdEntry {
            name: (*name).to_owned(),
            uid: (*uid).to_owned(),
            gid: (*gid).to_owned(),
            gecos: clean_text(gecos, 200),
            home: (*home).to_owned(),
            shell: (*shell).to_owned(),
        });
    }
    users
}

pub fn parse_shadow(text: Option<&str>) -> HashMap<String, ShadowPolicy> {
    let mut policies = HashMap::new();
    for line in text.map(split_lines).unwrap_or_default() {
        let parts: Vec<&str> = line.split(':').collect();
        if parts.len() < 9 {
            continue;
        }
        let (name, digest, last_change) = (parts[0], parts[1], parts[2]);
        let mut policy = ShadowPolicy::default();
        if !digest.is_empty() {
            let prefix: String = digest.chars().take(2).collect();
            let algorithm = PASSWORD_HASH_ALGORITHMS
                .iter()
                .find_map(|(marker, algorithm)| (*marker == prefix).then_some(*algorithm))
                .or_else(|| digest.starts_with("$argon2").then_some("argon2"));
            if let Some(algorithm) = algorithm {
                policy.algorithm = Some(algorithm.to_owned());
                policy.hash = Some(digest.to_owned());
            } else if digest.starts_with('!') {
                policy.status = Some("已锁定".to_owned());
            } else if digest == "*" {
                policy.status = Some("无密码(禁用)".to_owned());
            } else if digest == "x" {
                policy.status = Some("影子口令".to_owned());
            }
        }
        if is_digits(last_change) {
            let days = last_change.parse::<i64>().ok();
            if days.is_some_and(|days| days > 0) {
                policy.last_change = days
                    .and_then(|days| days.checked_mul(86_400))
                    .and_then(rfc3339);
            }
        }
        let days = |value: &str| is_digits(value).then(|| value.to_owned());
        policy.min_days = days(parts[3]);
        policy.max_days = days(parts[4]);
        policy.warn_days = days(parts[5]);
        policies.insert(name.to_owned(), policy);
    }
    policies
}

pub fn parse_group(text: Option<&str>) -> Vec<Group> {
    let mut groups = Vec::new();
    for line in text.map(split_lines).unwrap_or_default() {
        let parts: Vec<&str> = line.split(':').collect();
        let [name, _, gid, members, ..] = parts.as_slice() else {
            continue;
        };
        groups.push(Group {
            group: present(*name),
            gid: integer(gid),
            members: clean_text(members, 200).unwrap_or_else(|| "无".to_owned()),
        });
    }
    groups
}

/// The users of `etc/passwd` with their shadow policy.
pub fn collect(volume: &View) -> Result<Vec<Found<User>>> {
    let policies =
        parse_shadow(crate::evidence::text(volume, "etc/shadow", 8 * 1024 * 1024)?.as_deref());
    let entries =
        parse_passwd(crate::evidence::text(volume, "etc/passwd", 8 * 1024 * 1024)?.as_deref());
    Ok(entries
        .into_iter()
        .map(|entry| {
            let policy = policies.get(&entry.name);
            let origins = match policy {
                Some(_) => vec![Origin::file("etc/passwd"), Origin::file("etc/shadow")],
                None => vec![Origin::file("etc/passwd")],
            };
            let policy = policy.cloned().unwrap_or_default();
            let class_id = entry.uid.parse::<u32>().ok();
            let user_class =
                if class_id == Some(0) || class_id.is_some_and(|id| id >= 1000 && id != 65534) {
                    "常规用户"
                } else {
                    "系统用户"
                };
            Found::new(
                User {
                    username: present(entry.name),
                    uid: integer(&entry.uid),
                    user_class: user_class.to_owned(),
                    gid: integer(&entry.gid),
                    gecos: entry.gecos,
                    home: present(entry.home),
                    shell: present(entry.shell),
                    password_status: policy.status,
                    password_algo: policy.algorithm,
                    password_last_change: timestamp(policy.last_change.as_deref()),
                    password_min_days: policy.min_days.as_deref().and_then(integer),
                    password_max_days: policy.max_days.as_deref().and_then(integer),
                    password_warn_days: policy.warn_days.as_deref().and_then(integer),
                    password_hash: policy.hash,
                },
                origins,
            )
        })
        .collect())
}

/// The `users` profile fact: user names by UID.
pub fn names_by_uid(users: &[Found<User>]) -> Option<Value> {
    let names: Vec<(Value, Value)> = users
        .iter()
        .filter_map(|found| {
            let uid = found.record.uid?;
            let name = found.record.username.as_deref()?;
            Some((Value::from(uid.to_string()), Value::from(name)))
        })
        .collect();
    (!names.is_empty()).then_some(Value::Map(names))
}

pub fn groups(volume: &View) -> Result<Vec<Found<Group>>> {
    Ok(
        parse_group(crate::evidence::text(volume, "etc/group", 8 * 1024 * 1024)?.as_deref())
            .into_iter()
            .map(|group| Found::new(group, vec![Origin::file("etc/group")]))
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn policy_fields_and_hash_algorithm() {
        let policies = parse_shadow(Some(
            "root:$y$j9T$abc:19855:0:99999:7:::\n\
             daemon:*:19855:0:99999:7:::\n\
             locked:!:19855::::::\n\
             bcrypt:$2b$12$abc:0::::::\n",
        ));
        let root = &policies["root"];
        assert_eq!(root.algorithm.as_deref(), Some("yescrypt"));
        assert_eq!(root.max_days.as_deref(), Some("99999"));
        assert_eq!(
            root.last_change.as_deref(),
            Some("2024-05-12T00:00:00+00:00")
        );
        assert_eq!(policies["daemon"].status.as_deref(), Some("无密码(禁用)"));
        assert_eq!(policies["locked"].status.as_deref(), Some("已锁定"));
        assert_eq!(policies["bcrypt"].algorithm.as_deref(), Some("Blowfish"));
        assert_eq!(policies["bcrypt"].last_change, None);
    }

    #[test]
    fn passwd_and_group_records() {
        let users = parse_passwd(Some("root:x:0:0:root:/root:/usr/bin/zsh\nshort:x:1\n"));
        assert_eq!(users.len(), 1);
        assert_eq!(users[0].shell, "/usr/bin/zsh");
        let groups = parse_group(Some("root:x:0:\nsudo:x:27:kali,  alice\n"));
        assert_eq!(groups[0].members, "无");
        assert_eq!(groups[1].members, "kali, alice");
        assert_eq!(groups[1].gid, Some(27));
    }
}
