//! Installed apps: the paths FrontBoard keeps for each, with the name, version
//! and purchase written beside the app.

use std::collections::BTreeMap;

use lovelycarve_ios::{decoded, present, property_list, Database, Dictionary, HOME};
use lovelycarve_plugin::{Record, Result, Run, SourceRef, Timestamp};

#[derive(Default, Record)]
#[record(
    id = "ios.app",
    label = "安装的应用",
    title = "{name} ({bundle})",
    icon = "icons/app.svg"
)]
pub struct App {
    #[field(label = "名称")]
    name: Option<String>,
    #[field(label = "包名", key)]
    bundle: String,
    #[field(label = "版本")]
    version: Option<String>,
    #[field(label = "开发者")]
    developer: Option<String>,
    #[field(label = "购买账号")]
    purchaser: Option<String>,
    #[field(label = "下载时间", timeline = "installed")]
    purchased: Option<Timestamp>,
    #[field(label = "应用目录", kind = "path", hidden)]
    bundle_path: Option<String>,
    #[field(label = "数据目录", kind = "path", hidden)]
    data_path: Option<String>,
}

pub fn run(run: &Run) -> Result<()> {
    let mut apps: BTreeMap<String, (App, Vec<SourceRef>)> = BTreeMap::new();
    let path = format!("{HOME}/Library/FrontBoard/applicationState.db");
    if let Some(database) = Database::open(run, &path)? {
        let sql = "SELECT kvs.rowid AS id, kvs.value AS value
                   FROM kvs
                   JOIN key_tab ON key_tab.id = kvs.key
                   WHERE key_tab.key = 'compatibilityInfo'";
        database.rows(run, sql, |row| {
            let Some(value) = row.read::<Vec<u8>>("value") else {
                return Ok(());
            };
            let info = decoded(&value);
            let Some(info) = info.as_ref().and_then(Dictionary::of) else {
                return Ok(());
            };
            let Some(bundle) = info.text("bundleIdentifier") else {
                return Ok(());
            };
            let app = App {
                bundle: bundle.clone(),
                bundle_path: info.text("bundlePath"),
                data_path: info.text("sandboxPath"),
                ..App::default()
            };
            apps.insert(bundle, (app, vec![database.row("kvs", row.read("id"))]));
            Ok(())
        })?;
    }
    // What the App Store wrote beside each app, system apps excepted.
    let view = run.require_view()?;
    for path in view.find(&["private/var/containers/Bundle/Application/*/iTunesMetadata.plist"])? {
        let Some(metadata) = property_list(run, &path)? else {
            continue;
        };
        let Some(entries) = Dictionary::of(metadata.value()) else {
            continue;
        };
        let Some(bundle) = entries.text("softwareVersionBundleId") else {
            continue;
        };
        let directory = path.trim_end_matches("/iTunesMetadata.plist");
        let (app, sources) = apps.entry(bundle.clone()).or_default();
        app.bundle = bundle;
        app.name = entries.text("itemName");
        app.version = entries.text("bundleShortVersionString");
        app.developer = entries.text("artistName");
        let download = entries.dictionary("com.apple.iTunesStore.downloadInfo");
        app.purchaser = download
            .and_then(|download| download.dictionary("accountInfo"))
            .and_then(|account| account.text("AppleID"));
        app.purchased = download.and_then(|download| download.time("purchaseDate"));
        app.bundle_path
            .get_or_insert_with(|| format!("/{directory}"));
        sources.push(metadata.source().clone());
    }
    for (app, mut sources) in apps.into_values() {
        let app = named(run, app, &mut sources)?;
        sources
            .into_iter()
            .fold(run.record(&app), |record, source| record.source(source))
            .emit()?;
    }
    Ok(())
}

/// `app` with the name and version its own property list gives, when the App
/// Store gave none.
fn named(run: &Run, mut app: App, sources: &mut Vec<SourceRef>) -> Result<App> {
    let Some(directory) = app.bundle_path.as_deref().filter(|_| app.name.is_none()) else {
        return Ok(app);
    };
    let path = format!("{}/Info.plist", directory.trim_matches('/'));
    let Some(info) = property_list(run, &path)? else {
        return Ok(app);
    };
    if let Some(entries) = Dictionary::of(info.value()) {
        app.name =
            present(entries.text("CFBundleDisplayName")).or_else(|| entries.text("CFBundleName"));
        app.version = entries.text("CFBundleShortVersionString");
        sources.push(info.source().clone());
    }
    Ok(app)
}
