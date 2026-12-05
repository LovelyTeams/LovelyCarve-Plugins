//! What apps keep of the web: cookies and cached responses.

use lovelycarve_ios::{decoded, present, unreadable, Containers, Database, Dictionary};
use lovelycarve_plugin::{
    FileLocation, Record, Result, Run, TimeConversion, Timestamp, Url, Value,
};

use crate::stores::libraries;

#[derive(Record)]
#[record(
    id = "ios.cookie",
    label = "Cookie",
    title = "{host} {name}",
    icon = "icons/cookie.svg",
    group = "app"
)]
pub struct Cookie {
    #[field(label = "网站", key)]
    host: String,
    #[field(label = "名称", key)]
    name: String,
    #[field(label = "值")]
    value: String,
    #[field(label = "路径", key, hidden)]
    path: String,
    #[field(label = "创建时间", timeline = "created")]
    created: Option<Timestamp>,
    #[field(label = "过期时间")]
    expires: Option<Timestamp>,
    #[field(label = "应用", key)]
    app: Option<String>,
}

/// Largest cookie file read; browsers keep them far below.
const MAX_COOKIES: u64 = 64 * 1024 * 1024;

pub fn cookies(run: &Run) -> Result<()> {
    let places = libraries("Cookies/Cookies.binarycookies");
    let containers = Containers::default();
    let view = run.require_view()?;
    for path in view.find(&places.each_ref().map(String::as_str))? {
        let Some(file) = view.open(&path)? else {
            continue;
        };
        let bytes = match file.read_all(MAX_COOKIES) {
            Ok(bytes) => bytes,
            Err(error) => {
                unreadable(run, &path, error)?;
                continue;
            }
        };
        let app = containers.owner(run, &path)?;
        for (offset, cookie) in parse(&bytes) {
            let length = u32_at(cookie, 0).unwrap_or_default();
            let time = |at| TimeConversion::MacAbsolute.read(f64_at(cookie, at)?);
            run.record(&Cookie {
                host: text(cookie, 16),
                name: text(cookie, 20),
                value: text(cookie, 28),
                path: text(cookie, 24),
                created: time(48),
                expires: time(40),
                app: app.clone(),
            })
            .from(&file)
            .at(offset as u64, u64::from(length))
            .emit()?;
        }
    }
    Ok(())
}

/// The cookies of a file with their places in it. The file is made of pages,
/// whose sizes its header lists; a page starts with the places of its cookies.
fn parse(bytes: &[u8]) -> Vec<(usize, &[u8])> {
    let mut cookies = Vec::new();
    let Some(pages) = bytes
        .strip_prefix(b"cook")
        .and_then(|rest| rest.first_chunk())
        .map(|count| u32::from_be_bytes(*count) as usize)
    else {
        return cookies;
    };
    let Some(sizes) = pages
        .checked_mul(4)
        .and_then(|length| bytes[8..].get(..length))
    else {
        return cookies;
    };
    let mut start = 8 + sizes.len();
    for size in sizes.as_chunks().0 {
        let size = u32::from_be_bytes(*size) as usize;
        let Some(page) = bytes.get(start..).and_then(|rest| rest.get(..size)) else {
            break;
        };
        for index in 0..u32_at(page, 4).unwrap_or_default() as usize {
            let Some(offset) = u32_at(page, 8 + index * 4) else {
                break;
            };
            if let Some(cookie) = page.get(offset as usize..) {
                cookies.push((start + offset as usize, cookie));
            }
        }
        start += size;
    }
    cookies
}

fn u32_at(bytes: &[u8], offset: usize) -> Option<u32> {
    Some(u32::from_le_bytes(*bytes.get(offset..)?.first_chunk()?))
}

fn f64_at(bytes: &[u8], offset: usize) -> Option<f64> {
    Some(f64::from_le_bytes(*bytes.get(offset..)?.first_chunk()?))
}

/// The text whose place in the cookie is at `offset`.
fn text(cookie: &[u8], offset: usize) -> String {
    u32_at(cookie, offset)
        .and_then(|start| cookie.get(start as usize..))
        .and_then(|rest| rest.split(|byte| *byte == 0).next())
        .map(|text| String::from_utf8_lossy(text).into_owned())
        .unwrap_or_default()
}

#[derive(Record)]
#[record(
    id = "ios.web_cache",
    label = "网络缓存",
    title = "{url}",
    icon = "icons/cache.svg",
    group = "app"
)]
pub struct Cached {
    #[field(label = "缓存时间", timeline = "requested", key)]
    time: Option<Timestamp>,
    #[field(label = "网址", key)]
    url: Option<Url>,
    #[field(label = "状态码")]
    status: Option<i64>,
    #[field(label = "内容类型")]
    kind: Option<String>,
    #[field(label = "内容")]
    content: Option<FileLocation>,
    #[field(label = "应用", key)]
    app: Option<String>,
}

pub fn cache(run: &Run) -> Result<()> {
    let containers = Containers::default();
    for database in Database::open_all(run, &libraries("Caches/*/Cache.db"))? {
        if !database.has_table("cfurl_cache_response")? {
            continue;
        }
        let directory = database.path().trim_end_matches("/Cache.db").to_owned();
        let app = match containers.owner(run, database.path())? {
            Some(app) => Some(app),
            // The cache directory bears the app's identifier too.
            None => directory.rsplit('/').next().map(str::to_owned),
        };
        // A file beside the database holds all but small responses.
        let sql = "SELECT r.entry_ID AS id, r.request_key, r.time_stamp, b.response_object,
                          CASE WHEN d.isDataOnFS THEN d.receiver_data END AS file
                   FROM cfurl_cache_response r
                   LEFT JOIN cfurl_cache_receiver_data d ON d.entry_ID = r.entry_ID
                   LEFT JOIN cfurl_cache_blob_data b ON b.entry_ID = r.entry_ID
                   ORDER BY r.entry_ID";
        database.rows(run, sql, |row| {
            let response = row
                .read::<Vec<u8>>("response_object")
                .and_then(|response| decoded(&response));
            let response = response.as_ref().and_then(Dictionary::of);
            let fields = response
                .and_then(|response| response.get("Array"))
                .and_then(Value::as_array);
            let content = match row.read::<String>("file") {
                Some(name) => run
                    .require_view()?
                    .file(&format!("{directory}/fsCachedData/{name}"))?,
                None => None,
            };
            run.record(&Cached {
                // `2024-01-11 23:13:37`, in UTC.
                time: row
                    .read::<String>("time_stamp")
                    .and_then(|time| Timestamp::parse(&format!("{}Z", time.replace(' ', "T")))),
                url: present(row.read("request_key")).map(Url),
                status: fields.and_then(|fields| {
                    fields
                        .iter()
                        .filter_map(Value::as_i64)
                        .find(|status| (100..600).contains(status))
                }),
                kind: fields.and_then(|fields| content_type(fields)),
                content,
                app: app.clone(),
            })
            .source(database.row("cfurl_cache_response", row.read("id")))
            .emit()
        })?;
    }
    Ok(())
}

/// The content type among the fields of an archived response.
fn content_type(fields: &[Value]) -> Option<String> {
    fields
        .iter()
        .filter_map(Value::as_str)
        .find(|text| {
            !text.contains([' ', ':'])
                && text.split('/').filter(|part| !part.is_empty()).count() == 2
        })
        .map(str::to_owned)
}
