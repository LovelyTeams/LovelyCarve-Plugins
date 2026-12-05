//! The photo libraries: the user's own and those iOS keeps beside it, such as
//! what others shared in messages.

use std::collections::HashMap;

use lovelycarve_ios::{joined, position, present, Database, HOME};
use lovelycarve_plugin::{FileLocation, Geo, Record, Result, Run, TimeConversion, Timestamp, View};

#[derive(Record)]
#[record(
    id = "ios.photo",
    label = "照片与视频",
    title = "{name}",
    icon = "icons/asset.svg",
    group = "kind",
    deleted = "deleted",
    media(field = "preview", caption = "name"),
    location(position = "position", time = "taken")
)]
pub struct Photo {
    #[field(label = "预览")]
    preview: Option<FileLocation>,
    #[field(label = "文件名")]
    name: Option<String>,
    #[field(
        label = "类型",
        kind = "enum",
        choices = "photo=照片,panorama=全景照片,live=实况照片,screenshot=截屏,video=视频,slow_motion=慢动作视频,time_lapse=延时摄影,screen_recording=录屏"
    )]
    kind: Option<&'static str>,
    #[field(label = "拍摄时间", timeline = "created")]
    taken: Option<Timestamp>,
    #[field(label = "入库时间", timeline = "added")]
    added: Option<Timestamp>,
    #[field(label = "位置")]
    position: Option<Geo>,
    #[field(label = "设备")]
    camera: Option<String>,
    #[field(label = "来源应用")]
    app: Option<String>,
    #[field(label = "相簿")]
    albums: Vec<String>,
    #[field(label = "人物")]
    people: Vec<String>,
    #[field(label = "说明")]
    caption: Option<String>,
    #[field(label = "时长", kind = "duration")]
    duration: Option<f64>,
    #[field(label = "尺寸", hidden)]
    dimensions: Option<String>,
    #[field(label = "大小", kind = "size", hidden)]
    size: Option<u64>,
    #[field(label = "原始文件名", hidden)]
    original: Option<String>,
    #[field(label = "拍摄时区", hidden)]
    zone: Option<String>,
    #[field(label = "收藏", hidden)]
    favorite: Option<bool>,
    #[field(label = "已隐藏")]
    hidden: Option<bool>,
    #[field(label = "查看次数", hidden)]
    views: Option<i64>,
    #[field(label = "最后查看", hidden, timeline = "viewed")]
    viewed: Option<Timestamp>,
    #[field(label = "最后共享", hidden, timeline = "shared")]
    shared: Option<Timestamp>,
    #[field(label = "修改时间", hidden)]
    modified: Option<Timestamp>,
    #[field(label = "删除时间", hidden, timeline = "deleted")]
    removed: Option<Timestamp>,
    #[field(label = "已删除", hidden)]
    deleted: bool,
    #[field(label = "原文件")]
    file: Option<FileLocation>,
    #[field(label = "标识", key, hidden)]
    uuid: Option<String>,
}

/// The directory of the user's photos.
const MEDIA: &str = "private/var/mobile/Media";

/// The databases of the libraries, each with the directory its assets are in.
fn libraries(run: &Run) -> Result<Vec<(Database, String)>> {
    let places = [
        format!("{MEDIA}/PhotoData/Photos.sqlite"),
        format!("{HOME}/Library/Photos/Libraries/*/database/Photos.sqlite"),
    ];
    let databases = Database::open_all(run, &places.each_ref().map(String::as_str))?;
    Ok(databases
        .into_iter()
        .map(|database| {
            let files = match database.path().strip_suffix("/database/Photos.sqlite") {
                Some(library) => format!("{library}/originals"),
                None => MEDIA.to_owned(),
            };
            (database, files)
        })
        .collect())
}

pub fn photos(run: &Run) -> Result<()> {
    for (database, files) in libraries(run)? {
        // iOS 13 and earlier call the table differently.
        let table = if database.has_table("ZASSET")? {
            "ZASSET"
        } else {
            "ZGENERICASSET"
        };
        assets(run, &database, &files, table)?;
    }
    Ok(())
}

fn assets(run: &Run, database: &Database, files: &str, table: &str) -> Result<()> {
    let mut albums = album_titles(run, database)?;
    let mut people = names(run, database)?;
    let view = run.require_view()?;
    let sql = format!(
        "SELECT a.Z_PK AS id, a.ZDIRECTORY, a.ZFILENAME, a.ZKIND, a.ZKINDSUBTYPE, a.ZDATECREATED,
                a.ZADDEDDATE, a.ZMODIFICATIONDATE, a.ZLATITUDE, a.ZLONGITUDE, a.ZDURATION, a.ZWIDTH,
                a.ZHEIGHT, a.ZFAVORITE, a.ZHIDDEN, a.ZTRASHEDSTATE, a.ZTRASHEDDATE,
                a.ZLASTSHAREDDATE, a.ZUUID, t.ZORIGINALFILENAME, t.ZORIGINALFILESIZE,
                t.ZTIMEZONENAME, t.ZIMPORTEDBYDISPLAYNAME, t.ZIMPORTEDBYBUNDLEIDENTIFIER,
                t.ZCREATORBUNDLEID, t.ZTITLE, t.ZVIEWCOUNT, t.ZLASTVIEWEDDATE,
                t.ZGPSHORIZONTALACCURACY, e.ZCAMERAMAKE, e.ZCAMERAMODEL, d.ZLONGDESCRIPTION
         FROM {table} a
         LEFT JOIN ZADDITIONALASSETATTRIBUTES t ON t.Z_PK = a.ZADDITIONALATTRIBUTES
         LEFT JOIN ZEXTENDEDATTRIBUTES e ON e.Z_PK = a.ZEXTENDEDATTRIBUTES
         LEFT JOIN ZASSETDESCRIPTION d ON d.ZASSETATTRIBUTES = t.Z_PK
         ORDER BY a.Z_PK"
    );
    database.rows(run, &sql, |row| {
        let id = row.read::<i64>("id");
        let text = |column| present(row.read(column));
        let time = |column| row.time(column, TimeConversion::MacAbsolute);
        let path = joined([row.read("ZDIRECTORY"), row.read("ZFILENAME")], "/");
        let file = match &path {
            Some(path) => view.file(&format!("{files}/{path}"))?,
            None => None,
        };
        let preview = match (&file, &path) {
            (Some(file), _) if shows(&file.path) => Some(file.clone()),
            (_, Some(path)) => thumbnail(view, path)?.or_else(|| file.clone()),
            (_, None) => None,
        };
        run.record(&Photo {
            preview,
            name: text("ZFILENAME"),
            kind: kind(row.read("ZKIND"), row.read("ZKINDSUBTYPE")),
            taken: time("ZDATECREATED"),
            added: time("ZADDEDDATE"),
            position: position(
                row.read("ZLATITUDE"),
                row.read("ZLONGITUDE"),
                row.read("ZGPSHORIZONTALACCURACY"),
            ),
            camera: joined([row.read("ZCAMERAMAKE"), row.read("ZCAMERAMODEL")], " "),
            app: [
                "ZIMPORTEDBYDISPLAYNAME",
                "ZIMPORTEDBYBUNDLEIDENTIFIER",
                "ZCREATORBUNDLEID",
            ]
            .into_iter()
            .find_map(text),
            albums: id.and_then(|id| albums.remove(&id)).unwrap_or_default(),
            people: id.and_then(|id| people.remove(&id)).unwrap_or_default(),
            caption: joined([row.read("ZTITLE"), row.read("ZLONGDESCRIPTION")], "\n"),
            duration: row.read("ZDURATION").filter(|seconds| *seconds > 0.0),
            dimensions: row
                .read::<i64>("ZWIDTH")
                .zip(row.read::<i64>("ZHEIGHT"))
                .map(|(width, height)| format!("{width} × {height}")),
            size: row.read("ZORIGINALFILESIZE"),
            original: text("ZORIGINALFILENAME"),
            zone: text("ZTIMEZONENAME"),
            favorite: row.read("ZFAVORITE"),
            hidden: row.read("ZHIDDEN"),
            views: row.read("ZVIEWCOUNT"),
            viewed: time("ZLASTVIEWEDDATE"),
            shared: time("ZLASTSHAREDDATE"),
            modified: time("ZMODIFICATIONDATE"),
            removed: time("ZTRASHEDDATE"),
            deleted: row.read("ZTRASHEDSTATE").unwrap_or_default(),
            file,
            uuid: row.read("ZUUID"),
        })
        .source(database.row(table, id))
        .emit()
    })
}

fn kind(kind: Option<i64>, detail: Option<i64>) -> Option<&'static str> {
    Some(match (kind?, detail) {
        (_, Some(1)) => "panorama",
        (_, Some(2)) => "live",
        (_, Some(10)) => "screenshot",
        (_, Some(101)) => "slow_motion",
        (_, Some(102)) => "time_lapse",
        (_, Some(103)) => "screen_recording",
        (0, _) => "photo",
        (1, _) => "video",
        _ => return None,
    })
}

/// Whether the record view can show a file of this name itself.
fn shows(path: &str) -> bool {
    let extension = path.rsplit('.').next().unwrap_or_default();
    ["jpg", "jpeg", "png", "gif", "webp", "mov", "mp4"]
        .iter()
        .any(|shown| shown.eq_ignore_ascii_case(extension))
}

/// The largest thumbnail of an asset. The device keeps thumbnails of assets it
/// left in iCloud, too.
fn thumbnail(view: &View, asset: &str) -> Result<Option<FileLocation>> {
    let directory = format!("{MEDIA}/PhotoData/Thumbnails/V2/{asset}");
    let largest = view
        .list_or_empty(&directory)?
        .into_iter()
        .filter(|node| node.is_file() && shows(&node.name))
        .max_by_key(|node| node.size);
    match largest {
        Some(node) => view.file(&format!("{directory}/{}", node.name)),
        None => Ok(None),
    }
}

/// The titles of the albums each asset is in.
fn album_titles(run: &Run, database: &Database) -> Result<HashMap<i64, Vec<String>>> {
    let mut titles: HashMap<i64, Vec<String>> = HashMap::new();
    if let Some([table, album, asset]) = database.relation("ALBUMS", "ASSETS")? {
        let sql = format!(
            "SELECT j.{asset} AS asset, g.ZTITLE AS title FROM {table} j
             JOIN ZGENERICALBUM g ON g.Z_PK = j.{album} WHERE g.ZTITLE <> '' ORDER BY g.Z_PK"
        );
        database.rows(run, &sql, |row| {
            if let (Some(asset), Some(title)) = (row.read("asset"), row.read("title")) {
                titles.entry(asset).or_default().push(title);
            }
            Ok(())
        })?;
    }
    Ok(titles)
}

/// The names of the people recognized in each asset.
fn names(run: &Run, database: &Database) -> Result<HashMap<i64, Vec<String>>> {
    let mut names: HashMap<i64, Vec<String>> = HashMap::new();
    if database.has_table("ZDETECTEDFACE")? {
        let sql = "SELECT DISTINCT coalesce(f.ZASSETFORFACE, f.ZASSET) AS asset,
                          coalesce(nullif(p.ZFULLNAME, ''), p.ZDISPLAYNAME) AS name
                   FROM ZDETECTEDFACE f
                   JOIN ZPERSON p ON p.Z_PK = coalesce(f.ZPERSONFORFACE, f.ZPERSON)
                   ORDER BY p.Z_PK";
        database.rows(run, sql, |row| {
            if let (Some(asset), Some(name)) = (row.read("asset"), present(row.read("name"))) {
                names.entry(asset).or_default().push(name);
            }
            Ok(())
        })?;
    }
    Ok(names)
}

#[derive(Record)]
#[record(
    id = "ios.album",
    label = "相簿",
    title = "{title}",
    icon = "icons/album.svg",
    group = "kind",
    deleted = "deleted"
)]
pub struct Album {
    #[field(label = "名称", key)]
    title: String,
    #[field(
        label = "类型",
        kind = "enum",
        choices = "album=相簿,shared=共享相簿,import=导入批次,conversation=信息会话,folder=文件夹"
    )]
    kind: Option<&'static str>,
    #[field(label = "项目数")]
    count: Option<i64>,
    #[field(label = "所有者")]
    owner: Option<String>,
    #[field(label = "受邀者")]
    invitees: Vec<String>,
    #[field(label = "创建时间", timeline = "created", key)]
    created: Option<Timestamp>,
    #[field(label = "删除时间", hidden, timeline = "deleted")]
    removed: Option<Timestamp>,
    #[field(label = "已删除", hidden)]
    deleted: bool,
}

pub fn albums(run: &Run) -> Result<()> {
    for (database, _) in libraries(run)? {
        let mut invitees: HashMap<i64, Vec<String>> = HashMap::new();
        if database.has_table("ZCLOUDSHAREDALBUMINVITATIONRECORD")? {
            let sql = "SELECT ZALBUM, ZINVITEEFULLNAME, ZINVITEEEMAILKEY
                       FROM ZCLOUDSHAREDALBUMINVITATIONRECORD ORDER BY Z_PK";
            database.rows(run, sql, |row| {
                let name = present(row.read("ZINVITEEFULLNAME"))
                    .or_else(|| present(row.read("ZINVITEEEMAILKEY")));
                if let (Some(album), Some(name)) = (row.read("ZALBUM"), name) {
                    invitees.entry(album).or_default().push(name);
                }
                Ok(())
            })?;
        }
        let sql = "SELECT Z_PK, ZTITLE, ZKIND, ZCREATIONDATE, ZCLOUDCREATIONDATE, ZCACHEDCOUNT,
                          ZCLOUDOWNERFULLNAME, ZTRASHEDSTATE, ZTRASHEDDATE
                   FROM ZGENERICALBUM ORDER BY Z_PK";
        database.rows(run, sql, |row| {
            let Some(title) = present(row.read("ZTITLE")) else {
                return Ok(());
            };
            let id = row.read::<i64>("Z_PK");
            let time = |column| row.time(column, TimeConversion::MacAbsolute);
            run.record(&Album {
                title,
                kind: match row.read::<i64>("ZKIND") {
                    Some(2) => Some("album"),
                    Some(1505) => Some("shared"),
                    Some(1506) => Some("import"),
                    Some(1509) => Some("conversation"),
                    Some(3999 | 4000) => Some("folder"),
                    _ => None,
                },
                count: row.read("ZCACHEDCOUNT"),
                owner: present(row.read("ZCLOUDOWNERFULLNAME")),
                invitees: id.and_then(|id| invitees.remove(&id)).unwrap_or_default(),
                created: time("ZCREATIONDATE").or_else(|| time("ZCLOUDCREATIONDATE")),
                removed: time("ZTRASHEDDATE"),
                deleted: row.read("ZTRASHEDSTATE").unwrap_or_default(),
            })
            .source(database.row("ZGENERICALBUM", id))
            .emit()
        })?;
    }
    Ok(())
}

#[derive(Record)]
#[record(
    id = "ios.photo_person",
    label = "照片中的人物",
    title = "{name}",
    icon = "icons/person.svg"
)]
pub struct Person {
    #[field(label = "姓名", key)]
    name: String,
    #[field(label = "照片数")]
    photos: Option<i64>,
    #[field(label = "标识", key, hidden)]
    uuid: Option<String>,
}

pub fn people(run: &Run) -> Result<()> {
    for (database, _) in libraries(run)? {
        if !database.has_table("ZPERSON")? {
            continue;
        }
        let sql = "SELECT p.Z_PK AS id, coalesce(nullif(p.ZFULLNAME, ''), p.ZDISPLAYNAME) AS name,
                          p.ZPERSONUUID,
                          count(DISTINCT coalesce(f.ZASSETFORFACE, f.ZASSET)) AS photos
                   FROM ZPERSON p
                   LEFT JOIN ZDETECTEDFACE f ON coalesce(f.ZPERSONFORFACE, f.ZPERSON) = p.Z_PK
                   GROUP BY p.Z_PK ORDER BY p.Z_PK";
        database.rows(run, sql, |row| {
            let Some(name) = present(row.read("name")) else {
                return Ok(());
            };
            run.record(&Person {
                name,
                photos: row.read("photos"),
                uuid: row.read("ZPERSONUUID"),
            })
            .source(database.row("ZPERSON", row.read("id")))
            .emit()
        })?;
    }
    Ok(())
}
