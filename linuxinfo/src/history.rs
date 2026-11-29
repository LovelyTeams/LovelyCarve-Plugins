//! Bash and Zsh histories, one record per logical command, with evidence timestamps only.
use std::collections::BTreeSet;

use lovelycarve_plugin::{Error, Result, View};

use crate::{
    records::{present, timestamp, Found, Origin, ShellHistory},
    text::rfc3339,
    users::parse_passwd,
};

pub fn parse(text: &str, user: &str, shell: &str, source: &str) -> Vec<Found<ShellHistory>> {
    let record = |command: &str, time: Option<String>, line: usize| {
        Found::new(
            ShellHistory {
                user: present(user),
                shell: shell.to_owned(),
                command: present(command),
                time: timestamp(time.as_deref()),
                line: line as u64,
            },
            vec![Origin::line(source, line as u64)],
        )
    };
    let mut records = Vec::new();
    let mut time = None;
    let mut command = String::new();
    let mut first_line = 0;
    for (index, line) in text.lines().enumerate() {
        if command.is_empty() {
            first_line = index + 1;
            if shell == "bash"
                && line.starts_with('#')
                && line[1..].bytes().all(|byte| byte.is_ascii_digit())
            {
                time = line[1..].parse::<i64>().ok().and_then(rfc3339);
                continue;
            }
        }
        let line = if shell == "zsh" && command.is_empty() {
            if let Some((header, content)) = line
                .strip_prefix(": ")
                .and_then(|rest| rest.split_once(';'))
            {
                time = header
                    .split_once(':')
                    .and_then(|(seconds, _)| seconds.parse::<i64>().ok())
                    .and_then(rfc3339);
                content
            } else {
                line
            }
        } else {
            line
        };
        command.push_str(line);
        if shell == "zsh" && command.ends_with('\\') {
            command.pop();
            command.push('\n');
            continue;
        }
        if !command.is_empty() {
            records.push(record(&command, time.take(), first_line));
        }
        command.clear();
    }
    if !command.is_empty() {
        records.push(record(&command, time, first_line));
    }
    records
}

pub fn collect(volume: &View) -> Result<Vec<Found<ShellHistory>>> {
    let mut homes = BTreeSet::from([("root".to_owned(), "root".to_owned())]);
    for user in
        parse_passwd(crate::evidence::text(volume, "etc/passwd", 8 * 1024 * 1024)?.as_deref())
    {
        if user.home != "/" && user.home != "/nonexistent" {
            homes.insert((user.name, user.home.trim_start_matches('/').to_owned()));
        }
    }
    let mut records = Vec::new();
    for (user, home) in homes {
        for (file, shell) in [(".bash_history", "bash"), (".zsh_history", "zsh")] {
            let source = format!("{home}/{file}");
            let Some(node) = volume.stat(&source)? else {
                continue;
            };
            if node.size > 8 * 1024 * 1024 {
                return Err(Error::new(
                    "RESOURCE_LIMIT",
                    format!("历史文件超过 8 MiB: {source}"),
                ));
            }
            if let Some(text) = crate::evidence::text(volume, &source, node.size)? {
                records.extend(parse(&text, &user, shell, &source));
            }
        }
    }
    Ok(records)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extended_zsh_and_bash_timestamps_and_multiline_commands() {
        let records = parse(
            ": 1700000000:0;printf hello\\\nworld\nplain command\n",
            "root",
            "zsh",
            "root/.zsh_history",
        );
        assert_eq!(
            records
                .iter()
                .map(|found| found.record.command.as_deref().unwrap_or_default())
                .collect::<Vec<_>>(),
            ["printf hello\nworld", "plain command"]
        );
        assert_eq!(
            records[0].record.time.as_ref().map(|time| time.as_str()),
            Some("2023-11-14T22:13:20+00:00")
        );
        assert_eq!(records[1].record.time, None);
        let records = parse(
            "#1700000000\nls\n# comment\n",
            "root",
            "bash",
            "root/.bash_history",
        );
        assert_eq!(
            records
                .iter()
                .map(|found| (
                    found.record.command.as_deref().unwrap_or_default(),
                    found.record.line
                ))
                .collect::<Vec<_>>(),
            [("ls", 2), ("# comment", 3)]
        );
        assert_eq!(
            records[0].origins,
            vec![Origin::line("root/.bash_history", 2)]
        );
    }
}
