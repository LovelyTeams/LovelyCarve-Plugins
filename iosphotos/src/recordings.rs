//! Voice Memos.

use lovelycarve_ios::{device_path, present, Database, GROUPS, HOME};
use lovelycarve_plugin::{FileLocation, Record, Result, Run, TimeConversion, Timestamp};

#[derive(Record)]
#[record(
    id = "ios.recording",
    label = "语音备忘录",
    title = "{title}",
    icon = "icons/recording.svg",
    deleted = "deleted",
    media(field = "file", caption = "title")
)]
pub struct Recording {
    #[field(label = "录制时间", timeline = "created", key)]
    recorded: Option<Timestamp>,
    #[field(label = "标题")]
    title: Option<String>,
    #[field(label = "时长", kind = "duration")]
    duration: Option<f64>,
    #[field(label = "录音")]
    file: Option<FileLocation>,
    #[field(label = "文件夹")]
    folder: Option<String>,
    #[field(label = "删除时间", hidden, timeline = "deleted")]
    removed: Option<Timestamp>,
    #[field(label = "已删除", hidden)]
    deleted: bool,
    #[field(label = "文件名", key, hidden)]
    path: Option<String>,
}

pub fn run(run: &Run) -> Result<()> {
    let places = [
        format!("{GROUPS}/*/Recordings/CloudRecordings.db"),
        format!("{HOME}/Media/Recordings/CloudRecordings.db"),
        format!("{HOME}/Media/Recordings/Recordings.db"),
    ];
    for database in Database::open_all(run, &places.each_ref().map(String::as_str))? {
        let table = if database.has_table("ZCLOUDRECORDING")? {
            "ZCLOUDRECORDING"
        } else {
            "ZRECORDING"
        };
        let sql = format!(
            "SELECT r.Z_PK AS id, r.ZDATE, r.ZDURATION, r.ZPATH, r.ZENCRYPTEDTITLE,
                    r.ZCUSTOMLABELFORSORTING, r.ZCUSTOMLABEL, r.ZEVICTIONDATE,
                    f.ZENCRYPTEDNAME AS folder
             FROM {table} r LEFT JOIN ZFOLDER f ON f.Z_PK = r.ZFOLDER ORDER BY r.Z_PK"
        );
        let directory = database
            .path()
            .rsplit_once('/')
            .map(|(directory, _)| directory)
            .unwrap_or_default();
        database.rows(run, &sql, |row| {
            let path = present(row.read("ZPATH"));
            let file = path.as_ref().map(|path| {
                if path.starts_with('/') {
                    device_path(path)
                } else {
                    format!("{directory}/{path}")
                }
            });
            // When a recording went to Recently Deleted.
            let removed = row.time("ZEVICTIONDATE", TimeConversion::MacAbsolute);
            run.record(&Recording {
                recorded: row.time("ZDATE", TimeConversion::MacAbsolute),
                title: ["ZENCRYPTEDTITLE", "ZCUSTOMLABELFORSORTING", "ZCUSTOMLABEL"]
                    .into_iter()
                    .find_map(|column| present(row.read(column))),
                duration: row.read("ZDURATION"),
                file: match file {
                    Some(file) => run.require_view()?.file(&file)?,
                    None => None,
                },
                folder: present(row.read("folder")),
                deleted: removed.is_some(),
                removed,
                path,
            })
            .source(database.row(table, row.read("id")))
            .emit()
        })?;
    }
    Ok(())
}
