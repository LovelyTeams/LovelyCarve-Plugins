//! Music, films and podcasts of the device.

use lovelycarve_ios::{present, Database, HOME};
use lovelycarve_plugin::{Record, Result, Run, TimeConversion, Timestamp, Url};

#[derive(Record)]
#[record(
    id = "ios.media_item",
    label = "媒体资料库",
    title = "{title}",
    icon = "icons/media.svg"
)]
pub struct Item {
    #[field(label = "标题")]
    title: Option<String>,
    #[field(label = "艺人")]
    artist: Option<String>,
    #[field(label = "专辑")]
    album: Option<String>,
    #[field(label = "时长", kind = "duration")]
    duration: Option<f64>,
    #[field(label = "加入时间", timeline = "created")]
    added: Option<Timestamp>,
    #[field(label = "购买时间", timeline = "purchase")]
    purchased: Option<Timestamp>,
    #[field(label = "Apple 账户标识")]
    account: Option<String>,
    #[field(label = "文件")]
    file: Option<String>,
    #[field(label = "标识", key, hidden)]
    id: Option<String>,
}

pub fn library(run: &Run) -> Result<()> {
    let patterns = [
        format!("{HOME}/Media/iTunes_Control/iTunes/MediaLibrary.sqlitedb"),
        format!("{HOME}/Media/Music/**/MediaLibrary.sqlitedb"),
    ];
    for database in Database::open_all(run, &patterns)? {
        let sql =
            "SELECT i.item_pid AS pk, i.item_pid AS id, e.title, a.album_artist AS artist, l.album,
                          e.total_time_ms / 1000.0 AS duration, i.date_added, s.date_purchased,
                          s.account_id, e.location AS file
                   FROM item i
                   LEFT JOIN item_extra e ON e.item_pid = i.item_pid
                   LEFT JOIN item_store s ON s.item_pid = i.item_pid
                   LEFT JOIN album l ON l.album_pid = i.album_pid
                   LEFT JOIN album_artist a ON a.album_artist_pid = i.album_artist_pid
                   ORDER BY i.item_pid";
        database.records(run, "item", sql, |row| {
            Ok(Some(Item {
                title: present(row.read("title")),
                artist: present(row.read("artist")),
                album: present(row.read("album")),
                duration: row.read("duration"),
                added: row.time("date_added", TimeConversion::MacAbsolute),
                purchased: row.time("date_purchased", TimeConversion::MacAbsolute),
                account: row.read::<String>("account_id").filter(|id| id != "0"),
                file: present(row.read("file")),
                id: row.read("id"),
            }))
        })?;
    }
    Ok(())
}

#[derive(Record)]
#[record(
    id = "ios.podcast",
    label = "播客",
    title = "{title}",
    icon = "icons/podcast.svg",
    group = "show"
)]
pub struct Podcast {
    #[field(label = "节目")]
    show: Option<String>,
    #[field(label = "单集")]
    title: Option<String>,
    #[field(label = "上次播放", timeline = "playback")]
    played: Option<Timestamp>,
    #[field(label = "播放次数")]
    plays: Option<i64>,
    #[field(label = "下载时间", timeline = "download")]
    downloaded: Option<Timestamp>,
    #[field(label = "时长", kind = "duration")]
    duration: Option<f64>,
    #[field(label = "网页")]
    page: Option<Url>,
    #[field(label = "音频", key, hidden)]
    asset: Option<String>,
}

pub fn podcasts(run: &Run) -> Result<()> {
    let patterns = [format!(
        "{}/*/Documents/MTLibrary.sqlite",
        lovelycarve_ios::GROUPS
    )];
    for database in Database::open_all(run, &patterns)? {
        let sql = "SELECT e.Z_PK AS pk, p.ZTITLE AS show, e.ZTITLE AS title, e.ZLASTDATEPLAYED,
                          e.ZPLAYCOUNT AS plays, e.ZDOWNLOADDATE, e.ZDURATION AS duration,
                          e.ZWEBPAGEURL AS page, e.ZASSETURL AS asset
                   FROM ZMTEPISODE e LEFT JOIN ZMTPODCAST p ON p.Z_PK = e.ZPODCAST ORDER BY e.Z_PK";
        database.records(run, "ZMTEPISODE", sql, |row| {
            Ok(Some(Podcast {
                show: present(row.read("show")),
                title: present(row.read("title")),
                played: row.time("ZLASTDATEPLAYED", TimeConversion::MacAbsolute),
                plays: row.read("plays"),
                downloaded: row.time("ZDOWNLOADDATE", TimeConversion::MacAbsolute),
                duration: row.read("duration"),
                page: present(row.read("page")).map(Url),
                asset: present(row.read("asset")),
            }))
        })?;
    }
    Ok(())
}
