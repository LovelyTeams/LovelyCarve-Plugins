use std::{fs, path::Path};

use super::*;
use crate::declarative::{install, plugin, plugin_of};
use crate::descriptor::FieldRule;

const ICON: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><rect width="24" height="24" rx="4" fill="#2f6fd0"/></svg>"##;

const PACKAGE: &str = r#"
id = "org.test.declared"
name = "声明式测试"
version = "1.2.0"
license = "MIT"
icon = "icons/plugin.svg"

[[record]]
id = "test.group"
label = "用户组"
title = "{group}"
icon = "icons/record.svg"
fields = [
  { id = "group", label = "组名", kind = "text", key = true },
  { id = "gid", label = "GID", kind = "int" },
  { id = "members", label = "成员", kind = "text" },
]

[[record]]
id = "test.release"
label = "发行版"
icon = "icons/record.svg"
fields = [
  { id = "name", label = "名称", kind = "text", key = true },
  { id = "id", label = "ID", kind = "text" },
]

[[record]]
id = "test.item"
label = "条目"
icon = "icons/record.svg"
fields = [
  { id = "name", label = "名称", kind = "text", key = true },
  { id = "size", label = "大小", kind = "size" },
  { id = "seen", label = "时间", kind = "timestamp" },
]

[[analyzer]]
id = "groups"
label = "用户组"
target = "os.linux"
category = "baseinfo"
emits = "test.group"

[analyzer.lines]
file = "etc/group"
pattern = '^([^:]*):[^:]*:([^:]*):([^:]*)'
skip = '^#'
fields = { group = 1, gid = 2, members = { from = 3, collapse = true, max = 200, default = "无" } }

[[analyzer]]
id = "release"
label = "发行版"
target = "os.linux"
emits = "test.release"

[analyzer.keyvalue]
file = "etc/os-release"
fields = { name = "NAME", id = "ID" }

[[analyzer]]
id = "items"
label = "条目"
target = "os.*"
emits = "test.item"

[analyzer.sqlite]
file = ["data/*.db"]
query = "SELECT name, size, seen_at AS seen FROM items ORDER BY name"
convert = { seen = "unix" }
"#;

fn package(directory: &Path, text: &str) {
    fs::create_dir_all(directory.join("icons")).expect("icons");
    fs::write(directory.join("icons/plugin.svg"), ICON).expect("plugin icon");
    fs::write(directory.join("icons/record.svg"), ICON).expect("record icon");
    fs::write(directory.join(SOURCE_FILE), text).expect("package.toml");
}

fn descriptor_of(text: &str) -> Result<Descriptor, String> {
    let directory = tempfile::tempdir().expect("package");
    package(directory.path(), text);
    Source::load(directory.path())?.descriptor()
}

#[test]
fn a_package_builds_into_the_descriptor_the_executor_reports() {
    let descriptor = descriptor_of(PACKAGE).expect("descriptor");
    assert!(descriptor.is_declarative());
    assert!(descriptor.library.is_empty());
    assert_eq!(descriptor.requires.services, ["sqlite@1", "text@1"]);
    assert_eq!(
        descriptor.records[0].record_type,
        crate::record::PROFILE_FACT
    );
    let groups = descriptor.analyzer("groups").expect("groups");
    assert_eq!(groups.inputs, ["etc/group"]);
    let rule = groups.lines.as_ref().expect("lines");
    assert_eq!(rule.fields["group"].from, "1");
    assert_eq!(
        rule.fields["members"],
        FieldRule {
            from: "3".to_owned(),
            collapse: true,
            max: Some(200),
            default: Some("无".to_owned()),
            convert: None,
        }
    );
    let items = descriptor.analyzer("items").expect("items");
    assert_eq!(items.inputs, ["data/*.db"]);
    assert_eq!(
        items.sqlite.as_ref().expect("sqlite").fields["seen"].convert,
        Some(crate::descriptor::TimeConversion::Unix)
    );
    // The executor rebuilds the same descriptor, hash included.
    let rebuilt = plugin_of(&descriptor).expect("plugin");
    assert_eq!(rebuilt.descriptor_of("1.2.0", Some("MIT")), descriptor);
    // plugin.json round-trips.
    let json = serde_json::to_string(&descriptor).expect("json");
    let read: Descriptor = serde_json::from_str(&json).expect("read back");
    assert_eq!(read, descriptor);
}

#[test]
fn packages_checked_out_with_crlf_build_the_same_descriptor() {
    let built = |line_break: &str| {
        let directory = tempfile::tempdir().expect("package");
        package(directory.path(), PACKAGE);
        let icon = format!("{ICON}{line_break}");
        fs::write(directory.path().join("icons/plugin.svg"), &icon).expect("plugin icon");
        fs::write(directory.path().join("icons/record.svg"), &icon).expect("record icon");
        Source::load(directory.path())
            .and_then(|source| source.descriptor())
            .expect("descriptor")
    };
    let unix = built("\n");
    assert_eq!(built("\r\n"), unix);
    assert_eq!(unix.icon, format!("{ICON}\n"));
}

#[test]
fn packages_an_earlier_sdk_built_from_crlf_icons_still_load() {
    let mut built = descriptor_of(PACKAGE).expect("descriptor");
    let icon = format!("{ICON}\r\n");
    built.icon = icon.clone();
    for schema in built
        .records
        .iter_mut()
        .filter(|schema| schema.icon.is_some())
    {
        schema.icon = Some(icon.clone());
    }
    built.hash = built.compute_hash();
    let plugin = plugin_of(&built).expect("plugin");
    assert_eq!(plugin.descriptor_of("1.2.0", Some("MIT")), built);
}

#[test]
fn rules_that_do_not_fit_the_record_are_refused() {
    let refused =
        |from: &str, to: &str| descriptor_of(&PACKAGE.replacen(from, to, 1)).expect_err("refused");
    assert!(refused("pattern = '^([^:]*)", "pattern = '^(([^:]*)").contains("pattern"));
    assert!(refused("gid = 2,", "gid = 9,").contains("group 9"));
    assert!(
        refused("fields = { name = \"NAME\"", "fields = { title = \"NAME\"")
            .contains("no field title")
    );
    assert!(refused("convert = { seen", "convert = { size").contains("not a timestamp"));
    assert!(refused("emits = \"test.item\"", "emits = \"test.missing\"").contains("test.missing"));
    refused("target = \"os.*\"", "target = \"file\"");
    assert!(
        refused("icon = \"icons/plugin.svg\"", "icon = \"../plugin.svg\"")
            .contains("inside the package")
    );
    assert!(refused(
        "emits = \"test.item\"",
        "emits = \"test.item\"\nunknown = 1"
    )
    .contains("unknown"));
}

#[cfg(feature = "testing")]
#[test]
fn the_engines_read_lines_keys_and_rows() {
    use crate::testing::{Fixture, Harness};

    let descriptor = descriptor_of(PACKAGE).expect("descriptor");
    install(descriptor);
    let root = tempfile::tempdir().expect("root");
    fs::create_dir_all(root.path().join("etc")).expect("etc");
    fs::write(
        root.path().join("etc/group"),
        "# groups\nroot:x:0:\nsudo:x:27:kali,  alice\nbroken\n",
    )
    .expect("group");
    fs::write(
        root.path().join("etc/os-release"),
        "NAME=\"Kali GNU/Linux\"\n# comment\nID=kali\n",
    )
    .expect("os-release");
    fs::create_dir_all(root.path().join("data")).expect("data");
    let database = rusqlite::Connection::open(root.path().join("data/items.db")).expect("db");
    database
        .execute_batch(
            "CREATE TABLE items(name TEXT, size INTEGER, seen_at INTEGER);
             INSERT INTO items VALUES ('b', 20, 0), ('a', 10, 1700000000);",
        )
        .expect("rows");
    drop(database);
    fs::write(root.path().join("data/broken.db"), b"not a database").expect("broken");

    let harness = Harness::new(plugin);
    let groups = harness
        .run("groups", Fixture::system("linux", root.path()))
        .expect("groups");
    let rows: Vec<String> = groups
        .records
        .iter()
        .map(|record| {
            format!(
                "{} {:?} {:?} {:?}",
                record.title,
                record.int("gid"),
                record.text("members"),
                record.sources[0].note
            )
        })
        .collect();
    assert_eq!(
        rows,
        [
            r#"root Some(0) Some("无") Some("第 2 行")"#,
            r#"sudo Some(27) Some("kali, alice") Some("第 3 行")"#,
        ]
    );
    assert_eq!(
        groups.records[0].sources[0].path.as_deref(),
        Some("etc/group")
    );

    let release = harness
        .run("release", Fixture::system("linux", root.path()))
        .expect("release");
    assert_eq!(release.records.len(), 1);
    assert_eq!(release.records[0].text("name"), Some("Kali GNU/Linux"));
    assert_eq!(release.records[0].text("id"), Some("kali"));

    let items = harness
        .run("items", Fixture::system("linux", root.path()))
        .expect("items");
    let rows: Vec<(Option<&str>, Option<i64>, Option<&str>)> = items
        .records
        .iter()
        .map(|record| (record.text("name"), record.int("size"), record.text("seen")))
        .collect();
    assert_eq!(
        rows,
        [
            (Some("a"), Some(10), Some("2023-11-14T22:13:20Z")),
            (Some("b"), Some(20), None)
        ]
    );
    // The file that is no database leaves a warning; the run goes on.
    assert_eq!(items.warnings.len(), 1, "{:?}", items.warnings);
    assert_eq!(items.warnings[0].0, "INPUT_UNREADABLE");
}
