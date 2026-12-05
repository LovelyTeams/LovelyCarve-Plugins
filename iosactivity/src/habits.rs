//! What the user set up and typed: shortcuts, alarms, recent addresses and words.

use std::collections::HashSet;

use lovelycarve_ios::{
    activity::log, present, property_list, unreadable, Database, Dictionary, HOME,
};
use lovelycarve_plugin::{Record, Result, Run, TimeConversion, Timestamp};

#[derive(Record)]
#[record(
    id = "ios.shortcut",
    label = "快捷指令",
    title = "{name}",
    icon = "icons/shortcut.svg",
    deleted = "deleted"
)]
pub struct Shortcut {
    #[field(label = "名称")]
    name: Option<String>,
    #[field(label = "创建时间", timeline = "created")]
    created: Option<Timestamp>,
    #[field(label = "修改时间", timeline = "modified")]
    modified: Option<Timestamp>,
    #[field(label = "上次运行", timeline = "run")]
    run: Option<Timestamp>,
    #[field(label = "运行次数")]
    runs: Option<i64>,
    #[field(label = "操作数")]
    actions: Option<i64>,
    #[field(label = "来源")]
    source: Option<String>,
    #[field(label = "已删除", hidden)]
    deleted: bool,
    #[field(label = "标识", key, hidden)]
    id: Option<String>,
}

#[derive(Record)]
#[record(
    id = "ios.shortcut_run",
    label = "快捷指令运行",
    title = "{name}",
    icon = "icons/shortcut_run.svg"
)]
pub struct ShortcutRun {
    #[field(label = "时间", timeline = "run", key)]
    time: Option<Timestamp>,
    #[field(label = "快捷指令", key)]
    name: Option<String>,
    #[field(label = "启动方式")]
    source: Option<String>,
}

pub fn shortcuts(run: &Run) -> Result<()> {
    let path = format!("{HOME}/Library/Shortcuts/Shortcuts.sqlite");
    let Some(database) = Database::open(run, &path)? else {
        return Ok(());
    };
    let sql = "SELECT Z_PK AS pk, ZNAME, ZCREATIONDATE, ZMODIFICATIONDATE, ZLASTRUNEVENTDATE, ZRUNEVENTSCOUNT,
                      ZACTIONCOUNT, ZSOURCE, ZTOMBSTONED, ZWORKFLOWID
               FROM ZSHORTCUT ORDER BY Z_PK";
    database.records(run, "ZSHORTCUT", sql, |row| {
        let time = |column| row.time(column, TimeConversion::MacAbsolute);
        Ok(Some(Shortcut {
            name: present(row.read("ZNAME")),
            created: time("ZCREATIONDATE"),
            modified: time("ZMODIFICATIONDATE"),
            run: time("ZLASTRUNEVENTDATE"),
            runs: row.read("ZRUNEVENTSCOUNT"),
            actions: row.read("ZACTIONCOUNT"),
            source: present(row.read("ZSOURCE")),
            deleted: row.read("ZTOMBSTONED").unwrap_or_default(),
            id: row.read("ZWORKFLOWID"),
        }))
    })?;
    if !database.has_table("ZSHORTCUTRUNEVENT")? {
        return Ok(());
    }
    let sql = "SELECT e.Z_PK AS pk, e.ZDATE, s.ZNAME, e.ZSOURCE FROM ZSHORTCUTRUNEVENT e
               LEFT JOIN ZSHORTCUT s ON s.Z_PK = e.ZSHORTCUT ORDER BY e.ZDATE, e.Z_PK";
    database.records(run, "ZSHORTCUTRUNEVENT", sql, |row| {
        Ok(Some(ShortcutRun {
            time: row.time("ZDATE", TimeConversion::MacAbsolute),
            name: present(row.read("ZNAME")),
            source: present(row.read("ZSOURCE")),
        }))
    })
}

#[derive(Record)]
#[record(
    id = "ios.alarm",
    label = "闹钟",
    title = "{clock} {title}",
    icon = "icons/alarm.svg"
)]
pub struct Alarm {
    #[field(label = "时刻", key)]
    clock: Option<String>,
    #[field(label = "标签", key)]
    title: Option<String>,
    #[field(label = "已开启")]
    enabled: Option<bool>,
    #[field(label = "上次响铃", timeline = "alarm")]
    fired: Option<Timestamp>,
    #[field(label = "关闭时间", timeline = "dismissed")]
    dismissed: Option<Timestamp>,
    #[field(label = "修改时间", timeline = "modified")]
    modified: Option<Timestamp>,
}

pub fn alarms(run: &Run) -> Result<()> {
    let path = format!("{HOME}/Library/Preferences/com.apple.mobiletimerd.plist");
    let Some(list) = property_list(run, &path)? else {
        return Ok(());
    };
    let preferences = Dictionary::of(list.value());
    let Some(alarms) = preferences.and_then(|preferences| preferences.dictionary("MTAlarms"))
    else {
        return Ok(());
    };
    for entry in alarms
        .dictionaries("MTAlarms")
        .chain(alarms.dictionaries("MTSleepAlarms"))
    {
        let Some(alarm) = entry.dictionary("$MTAlarm") else {
            continue;
        };
        let hour = alarm.int("MTAlarmHour");
        let clock = hour.zip(alarm.int("MTAlarmMinute"));
        let record = Alarm {
            clock: clock.map(|(hour, minute)| format!("{hour:02}:{minute:02}")),
            title: present(alarm.text("MTAlarmTitle")),
            enabled: alarm.flag("MTAlarmEnabled"),
            fired: alarm.time("MTAlarmFireDate"),
            dismissed: alarm.time("MTAlarmDismissDate"),
            modified: alarm.time("MTAlarmLastModifiedDate"),
        };
        run.record(&record).source(list.source().clone()).emit()?;
    }
    Ok(())
}

#[derive(Record)]
#[record(
    id = "ios.recent",
    label = "最近使用的地址",
    title = "{name} {address}",
    icon = "icons/recent.svg",
    group = "kind"
)]
pub struct Recent {
    #[field(label = "上次使用", timeline = "used")]
    time: Option<Timestamp>,
    #[field(label = "姓名")]
    name: Option<String>,
    #[field(label = "地址", key)]
    address: Option<String>,
    #[field(label = "类型")]
    kind: Option<String>,
    #[field(label = "使用次数")]
    count: Option<i64>,
    #[field(label = "来源")]
    source: Option<String>,
    #[field(label = "发件地址")]
    sender: Option<String>,
}

/// Addresses the system completes: mail, phone numbers and places.
pub fn recents(run: &Run) -> Result<()> {
    let Some(database) = Database::open(run, &format!("{HOME}/Library/Recents/Recents"))? else {
        return Ok(());
    };
    let sql = "SELECT r.ROWID AS pk, r.last_date, r.sending_address, r.original_source, r.count,
                      c.kind, c.address, c.display_name
               FROM recents r LEFT JOIN contacts c ON c.recent_id = r.ROWID ORDER BY r.ROWID, c.ROWID";
    database.records(run, "recents", sql, |row| {
        Ok(Some(Recent {
            time: lovelycarve_ios::unix_time(row, "last_date"),
            name: present(row.read("display_name")),
            address: present(row.read("address")),
            kind: present(row.read("kind")),
            count: row.read("count"),
            source: present(row.read("original_source")),
            sender: present(row.read("sending_address")),
        }))
    })
}

#[derive(Record)]
#[record(
    id = "ios.typed_word",
    label = "键盘学习的词",
    title = "{word}",
    icon = "icons/typed_word.svg",
    group = "language"
)]
pub struct Word {
    #[field(label = "词", key)]
    word: String,
    #[field(label = "语言", key)]
    language: String,
}

const MAX_LEXICON: u64 = 32 << 20;

/// Words the keyboard learnt from what was typed.
pub fn words(run: &Run) -> Result<()> {
    let view = run.require_view()?;
    let pattern = format!("{HOME}/Library/Keyboard/*-dynamic.lm/dynamic-lexicon.dat");
    for path in view.find(&[&pattern])? {
        let Some(file) = view.open(&path)? else {
            continue;
        };
        let bytes = match file.read_all(MAX_LEXICON) {
            Ok(bytes) => bytes,
            Err(error) => {
                unreadable(run, &path, error)?;
                continue;
            }
        };
        let directory = path.rsplit('/').nth(1).unwrap_or_default();
        let language = directory.trim_end_matches("-dynamic.lm").to_owned();
        for (offset, word) in texts(&bytes) {
            run.record(&Word {
                word: word.to_owned(),
                language: language.clone(),
            })
            .from(&file)
            .at(offset as u64, word.len() as u64)
            .emit()?;
        }
    }
    // The log counts a word again and again.
    let mut seen = HashSet::new();
    log(run, "Keyboard.TokenFrequency", |entry| {
        let word = present(entry.message.text_at(&[1, 1]));
        let language = entry.message.text(2).unwrap_or_default();
        match word.filter(|word| seen.insert((word.clone(), language.clone()))) {
            Some(word) => run
                .record(&Word { word, language })
                .source(entry.source)
                .emit(),
            None => Ok(()),
        }
    })
}

/// Texts of a lexicon with their offsets; the bytes between them are counts.
fn texts(bytes: &[u8]) -> impl Iterator<Item = (usize, &str)> {
    let mut start = 0;
    bytes.split(|byte| *byte < 0x20).filter_map(move |part| {
        let offset = start;
        start += part.len() + 1;
        let text = std::str::from_utf8(part).ok()?;
        let letters = text.chars().filter(|character| character.is_alphabetic());
        let word = letters.count() >= 2 && !text.starts_with("DynamicDictionary");
        word.then_some((offset, text))
    })
}

#[derive(Record)]
#[record(
    id = "ios.text_replacement",
    label = "文本替换",
    title = "{shortcut} {phrase}",
    icon = "icons/text_replacement.svg",
    deleted = "deleted"
)]
pub struct Replacement {
    #[field(label = "短语")]
    phrase: Option<String>,
    #[field(label = "输入码", key)]
    shortcut: Option<String>,
    #[field(label = "修改时间", timeline = "modified")]
    modified: Option<Timestamp>,
    #[field(label = "已删除", hidden)]
    deleted: bool,
}

pub fn replacements(run: &Run) -> Result<()> {
    let path = format!("{HOME}/Library/KeyboardServices/TextReplacements.db");
    let Some(database) = Database::open(run, &path)? else {
        return Ok(());
    };
    let sql = "SELECT Z_PK AS pk, ZPHRASE, ZSHORTCUT, ZTIMESTAMP, ZWASDELETED
               FROM ZTEXTREPLACEMENTENTRY ORDER BY Z_PK";
    database.records(run, "ZTEXTREPLACEMENTENTRY", sql, |row| {
        Ok(Some(Replacement {
            phrase: present(row.read("ZPHRASE")),
            shortcut: present(row.read("ZSHORTCUT")),
            modified: row.time("ZTIMESTAMP", TimeConversion::MacAbsolute),
            deleted: row.read("ZWASDELETED").unwrap_or_default(),
        }))
    })
}

#[derive(Record)]
#[record(
    id = "ios.app_search",
    label = "系统搜索",
    title = "{text}",
    icon = "icons/app_search.svg",
    group = "place"
)]
pub struct Search {
    #[field(label = "搜索内容", key)]
    text: String,
    #[field(
        label = "位置",
        key,
        kind = "enum",
        choices = "spotlight=聚焦搜索,photos=照片,music=音乐,settings=设置"
    )]
    place: &'static str,
    #[field(label = "时间", timeline = "searched")]
    time: Option<Timestamp>,
    #[field(label = "打开的内容")]
    opened: Option<String>,
}

pub fn searches(run: &Run) -> Result<()> {
    let caches = format!("{HOME}/Library/Caches");
    let patterns = [
        format!("{caches}/*/EngagedCompletions/Cache.db"),
        format!("{caches}/*/*/EngagedCompletions/Cache.db"),
    ];
    for database in Database::open_all(run, &patterns)? {
        let sql = "SELECT rowid AS pk, engagement_date, input, completion
                   FROM completion_cache_engagement ORDER BY rowid";
        database.records(run, "completion_cache_engagement", sql, |row| {
            let completion: Option<String> = present(row.read("completion"));
            let text = present(row.read("input")).or_else(|| completion.clone());
            Ok(text.map(|text| Search {
                text,
                place: "spotlight",
                time: row.time("engagement_date", TimeConversion::MacAbsolute),
                opened: completion,
            }))
        })?;
    }
    let lists = [
        (
            "photos",
            format!("{HOME}/Media/PhotoData/Caches/search/RecentSearches.plist"),
        ),
        (
            "music",
            format!("{HOME}/Library/Preferences/com.apple.Music.plist"),
        ),
    ];
    for (place, path) in lists {
        let Some(list) = property_list(run, &path)? else {
            continue;
        };
        // Photos keeps a list of searches, Music one of words among its settings.
        let words = Dictionary::of(list.value()).and_then(|list| list.get("recentSearchTerms"));
        let entries = words.unwrap_or(list.value()).as_array();
        for entry in entries.into_iter().flatten() {
            let text = match Dictionary::of(entry) {
                Some(entry) => entry.text("SearchText"),
                None => entry.as_str().map(str::to_owned),
            };
            let Some(text) = present(text) else {
                continue;
            };
            let search = Search {
                text,
                place,
                time: None,
                opened: None,
            };
            run.record(&search).source(list.source().clone()).emit()?;
        }
    }
    for (place, name, field) in [
        ("settings", "SystemSettings.SearchTerms", 1),
        ("photos", "AeroML.Insights.PhotosSearchInsights", 9),
    ] {
        log(run, name, |entry| {
            match present(entry.message.text(field)) {
                Some(text) => {
                    let search = Search {
                        text,
                        place,
                        time: entry.written,
                        opened: None,
                    };
                    run.record(&search).source(entry.source).emit()
                }
                None => Ok(()),
            }
        })?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::texts;

    #[test]
    fn words_stand_between_bytes_that_are_no_text() {
        let lexicon = "DynamicDictionary-9\0\u{1}hello\0\0\u{3}微信\0\u{7f}a\0".as_bytes();
        let words: Vec<_> = texts(lexicon).collect();
        assert_eq!(words, [(21, "hello"), (29, "微信")]);
        assert_eq!(&lexicon[21..26], b"hello");
    }
}
