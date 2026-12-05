//! Visited pages and what was searched for.

use std::collections::HashSet;

use lovelycarve_ios::{
    activity::events, percent_decoded, present, property_list, Database, Dictionary, APPS, GROUPS,
    HOME,
};
use lovelycarve_plugin::{Record, Result, Run, SourceRef, TimeConversion, Timestamp, Url};

use crate::stores::{chromium, firefox, safari, safari_time};

#[derive(Default, Record)]
#[record(
    id = "ios.web_visit",
    label = "浏览记录",
    title = "{title}",
    icon = "icons/visit.svg",
    group = "browser",
    web_visit(url = "url", title = "title", time = "time")
)]
pub struct Visit {
    #[field(label = "访问时间", timeline = "visited", key)]
    time: Option<Timestamp>,
    #[field(label = "标题")]
    title: Option<String>,
    #[field(label = "网址", key)]
    url: Option<Url>,
    #[field(label = "访问次数")]
    count: Option<i64>,
    #[field(label = "来自其他设备")]
    synced: Option<bool>,
    #[field(label = "浏览器")]
    browser: String,
    #[field(label = "用户配置", hidden)]
    profile: Option<String>,
}

impl Visit {
    /// The address and the second of the visit.
    fn identity(&self) -> Option<(String, String)> {
        let second = self.time.as_ref()?.as_str().chars().take(19).collect();
        Some((self.url.as_ref()?.0.clone(), second))
    }
}

pub fn visits(run: &Run) -> Result<()> {
    each_visit(run, |visit, source| {
        run.record(&visit).source(source).emit()
    })
}

/// Hands every visit of every browser to `read`.
fn each_visit(run: &Run, mut read: impl FnMut(Visit, SourceRef) -> Result<()>) -> Result<()> {
    let mut seen = HashSet::new();
    for store in safari(run, "History.db")? {
        let database = &store.database;
        let sql = "SELECT v.id, v.visit_time, v.title, v.origin, i.url, i.visit_count
                   FROM history_visits v LEFT JOIN history_items i ON i.id = v.history_item
                   ORDER BY v.id";
        database.rows(run, sql, |row| {
            let visit = Visit {
                time: safari_time(row, "visit_time"),
                title: present(row.read("title")),
                url: row.read("url").map(Url),
                count: row.read("visit_count"),
                synced: row.read("origin"),
                browser: store.browser.clone(),
                profile: store.profile.clone(),
            };
            seen.extend(visit.identity());
            read(visit, database.row("history_visits", row.read("id")))
        })?;
    }
    // The system remembers visits for some weeks, whatever Safari forgets.
    events(run, "/safari/history", |event| {
        let visit = Visit {
            time: event.start,
            url: present(event.text).map(Url),
            synced: Some(event.remote),
            browser: "Safari".to_owned(),
            ..Visit::default()
        };
        if visit.identity().is_some_and(|visit| seen.insert(visit)) {
            read(visit, event.source)?;
        }
        Ok(())
    })?;
    for store in chromium(run, &["History"], "urls")? {
        let database = &store.database;
        let sql =
            "SELECT v.id, v.visit_time, v.originator_cache_guid, u.url, u.title, u.visit_count
                   FROM visits v LEFT JOIN urls u ON u.id = v.url ORDER BY v.id";
        database.rows(run, sql, |row| {
            let visit = Visit {
                time: row.time("visit_time", TimeConversion::Webkit),
                title: present(row.read("title")),
                url: row.read("url").map(Url),
                count: row.read("visit_count"),
                synced: row
                    .read::<String>("originator_cache_guid")
                    .map(|device| !device.is_empty()),
                browser: store.browser.clone(),
                profile: store.profile.clone(),
            };
            read(visit, database.row("visits", row.read("id")))
        })?;
    }
    for store in firefox(run)? {
        let database = &store.database;
        let sql = "SELECT v.id, v.visit_date, v.is_local, p.url, p.title, p.visit_count_local
                   FROM moz_historyvisits v LEFT JOIN moz_places p ON p.id = v.place_id
                   ORDER BY v.id";
        database.rows(run, sql, |row| {
            let visit = Visit {
                time: row.time("visit_date", TimeConversion::UnixMs),
                title: present(row.read("title")),
                url: row.read("url").map(Url),
                count: row.read("visit_count_local"),
                synced: row.read::<bool>("is_local").map(|local| !local),
                browser: store.browser.clone(),
                profile: None,
            };
            read(visit, database.row("moz_historyvisits", row.read("id")))
        })?;
    }
    let places = [APPS, GROUPS]
        .map(|containers| format!("{containers}/*/Library/Application Support/History.sqlite"));
    for database in Database::open_all(run, &places)? {
        if !database.has_table("ZPAGEVISITMANAGEDOBJECT")? {
            continue;
        }
        let sql = "SELECT v.Z_PK AS id, v.ZDATE, e.ZURL, e.ZTITLE, e.ZNUMBEROFTOTALVISITS
                   FROM ZPAGEVISITMANAGEDOBJECT v
                   LEFT JOIN ZBROWSINGHISTORYENTRYMANAGEDOBJECT e ON e.Z_PK = v.ZHISTORYENTRY
                   ORDER BY v.Z_PK";
        database.rows(run, sql, |row| {
            let visit = Visit {
                time: row.time("ZDATE", TimeConversion::MacAbsolute),
                title: present(row.read("ZTITLE")),
                url: row.read("ZURL").map(Url),
                count: row.read("ZNUMBEROFTOTALVISITS"),
                browser: "DuckDuckGo".to_owned(),
                ..Visit::default()
            };
            read(
                visit,
                database.row("ZPAGEVISITMANAGEDOBJECT", row.read("id")),
            )
        })?;
    }
    Ok(())
}

#[derive(Record)]
#[record(
    id = "ios.web_search",
    label = "搜索记录",
    title = "{term}",
    icon = "icons/search.svg",
    group = "site"
)]
pub struct Search {
    #[field(label = "搜索时间", timeline = "searched", key)]
    time: Option<Timestamp>,
    #[field(label = "搜索内容", key)]
    term: String,
    #[field(label = "网站")]
    site: Option<String>,
    #[field(label = "浏览器")]
    browser: String,
    #[field(label = "网址", hidden)]
    url: Option<Url>,
}

pub fn searches(run: &Run) -> Result<()> {
    let places = [
        format!("{HOME}/Library/Preferences/com.apple.mobilesafari.plist"),
        format!("{APPS}/*/Library/Preferences/com.apple.mobilesafari.plist"),
    ];
    for path in run
        .require_view()?
        .find(&places.each_ref().map(String::as_str))?
    {
        recent(run, &path)?;
    }
    // A page of results counts again with every page turned.
    let mut seen = HashSet::new();
    each_visit(run, |visit, source| {
        let Some((site, term)) = visit.url.as_ref().and_then(|url| search(&url.0)) else {
            return Ok(());
        };
        if !seen.insert((visit.time.clone(), term.clone())) {
            return Ok(());
        }
        run.record(&Search {
            time: visit.time,
            term,
            site: Some(site),
            browser: visit.browser,
            url: visit.url,
        })
        .source(source)
        .emit()
    })
}

/// The searches Safari offers again.
fn recent(run: &Run, path: &str) -> Result<()> {
    let Some(plist) = property_list(run, path)? else {
        return Ok(());
    };
    let Some(root) = Dictionary::of(plist.value()) else {
        return Ok(());
    };
    for search in root.dictionaries("RecentWebSearches") {
        if let Some(term) = search.text("SearchString") {
            run.record(&Search {
                time: search.time("Date"),
                term,
                site: None,
                browser: "Safari".to_owned(),
                url: None,
            })
            .source(plist.source().clone())
            .emit()?;
        }
    }
    Ok(())
}

/// Sites by a name in their host, with the parameters that hold the search.
const SEARCHES: [(&str, &[&str]); 18] = [
    ("google", &["q"]),
    ("bing", &["q"]),
    ("baidu", &["wd", "word"]),
    ("sogou", &["query", "keyword"]),
    ("sm", &["q"]),
    ("toutiao", &["keyword"]),
    ("duckduckgo", &["q"]),
    ("ecosia", &["q"]),
    ("yahoo", &["p"]),
    ("yandex", &["text"]),
    ("naver", &["query"]),
    ("youtube", &["search_query"]),
    ("bilibili", &["keyword"]),
    ("zhihu", &["q"]),
    ("taobao", &["q"]),
    ("jd", &["keyword"]),
    ("amazon", &["k"]),
    // Also the name of other sites' search hosts.
    ("so", &["q"]),
];

/// The site and the text of the search whose results `url` shows.
fn search(url: &str) -> Option<(String, String)> {
    let (address, query) = url.split_once('?')?;
    let (host, path) = address.split_once("://")?.1.split_once('/')?;
    let (_, parameters) = SEARCHES
        .iter()
        .find(|(name, _)| host.split('.').any(|label| label == *name))?;
    // Google names the target of a link like a search.
    if host.contains("google.") && !path.starts_with("search") {
        return None;
    }
    query
        .split(['&', '#'])
        .filter_map(|pair| pair.split_once('='))
        .find(|(name, _)| parameters.contains(name))
        .map(|(_, term)| percent_decoded(&term.replace('+', " ")))
        .and_then(|term| present(Some(term)))
        .map(|term| (host.to_owned(), term))
}

#[cfg(test)]
mod tests {
    use super::search;

    #[test]
    fn searches_read_from_result_pages() {
        let found = |url| search(url).map(|(_, term)| term);
        assert_eq!(
            found("https://www.google.com.hk/search?hl=zh&q=ios+%E5%8F%96%E8%AF%81#x"),
            Some("ios 取证".to_owned())
        );
        assert_eq!(
            found("https://m.baidu.com/s?word=%E5%A4%A9%E6%B0%94"),
            Some("天气".to_owned())
        );
        assert_eq!(
            found("https://www.google.com/url?q=https://example.com"),
            None
        );
        assert_eq!(found("https://example.com/search?q=term"), None);
        assert_eq!(found("https://www.bing.com/search?q="), None);
    }
}
