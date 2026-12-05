//! Bookmarks, open tabs and downloads.

use std::collections::HashMap;

use lovelycarve_ios::{decoded, present, property_list, unreadable, Dictionary, HOME};
use lovelycarve_plugin::{
    Error, FileRef, Record, Result, Run, TimeConversion, Timestamp, Url, Value,
};
use serde_json::Value as Json;

use crate::stores::{
    chromium, chromium_places, chromium_profile, firefox, safari, safari_places, safari_time,
};

#[derive(Record)]
#[record(
    id = "ios.web_bookmark",
    label = "书签",
    title = "{title}",
    icon = "icons/bookmark.svg",
    group = "browser"
)]
pub struct Bookmark {
    #[field(label = "标题")]
    title: Option<String>,
    #[field(label = "网址", key)]
    url: Option<Url>,
    #[field(label = "文件夹", key)]
    folder: Option<String>,
    #[field(label = "添加时间", timeline = "created")]
    added: Option<Timestamp>,
    #[field(label = "浏览器", key)]
    browser: String,
}

/// Largest bookmark file read.
const MAX_BOOKMARKS: u64 = 64 * 1024 * 1024;

pub fn bookmarks(run: &Run) -> Result<()> {
    for store in safari(run, "Bookmarks.db")? {
        let database = &store.database;
        let sql = "SELECT b.id, b.title, b.url, b.last_modified, f.title AS folder
                   FROM bookmarks b LEFT JOIN bookmarks f ON f.id = b.parent
                   WHERE b.url <> '' ORDER BY b.id";
        database.rows(run, sql, |row| {
            run.record(&Bookmark {
                title: row.read("title"),
                url: row.read("url").map(Url),
                folder: present(row.read("folder")),
                added: safari_time(row, "last_modified"),
                browser: store.browser.clone(),
            })
            .source(database.row("bookmarks", row.read("id")))
            .emit()
        })?;
    }
    let view = run.require_view()?;
    let pattern = format!("{HOME}/Library/WebClips/*.webclip/Info.plist");
    for path in view.find(&[&pattern])? {
        let Some(list) = property_list(run, &path)? else {
            continue;
        };
        let clip = Dictionary::of(list.value());
        let text = |key| clip.and_then(|clip| present(clip.text(key)));
        let bookmark = Bookmark {
            title: text("Title"),
            url: text("URL").map(Url),
            folder: None,
            added: None,
            browser: "Web Clip".to_owned(),
        };
        run.record(&bookmark).source(list.source().clone()).emit()?;
    }
    let places = chromium_places(&["Bookmarks", "AccountBookmarks"]);
    let places: Vec<&str> = places.iter().map(String::as_str).collect();
    for path in view.find(&places)? {
        let Some((browser, _)) = chromium_profile(&path) else {
            continue;
        };
        let Some(file) = view.open(&path)? else {
            continue;
        };
        let roots = file.read_all(MAX_BOOKMARKS).and_then(|bytes| {
            serde_json::from_slice::<Json>(&bytes)
                .map_err(|error| Error::new("INPUT_MALFORMED", error.to_string()))
        });
        match roots {
            Ok(roots) => {
                for root in roots["roots"].as_object().into_iter().flatten() {
                    folder(run, &file, &browser, None, root.1)?;
                }
            }
            Err(error) => unreadable(run, &path, error)?,
        }
    }
    for store in firefox(run)? {
        let database = &store.database;
        let sql =
            "SELECT b.id, b.dateAdded, coalesce(nullif(b.title, ''), p.title) AS title, p.url,
                          f.title AS folder
                   FROM moz_bookmarks b JOIN moz_places p ON p.id = b.fk
                   LEFT JOIN moz_bookmarks f ON f.id = b.parent
                   WHERE b.type = 1 ORDER BY b.id";
        database.rows(run, sql, |row| {
            run.record(&Bookmark {
                title: row.read("title"),
                url: row.read("url").map(Url),
                folder: present(row.read("folder")),
                added: row.time("dateAdded", TimeConversion::UnixMs),
                browser: store.browser.clone(),
            })
            .source(database.row("moz_bookmarks", row.read("id")))
            .emit()
        })?;
    }
    Ok(())
}

/// Emits the bookmarks below one node of a Chromium bookmark file.
fn folder(
    run: &Run,
    file: &FileRef,
    browser: &str,
    parent: Option<&str>,
    node: &Json,
) -> Result<()> {
    let name = node["name"].as_str();
    if let Some(url) = node["url"].as_str() {
        let added = node["date_added"]
            .as_str()
            .and_then(|time| time.parse::<i64>().ok());
        run.record(&Bookmark {
            title: name.map(str::to_owned),
            url: Some(Url(url.to_owned())),
            folder: parent.map(str::to_owned),
            added: added.and_then(|time| TimeConversion::Webkit.read(time)),
            browser: browser.to_owned(),
        })
        .from(file)
        .emit()?;
    }
    for child in node["children"].as_array().into_iter().flatten() {
        folder(run, file, browser, name, child)?;
    }
    Ok(())
}

#[derive(Default, Record)]
#[record(
    id = "ios.web_tab",
    label = "标签页",
    title = "{title}",
    icon = "icons/tab.svg",
    group = "device"
)]
pub struct Tab {
    #[field(label = "最后浏览", timeline = "visited")]
    viewed: Option<Timestamp>,
    #[field(label = "标题")]
    title: Option<String>,
    #[field(label = "网址", key)]
    url: Option<Url>,
    #[field(label = "所在设备")]
    device: Option<String>,
    #[field(label = "标签页组")]
    group: Option<String>,
    #[field(label = "无痕浏览")]
    private: Option<bool>,
    #[field(label = "关闭时间", timeline = "closed")]
    closed: Option<Timestamp>,
    #[field(label = "修改时间", hidden)]
    modified: Option<Timestamp>,
    #[field(label = "标识", key, hidden)]
    identifier: Option<String>,
}

pub fn tabs(run: &Run) -> Result<()> {
    for store in safari(run, "BrowserState.db")? {
        let database = &store.database;
        let sql = "SELECT rowid AS id, uuid, title, url, last_viewed_time, private_browsing
                   FROM tabs ORDER BY rowid";
        database.rows(run, sql, |row| {
            run.record(&Tab {
                viewed: safari_time(row, "last_viewed_time"),
                title: row.read("title"),
                url: row.read("url").map(Url),
                private: row.read("private_browsing"),
                identifier: row.read("uuid"),
                ..Tab::default()
            })
            .source(database.row("tabs", row.read("id")))
            .emit()
        })?;
    }
    for store in safari(run, "CloudTabs.db")? {
        let database = &store.database;
        let sql = "SELECT t.rowid AS id, t.title, t.url, t.tab_uuid, t.system_fields, d.device_name
                   FROM cloud_tabs t LEFT JOIN cloud_tab_devices d ON d.device_uuid = t.device_uuid
                   ORDER BY t.rowid";
        database.rows(run, sql, |row| {
            let fields = row
                .read::<Vec<u8>>("system_fields")
                .and_then(|fields| decoded(&fields));
            run.record(&Tab {
                title: row.read("title"),
                url: row.read("url").map(Url),
                device: row.read("device_name"),
                modified: fields
                    .as_ref()
                    .and_then(Dictionary::of)
                    .and_then(|fields| fields.time("RecordMtime")),
                identifier: row.read("tab_uuid"),
                ..Tab::default()
            })
            .source(database.row("cloud_tabs", row.read("id")))
            .emit()
        })?;
    }
    for store in safari(run, "SafariTabs.db")? {
        let database = &store.database;
        // Folders hold the tabs of a window, a group or a profile.
        let mut folders: HashMap<i64, (Option<i64>, Option<String>)> = HashMap::new();
        let sql = "SELECT id, parent, title FROM bookmarks WHERE url IS NULL OR url = ''";
        database.rows(run, sql, |row| {
            if let Some(id) = row.read("id") {
                folders.insert(id, (row.read("parent"), present(row.read("title"))));
            }
            Ok(())
        })?;
        let sql = "SELECT id, parent, title, url, external_uuid, last_modified, date_closed,
                          extra_attributes, local_attributes
                   FROM bookmarks WHERE url <> '' AND coalesce(deleted, 0) = 0 ORDER BY id";
        database.rows(run, sql, |row| {
            let attributes = |column| {
                let bytes: Vec<u8> = row.read(column)?;
                decoded(&bytes)
            };
            let viewed = [
                ("extra_attributes", "DateLastViewed"),
                ("local_attributes", "LastVisitTime"),
            ]
            .into_iter()
            .find_map(|(column, key)| time(&attributes(column)?, key));
            let above = ancestors(&folders, row.read("parent"));
            run.record(&Tab {
                viewed,
                title: row.read("title"),
                url: row.read("url").map(Url),
                group: above.first().cloned(),
                private: Some(
                    above
                        .iter()
                        .any(|title| ["Private", "PrivatePinned"].contains(&title.as_str())),
                ),
                closed: safari_time(row, "date_closed"),
                modified: safari_time(row, "last_modified"),
                identifier: row.read("external_uuid"),
                ..Tab::default()
            })
            .source(database.row("bookmarks", row.read("id")))
            .emit()
        })?;
    }
    Ok(())
}

fn time(attributes: &Value, key: &str) -> Option<Timestamp> {
    Dictionary::of(attributes)?.time(key)
}

/// The titles of the folders around one, from the inside out.
fn ancestors(
    folders: &HashMap<i64, (Option<i64>, Option<String>)>,
    mut folder: Option<i64>,
) -> Vec<String> {
    let mut titles = Vec::new();
    // A damaged database can have folders inside each other.
    for _ in 0..folders.len() {
        let Some((parent, title)) = folder.and_then(|folder| folders.get(&folder)) else {
            break;
        };
        titles.extend(title.clone());
        folder = *parent;
    }
    titles
}

#[derive(Record)]
#[record(
    id = "ios.web_download",
    label = "下载记录",
    title = "{path}",
    icon = "icons/download.svg",
    group = "browser"
)]
pub struct Download {
    #[field(label = "下载时间", timeline = "downloaded", key)]
    time: Option<Timestamp>,
    #[field(label = "网址", key)]
    url: Option<Url>,
    #[field(label = "保存位置", kind = "path")]
    path: Option<String>,
    #[field(label = "大小", kind = "size")]
    size: Option<u64>,
    #[field(label = "已下载", kind = "size")]
    received: Option<u64>,
    #[field(label = "浏览器")]
    browser: String,
}

pub fn downloads(run: &Run) -> Result<()> {
    let places = safari_places("Downloads/Downloads.plist");
    for path in run
        .require_view()?
        .find(&places.each_ref().map(String::as_str))?
    {
        let Some(plist) = property_list(run, &path)? else {
            continue;
        };
        let Some(root) = Dictionary::of(plist.value()) else {
            continue;
        };
        for entry in root.dictionaries("DownloadHistory") {
            let bytes = |key| entry.int(key).and_then(|bytes| u64::try_from(bytes).ok());
            run.record(&Download {
                time: entry.time("DownloadEntryDateAddedKey"),
                url: entry.text("DownloadEntryURL").map(Url),
                path: entry.text("DownloadEntryPath"),
                size: bytes("DownloadEntryProgressTotalToLoad"),
                received: bytes("DownloadEntryProgressBytesSoFar"),
                browser: "Safari".to_owned(),
            })
            .source(plist.source().clone())
            .emit()?;
        }
    }
    for store in chromium(run, &["History"], "urls")? {
        let database = &store.database;
        if !database.has_table("downloads")? {
            continue;
        }
        let sql =
            "SELECT d.id, d.start_time, d.target_path, d.total_bytes, d.received_bytes, d.tab_url,
                          c.url
                   FROM downloads d
                   LEFT JOIN downloads_url_chains c ON c.id = d.id AND c.chain_index = 0
                   ORDER BY d.id";
        database.rows(run, sql, |row| {
            run.record(&Download {
                time: row.time("start_time", TimeConversion::Webkit),
                url: present(row.read("url"))
                    .or_else(|| row.read("tab_url"))
                    .map(Url),
                path: row.read("target_path"),
                size: row.read("total_bytes"),
                received: row.read("received_bytes"),
                browser: store.browser.clone(),
            })
            .source(database.row("downloads", row.read("id")))
            .emit()
        })?;
    }
    Ok(())
}
