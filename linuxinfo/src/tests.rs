//! The analyzers end to end through the SDK harness, on a synthetic root
//! file system whose /home is a separate volume.

use std::{collections::BTreeMap, fs, path::Path};

use lovelycarve_plugin::{
    testing::{Fixture, Harness, TestRun},
    Value,
};

/// Every analyzer, in the order the plugin declares them.
const ANALYZERS: [&str; 14] = [
    "system_info",
    "timezone",
    "users",
    "groups",
    "history",
    "logins",
    "login_failures",
    "boot_times",
    "network",
    "usb",
    "services",
    "software",
    "cron",
    "recent",
];

fn write(path: &Path, content: &[u8]) {
    fs::create_dir_all(path.parent().expect("parent")).expect("directories");
    fs::write(path, content).expect("fixture file");
}

/// One utmp record (`kind` 7 = login, 8 = logout, 2 = boot).
fn utmp(kind: i32, pid: i32, user: &[u8], line: &[u8], host: &[u8], seconds: i32) -> Vec<u8> {
    let mut bytes = vec![0_u8; 384];
    bytes[0..4].copy_from_slice(&kind.to_le_bytes());
    bytes[4..8].copy_from_slice(&pid.to_le_bytes());
    bytes[8..8 + line.len()].copy_from_slice(line);
    bytes[44..44 + user.len()].copy_from_slice(user);
    bytes[76..76 + host.len()].copy_from_slice(host);
    bytes[340..344].copy_from_slice(&seconds.to_le_bytes());
    bytes
}

struct Fixtures {
    root: tempfile::TempDir,
    home: tempfile::TempDir,
}

impl Fixtures {
    fn system(&self) -> Fixture {
        Fixture::system("linux", self.root.path()).mount("home", self.home.path())
    }
}

fn fixtures() -> Fixtures {
    let root = tempfile::tempdir().expect("root");
    let home = tempfile::tempdir().expect("home");
    let at = |path: &str| root.path().join(path);
    write(
        &at("etc/passwd"),
        b"root:x:0:0:root:/root:/bin/bash\nkali:x:1000:1000:Kali,,,:/home/kali:/usr/bin/zsh\n",
    );
    write(
        &at("etc/shadow"),
        b"root:$y$j9T$abc:19855:0:99999:7:::\nkali:!:19855:0:99999:7:::\n",
    );
    write(&at("etc/group"), b"root:x:0:\nsudo:x:27:kali\n");
    write(&at("etc/hostname"), b"kali-box\n");
    write(
        &at("etc/os-release"),
        b"PRETTY_NAME=\"Kali GNU/Linux Rolling\"\nNAME=\"Kali GNU/Linux\"\nID=kali\n",
    );
    write(&at("etc/timezone"), b"Asia/Shanghai\n");
    write(&at("etc/hosts"), b"127.0.0.1 localhost\n# comment\n");
    write(
        &at("var/log/wtmp"),
        &[
            utmp(7, 41, b"kali", b"pts/0", b"10.0.0.5", 1_700_000_000),
            utmp(8, 41, b"kali", b"pts/0", b"", 1_700_000_600),
            utmp(2, 0, b"reboot", b"~", b"", 1_699_999_000),
        ]
        .concat(),
    );
    write(
        &at("var/lib/dpkg/status"),
        b"Package: zsh\nStatus: install ok installed\nVersion: 5.9\nArchitecture: amd64\n\n",
    );
    write(
        &at("etc/crontab"),
        b"SHELL=/bin/sh\n17 * * * * root cd / && run-parts --report /etc/cron.hourly\n",
    );
    write(
        &at("usr/lib/systemd/system/ssh.service"),
        b"[Unit]\nDescription=OpenBSD Secure Shell server\nAfter=network.target auditd.service\n\
          [Service]\nExecStart=/usr/sbin/sshd -D\n",
    );
    write(
        &at("etc/systemd/system/multi-user.target.wants/ssh.service"),
        b"",
    );
    write(&at("root/.bash_history"), b"#1700000100\nid\n");
    write(
        &home.path().join("kali/.zsh_history"),
        b": 1700000200:0;sudo -i\n",
    );
    Fixtures { root, home }
}

fn run(fixtures: &Fixtures, analyzer: &str) -> TestRun {
    Harness::new(super::plugin)
        .run(analyzer, fixtures.system())
        .unwrap_or_else(|error| panic!("{analyzer}: {error}"))
}

#[test]
fn every_analyzer_emits_typed_records_with_sources() {
    let fixtures = fixtures();
    let harness = Harness::new(super::plugin);
    let mut counts = BTreeMap::new();
    for analyzer in ANALYZERS {
        let run = harness
            .run(analyzer, fixtures.system())
            .unwrap_or_else(|error| panic!("{analyzer}: {error}"));
        assert!(run.warnings.is_empty(), "{analyzer}: {:?}", run.warnings);
        assert_eq!(run.progress.last(), Some(&1), "{analyzer} reports its end");
        for (record_type, count) in run.counts() {
            *counts.entry(record_type).or_insert(0) += count;
        }
    }
    assert_eq!(
        counts,
        BTreeMap::from(
            [
                ("linux.autostart", 1),
                ("linux.boot", 1),
                ("linux.cron", 1),
                ("linux.group", 2),
                ("linux.host", 1),
                ("linux.login", 1),
                ("linux.service", 1),
                ("linux.shellhistory", 2),
                ("linux.software", 1),
                ("linux.systeminfo", 4),
                ("linux.timezone", 1),
                ("linux.user", 2),
                ("profile.fact", 3),
            ]
            .map(|(record_type, count)| (record_type.to_owned(), count))
        )
    );

    let users = run(&fixtures, "users");
    let root = users
        .of_type("linux.user")
        .into_iter()
        .find(|user| user.text("username") == Some("root"))
        .expect("root user");
    assert_eq!(root.title, "root");
    assert_eq!(root.int("uid"), Some(0));
    assert_eq!(root.text("password_algo"), Some("yescrypt"));
    assert_eq!(
        root.text("password_last_change"),
        Some("2024-05-12T00:00:00+00:00")
    );
    assert_eq!(
        root.sources
            .iter()
            .map(|source| source.path.as_deref().unwrap_or_default())
            .collect::<Vec<_>>(),
        vec!["etc/passwd", "etc/shadow"]
    );
    let facts = users.of_type("profile.fact");
    assert_eq!(facts.len(), 1);
    assert!(facts[0].get("value").is_some_and(Value::is_map));

    let history = run(&fixtures, "history");
    let sudo = history
        .of_type("linux.shellhistory")
        .into_iter()
        .find(|record| record.text("command") == Some("sudo -i"))
        .expect("history from the separate /home volume");
    assert_eq!(sudo.sources[0].root.as_deref(), Some("part:1"));
    assert_eq!(sudo.sources[0].path.as_deref(), Some("kali/.zsh_history"));
    assert_eq!(sudo.sources[0].note.as_deref(), Some("第 1 行"));
    assert_eq!(sudo.text("time"), Some("2023-11-14T22:16:40+00:00"));

    let logins = run(&fixtures, "logins");
    let login = &logins.of_type("linux.login")[0];
    assert_eq!(login.title, "kali @ pts/0");
    assert_eq!(login.text("remote_host"), Some("10.0.0.5"));
    assert_eq!(login.text("logout_time"), Some("2023-11-14T22:23:20+00:00"));
    assert_eq!(login.get("duration"), Some(&Value::F64(600.0)));
    assert_eq!(
        (login.sources[0].offset, login.sources[0].length),
        (Some(0), Some(384))
    );

    let services = run(&fixtures, "services");
    let service = &services.of_type("linux.service")[0];
    assert_eq!(service.title, "ssh.service");
    assert_eq!(service.text("enabled"), Some("是"));
    assert_eq!(service.text("after"), Some("network.target auditd.service"));
    assert_eq!(
        service.text("unit"),
        Some("usr/lib/systemd/system/ssh.service")
    );
    let autostart = &services.of_type("linux.autostart")[0];
    assert_eq!(
        autostart.text("target"),
        Some("systemd/multi-user.target.wants")
    );
    assert_eq!(autostart.sources.len(), 2);

    let facts: BTreeMap<_, _> = ["system_info", "timezone"]
        .into_iter()
        .flat_map(|analyzer| run(&fixtures, analyzer).records)
        .filter(|record| record.record_type == "profile.fact")
        .map(|fact| {
            (
                fact.text("key").unwrap_or_default().to_owned(),
                fact.get("value").cloned(),
            )
        })
        .collect();
    assert_eq!(facts["timezone"], Some(Value::from("Asia/Shanghai")));
    assert_eq!(facts["hostname"], Some(Value::from("kali-box")));
}

/// Every record of every analyzer, values and sources included: a change
/// to what the plugin reports shows up as a reviewed snapshot diff.
#[test]
fn every_analyzer_matches_its_snapshot() {
    let fixtures = fixtures();
    let harness = Harness::new(super::plugin);
    let mut text = String::new();
    for analyzer in ANALYZERS {
        let run = harness
            .run(analyzer, fixtures.system())
            .unwrap_or_else(|error| panic!("{analyzer}: {error}"));
        text.push_str(&format!("== {analyzer}\n{}", run.snapshot()));
    }
    insta::assert_snapshot!(text);
}

/// The declarative package `plugins/declarative/examples/linux-groups`
/// rewrites the `groups` analyzer without code; on the same system, edge
/// cases included, both report the same records with the same sources.
#[test]
fn the_declarative_groups_package_reports_what_the_analyzer_reports() {
    let package =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../declarative/examples/linux-groups");
    let descriptor = lovelycarve_plugin::declarative::Source::load(&package)
        .and_then(|source| source.descriptor())
        .expect("declarative package");
    lovelycarve_plugin::declarative::install(descriptor);
    let fixtures = fixtures();
    write(
        &fixtures.root.path().join("etc/group"),
        "root:x:0:\r\nsudo:x:27:kali,  alice\n  :x:5:\nadm:x:x4:syslog\n# comment\nshort:x:9\n\n\
         wheel:x:10:\tbob \t carol\nmany:x:11:"
            .as_bytes(),
    );
    let long = (0..80)
        .map(|index| format!("user{index}"))
        .collect::<Vec<_>>()
        .join(",");
    let mut text = fs::read_to_string(fixtures.root.path().join("etc/group")).expect("group");
    text.push_str(&format!("{long}\n"));
    write(&fixtures.root.path().join("etc/group"), text.as_bytes());

    let original = run(&fixtures, "groups");
    let declared = Harness::new(lovelycarve_plugin::declarative::plugin)
        .run("groups", fixtures.system())
        .expect("declarative groups");
    assert_eq!(original.records.len(), 6, "{}", original.snapshot());
    assert_eq!(declared.snapshot(), original.snapshot());
}

#[test]
fn analyzers_declare_their_target_and_what_they_emit() {
    let harness = Harness::new(super::plugin);
    let descriptor = harness.descriptor();
    assert_eq!(
        descriptor
            .analyzers
            .iter()
            .map(|analyzer| analyzer.id.as_str())
            .collect::<Vec<_>>(),
        ANALYZERS
    );
    for analyzer in &descriptor.analyzers {
        assert_eq!(analyzer.target, "os.linux", "{}", analyzer.id);
        assert_eq!(analyzer.category, "baseinfo", "{}", analyzer.id);
        assert!(analyzer.result_types().next().is_some(), "{}", analyzer.id);
    }
    let services = descriptor.analyzer("services").expect("services");
    assert_eq!(services.emits, ["linux.service", "linux.autostart"]);
    let users = descriptor.analyzer("users").expect("users");
    assert_eq!(users.provides, ["users"]);
    assert_eq!(users.emits, ["linux.user", "profile.fact"]);
    assert_eq!(descriptor.memory.as_deref(), Some("1GiB"));
}

#[test]
fn a_failing_analyzer_fails_alone() {
    let fixtures = fixtures();
    // A wtmp with a torn record: logins fail, users still run.
    write(&fixtures.root.path().join("var/log/wtmp"), &[0_u8; 100]);
    let harness = Harness::new(super::plugin);
    assert!(harness.run("logins", fixtures.system()).is_err());
    assert_eq!(
        harness
            .run("users", fixtures.system())
            .expect("users")
            .count("linux.user"),
        2
    );
}
