//! Text logs and reports of the system.

use lovelycarve_ios::{json, present, property_list, unreadable, Dictionary, HOME};
use lovelycarve_plugin::{FileRef, Record, Result, Run, Timestamp};

const MAX_LOG: u64 = 64 << 20;

/// Hands `read` every file matching one of `patterns`, with its text.
fn texts(
    run: &Run,
    patterns: &[&str],
    cap: u64,
    mut read: impl FnMut(&FileRef, &str) -> Result<()>,
) -> Result<()> {
    let view = run.require_view()?;
    for path in view.find(patterns)? {
        let Some(file) = view.open(&path)? else {
            continue;
        };
        match file.read_text(cap) {
            Ok(text) => read(&file, &text)?,
            Err(error) => unreadable(run, &path, error)?,
        }
    }
    Ok(())
}

#[derive(Record)]
#[record(
    id = "ios.install_event",
    label = "安装日志",
    title = "{kind} {app}",
    icon = "icons/install_event.svg",
    group = "kind"
)]
pub struct InstallEvent {
    #[field(label = "时间", timeline = "install", key)]
    time: Option<Timestamp>,
    #[field(
        label = "事件",
        key,
        kind = "enum",
        choices = "installed=安装,uninstalled=卸载,reboot=重新启动"
    )]
    kind: &'static str,
    #[field(label = "应用", key)]
    app: Option<String>,
}

pub fn installs(run: &Run) -> Result<()> {
    let patterns = [
        "private/var/installd/Library/Logs/MobileInstallation/mobile_installation.log*",
        "private/var/mobile/Library/Logs/MobileInstallation/mobile_installation.log*",
    ];
    texts(run, &patterns, MAX_LOG, |file, text| {
        for (number, line) in text.lines().enumerate() {
            let Some((kind, app)) = install_event(line) else {
                continue;
            };
            let event = InstallEvent {
                time: line_time(line),
                kind,
                app,
            };
            run.record(&event)
                .from(file)
                .note(format!("第 {} 行", number + 1))
                .emit()?;
        }
        Ok(())
    })?;
    // Apps the user removed while they were offloaded leave only this.
    let path = "private/var/installd/Library/MobileInstallation/UninstalledApplications.plist";
    let Some(list) = property_list(run, path)? else {
        return Ok(());
    };
    for (app, _) in Dictionary::of(list.value())
        .into_iter()
        .flat_map(Dictionary::entries)
    {
        let event = InstallEvent {
            time: Dictionary::of(list.value()).and_then(|apps| apps.time(app)),
            kind: "uninstalled",
            app: Some(app.to_owned()),
        };
        run.record(&event).source(list.source().clone()).emit()?;
    }
    Ok(())
}

fn install_event(line: &str) -> Option<(&'static str, Option<String>)> {
    if line.contains("main: Reboot detected") {
        return Some(("reboot", None));
    }
    let word = |after: &str| {
        let (_, rest) = line.split_once(after)?;
        let end = rest.find([' ', ')', ',']).unwrap_or(rest.len());
        Some(rest[..end].trim_matches(['"', '\'']).to_owned())
    };
    if let Some(app) = word("Uninstalling identifier ") {
        return Some(("uninstalled", Some(app)));
    }
    // `Install Successful for (Placeholder:com.example.app)`
    let installed =
        word("Install Successful for (").or_else(|| word("Install successful for ("))?;
    let (_, app) = installed.split_once(':')?;
    Some(("installed", Some(app.to_owned())))
}

/// `Tue Nov 14 22:13:20 2023 [86] <notice> …`: the time on the device's clock.
fn line_time(line: &str) -> Option<Timestamp> {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let mut words = line.split_whitespace().skip(1);
    let month = words.next()?;
    let month = MONTHS.iter().position(|name| *name == month)? as u32 + 1;
    let day = words.next()?.parse().ok()?;
    let mut time = words.next()?.split(':').map(|part| part.parse().ok());
    let (hour, minute, second) = (time.next()??, time.next()??, time.next()??);
    let year = words.next()?.parse().ok()?;
    Timestamp::local(year, month, day, hour, minute, second)
}

#[derive(Record)]
#[record(
    id = "ios.crash",
    label = "诊断报告",
    title = "{app}",
    icon = "icons/crash.svg",
    group = "app"
)]
pub struct Crash {
    #[field(label = "时间", timeline = "crash", key)]
    time: Option<Timestamp>,
    #[field(label = "程序", key)]
    app: Option<String>,
    #[field(label = "应用标识符")]
    identifier: Option<String>,
    #[field(label = "版本")]
    version: Option<String>,
    #[field(label = "系统")]
    system: Option<String>,
    #[field(label = "报告类型", hidden)]
    kind: Option<String>,
}

/// The first line of a report is JSON about it.
const REPORT_HEAD: u64 = 64 << 10;

pub fn crashes(run: &Run) -> Result<()> {
    let view = run.require_view()?;
    let directory = format!("{HOME}/Library/Logs/CrashReporter");
    for path in lovelycarve_ios::files_below(view, &directory)? {
        if !path.ends_with(".ips") && !path.ends_with(".ips.synced") {
            continue;
        }
        let Some(file) = view.open(&path)? else {
            continue;
        };
        let length = file.size().min(REPORT_HEAD) as usize;
        let head = match file.read_at(0, length) {
            Ok(head) => head,
            Err(error) => {
                unreadable(run, &path, error)?;
                continue;
            }
        };
        let line = head.split(|byte| *byte == b'\n').next().unwrap_or(&head);
        let report = json(line);
        let Some(report) = report.as_ref().and_then(Dictionary::of) else {
            continue;
        };
        let text = |key| present(report.text(key));
        let crash = Crash {
            time: text("timestamp").and_then(|time| report_time(&time)),
            app: text("app_name").or_else(|| text("name")),
            identifier: text("bundleID"),
            version: text("app_version"),
            system: text("os_version"),
            kind: text("bug_type"),
        };
        run.emit_from(&file, &crash)?;
    }
    Ok(())
}

/// `2023-11-14 22:13:20.00 +0800`
fn report_time(text: &str) -> Option<Timestamp> {
    let (time, offset) = text.trim().rsplit_once(' ')?;
    let time = time.replacen(' ', "T", 1);
    let time = time.trim_end_matches('0').trim_end_matches('.');
    let time = if time.len() < 19 {
        text.get(..19)?.replacen(' ', "T", 1)
    } else {
        time.to_owned()
    };
    Timestamp::parse(&format!("{time}{}:{}", offset.get(..3)?, offset.get(3..5)?))
}

#[derive(Record)]
#[record(
    id = "ios.shutdown",
    label = "关机记录",
    title = "{time}",
    icon = "icons/shutdown.svg"
)]
pub struct Shutdown {
    #[field(label = "时间", timeline = "shutdown", key)]
    time: Option<Timestamp>,
    #[field(label = "延迟关机的程序")]
    processes: Vec<String>,
}

pub fn shutdowns(run: &Run) -> Result<()> {
    let patterns = ["private/var/db/diagnostics/shutdown*.log"];
    texts(run, &patterns, MAX_LOG, |file, text| {
        let mut processes: Vec<String> = Vec::new();
        for (number, line) in text.lines().enumerate() {
            // `remaining client pid: 98 (/usr/libexec/…)`
            if let Some((_, client)) = line.split_once("remaining client pid: ") {
                let program = client
                    .split_once('(')
                    .map(|(_, path)| path.trim_end_matches(')'));
                let program = program.unwrap_or(client).to_owned();
                if !processes.contains(&program) {
                    processes.push(program);
                }
            }
            let Some((_, time)) = line.split_once("SIGTERM: [") else {
                continue;
            };
            let time = time.split(']').next().and_then(|time| time.parse().ok());
            let shutdown = Shutdown {
                time: time.map(Timestamp::from_unix),
                processes: std::mem::take(&mut processes),
            };
            run.record(&shutdown)
                .from(file)
                .note(format!("第 {} 行", number + 1))
                .emit()?;
        }
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_of_the_installation_log() {
        let line = "Tue Nov 14 22:13:20 2023 [86] <notice> (0x16) -[MIInstaller x]: Install Successful for (Placeholder:com.example.app)";
        assert_eq!(
            install_event(line),
            Some(("installed", Some("com.example.app".to_owned())))
        );
        assert_eq!(line_time(line), Timestamp::local(2023, 11, 14, 22, 13, 20));
        assert_eq!(
            install_event("… Uninstalling identifier com.example.app (bundle)"),
            Some(("uninstalled", Some("com.example.app".to_owned())))
        );
        assert_eq!(install_event("… Install successful"), None);
        assert_eq!(
            report_time("2023-11-14 22:13:20.00 +0800"),
            Timestamp::parse("2023-11-14T22:13:20+08:00")
        );
    }
}
