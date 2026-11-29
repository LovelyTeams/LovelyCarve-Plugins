//! Reads, trait reads, blobs and the structured field kinds through the
//! harness.

use super::*;
use crate::{schema::MAX_BLOB_BYTES, Analyzer, Blob, FileLocation, Geo, Plugin, RecordRef, Run};

#[derive(crate::Record)]
#[record(
    id = "test.account",
    label = "账户",
    icon = "icons/example.svg",
    account(id = "uid", name = "nick")
)]
struct Account {
    #[field(label = "账号", key)]
    uid: String,
    #[field(label = "昵称")]
    nick: Option<String>,
}

#[derive(crate::Record)]
#[record(
    id = "test.photo",
    label = "照片",
    icon = "icons/example.svg",
    media(field = "image", caption = "name"),
    location(position = "place")
)]
struct Photo {
    #[field(label = "名称")]
    name: String,
    #[field(label = "图片")]
    image: Option<Blob>,
    #[field(label = "原图")]
    original: Option<FileLocation>,
    #[field(label = "位置")]
    place: Option<Geo>,
    #[field(label = "来源", kind = "url")]
    url: Option<String>,
    #[field(label = "账户", references = "test.account")]
    account: Option<RecordRef>,
}

#[derive(crate::Reads)]
#[reads(type = "test.account")]
struct AccountKey {
    uid: String,
    nick: Option<String>,
}

#[derive(crate::Reads)]
#[reads(trait = "account")]
struct AnyAccount {
    id: String,
}

fn accounts(run: &Run) -> Result<()> {
    for (uid, nick) in [("u1", Some("甲")), ("u2", None)] {
        run.emit(&Account {
            uid: uid.to_owned(),
            nick: nick.map(str::to_owned),
        })?;
    }
    Ok(())
}

fn photos(run: &Run) -> Result<()> {
    let ids: Vec<String> = run
        .read::<AnyAccount>()?
        .map(|account| account.map(|account| account.id.clone()))
        .collect::<Result<_>>()?;
    for key in run.read::<AccountKey>()?.matching("uid", "u1") {
        let key = key?;
        let image = run.blob("image/png", b"\x89PNG fake")?;
        let too_large = run.blob("video/mp4", &vec![0; MAX_BLOB_BYTES as usize + 1])?;
        assert!(too_large.is_none());
        run.record(&Photo {
            name: format!(
                "{} of {}",
                key.nick.clone().unwrap_or_default(),
                ids.join("+")
            ),
            image,
            original: Some(FileLocation::new("part:1", "DCIM/a.jpg").mime("image/jpeg")),
            place: Some(Geo::new(31.23, 121.47)),
            url: Some("https://example.com/a".to_owned()),
            account: Some(RecordRef::key("uid", key.uid.as_str())),
        })
        .from_record(&key)
        .emit()?;
    }
    Ok(())
}

fn reading_plugin() -> Plugin {
    Plugin::new("org.test.reads")
        .name("读取")
        .icon(crate::icon::EXAMPLE_ICON)
        .analyzer(
            Analyzer::new("accounts", accounts)
                .label("账户")
                .target("os.linux")
                .emits::<Account>(),
        )
        .analyzer(
            Analyzer::new("photos", photos)
                .label("照片")
                .target("os.linux")
                .reads(crate::Reads::of::<AccountKey>())
                .reads(crate::Reads::of::<AnyAccount>().optional())
                .emits::<Photo>(),
        )
}

#[test]
fn readers_see_upstream_records_blobs_and_structured_values() {
    let root = tempfile::tempdir().expect("root");
    let harness = Harness::new(reading_plugin);
    let photos = harness.descriptor().analyzer("photos").expect("photos");
    assert_eq!(
        photos
            .reads
            .iter()
            .map(|read| (read.source.as_str(), read.optional))
            .collect::<Vec<_>>(),
        vec![("test.account", false), ("@account", true)]
    );
    let accounts = harness
        .run("accounts", Fixture::system("linux", root.path()))
        .expect("accounts");
    harness.upstream(&harness, &accounts);
    let run = harness
        .run("photos", Fixture::system("linux", root.path()))
        .expect("photos");
    let photo = run.of_type("test.photo")[0];
    assert_eq!(photo.text("name"), Some("甲 of u1+u2"));
    assert_eq!(run.blobs.len(), 1);
    assert_eq!(
        run.blobs.values().next().map(|blob| blob.mime.as_str()),
        Some("image/png")
    );
    assert_eq!(
        run.warnings
            .iter()
            .map(|(code, _, _)| code.as_str())
            .collect::<Vec<_>>(),
        vec!["blob_refused"]
    );
    let schema = harness.descriptor().record("test.photo").expect("schema");
    assert_eq!(crate::schema::traits::implemented(schema), vec!["location"]);
    assert_eq!(
        schema.media.as_ref().map(|media| media.field.as_str()),
        Some("image")
    );
}

#[test]
fn reads_check_field_kinds_against_the_producer() {
    #[derive(crate::Reads)]
    #[reads(type = "test.account")]
    #[allow(dead_code)]
    struct WrongKind {
        #[read(rename = "uid")]
        number: u64,
    }

    fn wrong(run: &Run) -> Result<()> {
        for item in run.read::<WrongKind>()? {
            item?;
        }
        Ok(())
    }

    fn plugin() -> Plugin {
        reading_plugin().analyzer(
            Analyzer::new("wrong", wrong)
                .label("错误")
                .target("os.linux")
                .reads(crate::Reads::of::<WrongKind>())
                .emits::<Photo>(),
        )
    }

    let root = tempfile::tempdir().expect("root");
    let harness = Harness::new(plugin);
    let accounts = harness
        .run("accounts", Fixture::system("linux", root.path()))
        .expect("accounts");
    harness.upstream(&harness, &accounts);
    let error = harness
        .run("wrong", Fixture::system("linux", root.path()))
        .expect_err("kind mismatch");
    assert_eq!(error.code, "READ_FIELD_MISMATCH");
}
