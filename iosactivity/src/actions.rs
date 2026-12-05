//! What the user did: in apps, as they tell the system, and with the system itself.

use std::collections::HashMap;

use lovelycarve_ios::{
    activity::{knowledge, log, logs},
    decoded, joined, json, present,
    protobuf::Message,
    Database, Dictionary, HOME,
};
use lovelycarve_plugin::{
    FileLocation, Record, Result, Run, SourceRef, TimeConversion, Timestamp, Value,
};

#[derive(Default, Record)]
#[record(
    id = "ios.intent",
    label = "应用意图",
    title = "{action} {text}",
    icon = "icons/intent.svg",
    group = "app"
)]
pub struct Intent {
    #[field(label = "时间", timeline = "used", key)]
    time: Option<Timestamp>,
    #[field(label = "应用", key)]
    app: Option<String>,
    #[field(label = "操作", key)]
    action: Option<String>,
    #[field(label = "内容", key)]
    text: Option<String>,
    #[field(label = "方向", kind = "enum", choices = "incoming=收到,outgoing=发出")]
    direction: Option<&'static str>,
    #[field(label = "经由 Siri")]
    siri: Option<bool>,
    #[field(label = "来自其他设备")]
    remote: bool,
    #[field(label = "会话标识", hidden)]
    chat: Option<String>,
}

impl Intent {
    /// Adds what the archived interaction in `bytes` says.
    fn interaction(mut self, bytes: &[u8]) -> Self {
        let archive = decoded(bytes);
        let Some(interaction) = archive.as_ref().and_then(Dictionary::of) else {
            return self;
        };
        let start = interaction
            .dictionary("dateInterval")
            .and_then(|interval| interval.time("NS.startDate"));
        self.time = start.or(self.time);
        self.direction = match interaction.int("direction") {
            Some(1) => Some("outgoing"),
            Some(2) => Some("incoming"),
            _ => None,
        };
        self.siri = interaction.flag("_donatedBySiri");
        self.chat = interaction.text("groupIdentifier");
        // Every kind of intent has a message of its own, which names people,
        // numbers and contents.
        let intent = interaction.dictionary("intent");
        let intent = intent.and_then(|intent| intent.dictionary("backingStore"));
        let intent = intent.and_then(|intent| intent.get("bytes")?.as_slice());
        self.text = intent.and_then(|intent| self.details(Message(intent)));
        self
    }

    /// The texts of `message` that say more than the intent does.
    fn details(&self, message: Message<'_>) -> Option<String> {
        let mut texts = message.texts();
        let mut seen = std::collections::HashSet::new();
        texts.retain(|text| Some(text) != self.app.as_ref() && seen.insert(text.clone()));
        joined(texts.into_iter().map(Some), "\n")
    }
}

pub fn intents(run: &Run) -> Result<()> {
    if let Some(database) = knowledge(run)? {
        let key = "m.Z_DKINTENTMETADATAKEY__";
        let sql = format!(
            "SELECT o.Z_PK AS pk, o.ZSTARTDATE AS time, o.ZVALUESTRING AS app,
                    coalesce({key}INTENTCLASS, {key}INTENTVERB) AS action,
                    {key}SERIALIZEDINTERACTION AS interaction
             FROM ZOBJECT o LEFT JOIN ZSTRUCTUREDMETADATA m ON m.Z_PK = o.ZSTRUCTUREDMETADATA
             WHERE o.ZSTREAMNAME = '/app/intents' ORDER BY o.Z_PK"
        );
        database.records(run, "ZOBJECT", &sql, |row| {
            let intent = Intent {
                time: row.time("time", TimeConversion::MacAbsolute),
                app: present(row.read("app")),
                action: present(row.read("action")),
                ..Intent::default()
            };
            let interaction: Vec<u8> = row.read("interaction").unwrap_or_default();
            Ok(Some(intent.interaction(&interaction)))
        })?;
    }
    for name in ["App.Intent", "AppIntent"] {
        log(run, name, |entry| {
            let text = |field| present(entry.message.text(field));
            let intent = Intent {
                time: entry.written.clone(),
                app: text(2),
                action: text(4).or_else(|| text(5)),
                ..Intent::default()
            };
            let interaction = entry.message.bytes(8).unwrap_or_default();
            run.record(&intent.interaction(interaction))
                .source(entry.source)
                .emit()
        })?;
    }
    log(run, "App.Intents.Transcript", |entry| {
        let resolved = entry.message.message(6).or(entry.message.message(5));
        let mut intent = Intent {
            time: entry
                .message
                .float(4)
                .and_then(|time| TimeConversion::Unix.read(time))
                .or_else(|| entry.written.clone()),
            app: present(entry.message.text(1)),
            action: resolved.and_then(|action| present(action.text(1))),
            siri: entry.message.int(2).map(|source| source == 3),
            ..Intent::default()
        };
        // The parameters.
        let parameters = resolved.into_iter().flat_map(|action| action.messages(7));
        let parameters = parameters.map(|parameter| intent.details(parameter));
        intent.text = joined(parameters, "\n");
        run.record(&intent).source(entry.source).emit()
    })?;
    for name in [
        "MessageHistory",
        "CallHistory",
        "AudioHistory",
        "InteractionHistory",
        "AssistantSuggestions",
    ] {
        log(run, &format!("Siri.Remembers.{name}"), |entry| {
            let Some(interaction) = entry.message.message(1) else {
                return Ok(());
            };
            let parameters = entry.message.messages(2).map(parameter);
            let intent = Intent {
                time: interaction
                    .float(8)
                    .and_then(|time| TimeConversion::Unix.read(time))
                    .or_else(|| entry.written.clone()),
                app: present(interaction.text(4)),
                action: present(interaction.text(2)),
                text: joined(parameters, "\n"),
                direction: match interaction.int(6) {
                    Some(1) => Some("incoming"),
                    Some(2) => Some("outgoing"),
                    _ => None,
                },
                siri: interaction.int(7).map(|siri| siri != 0),
                remote: entry.remote,
                chat: present(interaction.text(12)),
            };
            run.record(&intent).source(entry.source).emit()
        })?;
    }
    Ok(())
}

/// A parameter of an intent: its name and the things in it, which have a value and
/// JSON that describes them.
fn parameter(parameter: Message<'_>) -> Option<String> {
    let things = parameter.messages(2).map(|thing| {
        let described = thing.bytes(4).and_then(json);
        let described = described.as_ref().and_then(Dictionary::of);
        let text = |key| described.and_then(|described| present(described.text(key)));
        let name = ["name", "title", "mediaName"].into_iter().find_map(text);
        joined([name, text("artist"), thing.text(1)], " ")
    });
    let things = joined(things, ", ")?;
    joined([parameter.text(1), Some(things)], ": ")
}

#[derive(Default, Record)]
#[record(
    id = "ios.action",
    label = "操作记录",
    title = "{kind} {text}",
    icon = "icons/action.svg",
    group = "kind"
)]
pub struct Action {
    #[field(label = "时间", timeline = "used", key)]
    time: Option<Timestamp>,
    #[field(
        label = "操作",
        key,
        kind = "enum",
        choices = "screenshot=截屏,typing=输入文字,read=阅读信息,conversation=打开会话,share=共享,photo_deleted=删除照片,photo_shared=分享照片,location=位置共享,payment=钱包交易,emergency=紧急呼叫,biometry=生物识别解锁,passcode=密码验证,refused=验证未通过,alarm_rang=闹钟响铃,alarm_stopped=关闭闹钟,alarm_snoozed=闹钟稍后提醒,alarm_created=创建闹钟,alarm_changed=更改闹钟,alarm_deleted=删除闹钟"
    )]
    kind: &'static str,
    #[field(label = "应用")]
    app: Option<String>,
    #[field(label = "内容", key)]
    text: Option<String>,
    #[field(label = "文件")]
    file: Option<FileLocation>,
    #[field(label = "来自其他设备")]
    remote: bool,
}

/// Streams that note one kind of action, with the fields of the app and of what it
/// was about.
const ACTIONS: [(&str, &str, u32, &[u32]); 9] = [
    ("Screenshots.Screenshot", "screenshot", 0, &[]),
    ("Text.InputSession", "typing", 3, &[]),
    ("TextInputSession", "typing", 3, &[]),
    ("Messages.Read", "read", 0, &[1]),
    ("ReadMessage", "read", 0, &[1]),
    (
        "MLSE.ShareSheet.ConversationUserInteraction",
        "conversation",
        1,
        &[2],
    ),
    ("FindMy.LocationChange", "location", 0, &[6, 1]),
    ("Wallet.Transaction", "payment", 0, &[2]),
    ("CommCenter.Call.EmergencyVoiceCall", "emergency", 0, &[1]),
];

pub fn actions(run: &Run) -> Result<()> {
    for (name, kind, app, texts) in ACTIONS {
        log(run, name, |entry| {
            let text = |field: &u32| present(entry.message.text(*field));
            let action = Action {
                time: entry.written.clone(),
                kind,
                app: text(&app),
                text: joined(texts.iter().map(text), " "),
                remote: entry.remote,
                ..Action::default()
            };
            run.record(&action).source(entry.source).emit()
        })?;
    }
    log(run, "ShareSheet.Feedback", |entry| {
        // Other numbers tell that nothing was shared.
        if !matches!(entry.message.int(20), Some(1 | 2)) {
            return Ok(());
        }
        let shared = entry.message.bytes(4).and_then(decoded);
        let shared = shared.as_ref().and_then(Value::as_array);
        let shared = shared.into_iter().flatten().filter_map(Dictionary::of);
        let shared = shared.map(|item| {
            let address = present(item.text("contentURL"));
            address.or_else(|| present(item.text("photoLocalIdentifier")))
        });
        let text = |field| present(entry.message.text(field));
        let target = text(2).or_else(|| text(16));
        let action = Action {
            time: entry.written.clone(),
            kind: "share",
            app: text(15),
            text: joined([target].into_iter().chain(shared), "\n"),
            ..Action::default()
        };
        run.record(&action).source(entry.source).emit()
    })?;
    photos(run)?;
    for name in ["Clock.Alarm", "Alarm"] {
        log(run, name, |entry| {
            let kinds = [
                "alarm_rang",
                "alarm_stopped",
                "alarm_snoozed",
                "alarm_created",
                "alarm_changed",
                "alarm_deleted",
            ];
            // Later versions start at 1.
            let event = entry.message.int(2).unwrap_or_default();
            let event = usize::try_from(event - i64::from(entry.version >= 2));
            let Some(kind) = event.ok().and_then(|event| kinds.get(event)) else {
                return Ok(());
            };
            let action = Action {
                time: entry.written.clone(),
                kind,
                ..Action::default()
            };
            run.record(&action).source(entry.source).emit()
        })?;
    }
    log(
        run,
        "LocalAuthentication.Interactive.Evaluations",
        |entry| {
            // Each way to authenticate: whether it was tried, and whether it worked.
            let [biometry, passcode] = [3, 4].map(|way| entry.message.message(way));
            let told = |way: Option<Message<'_>>, field| way?.int(field).filter(|it| *it != 0);
            let kind = match (told(biometry, 3), told(passcode, 3)) {
                (Some(_), _) => "biometry",
                (None, Some(_)) => "passcode",
                (None, None) if told(biometry, 2).or(told(passcode, 2)).is_some() => "refused",
                (None, None) => return Ok(()),
            };
            let action = Action {
                time: entry.written.clone(),
                kind,
                ..Action::default()
            };
            run.record(&action).source(entry.source).emit()
        },
    )
}

#[derive(Record)]
#[record(
    id = "ios.resource_access",
    label = "隐私访问记录",
    title = "{app} {resource}",
    icon = "icons/resource_access.svg",
    group = "app"
)]
pub struct Access {
    #[field(label = "开始时间", timeline = "used", key)]
    start: Option<Timestamp>,
    #[field(label = "结束时间")]
    end: Option<Timestamp>,
    #[field(label = "应用", key)]
    app: Option<String>,
    #[field(label = "访问内容", key)]
    resource: Option<String>,
}

/// What the privacy report of the system lists: apps that used the camera, the
/// microphone, the location, …
pub fn accesses(run: &Run) -> Result<()> {
    let streams = format!("{HOME}/Library/PrivacyAccounting/Biome");
    let pattern = format!("{streams}/com.apple.privacy.accounting.stream*/local/*");
    let mut found: Vec<(Access, SourceRef)> = Vec::new();
    let mut begun: HashMap<Vec<u8>, usize> = HashMap::new();
    logs(run, &[pattern], |entry| {
        let Some(event) = entry.message.message(1) else {
            return Ok(());
        };
        // The end of an access repeats the identifier of its start.
        let id = event.bytes(2).unwrap_or_default().to_vec();
        if let Some(index) = begun.get(&id).filter(|_| !id.is_empty()) {
            found[*index].0.end = entry.written;
            return Ok(());
        }
        begun.insert(id, found.len());
        let resource = entry.message.text(2);
        let access = Access {
            start: entry.written,
            end: None,
            app: event.message(1).and_then(|client| present(client.text(2))),
            resource: resource.or_else(|| Some(entry.message.int(2)?.to_string())),
        };
        found.push((access, entry.source));
        Ok(())
    })?;
    for (access, source) in found {
        run.record(&access).source(source).emit()?;
    }
    Ok(())
}

/// Photos that were deleted or shared, with the files of those still there.
fn photos(run: &Run) -> Result<()> {
    let view = run.require_view()?;
    let mut files: Option<HashMap<String, String>> = None;
    for (name, kind) in [
        ("Photos.Delete", "photo_deleted"),
        ("Photos.Share", "photo_shared"),
    ] {
        log(run, name, |entry| {
            if files.is_none() {
                files = Some(library(run)?);
            }
            let photo = entry.message.text(1).unwrap_or_default();
            let path = files.as_ref().and_then(|files| files.get(&photo));
            let file = match path {
                Some(path) => view.file(&format!("{HOME}/Media/{path}"))?,
                None => None,
            };
            let name = path.and_then(|path| path.rsplit('/').next());
            let action = Action {
                time: entry.written.clone(),
                kind,
                text: present(Some(name.map_or(photo, str::to_owned))),
                file,
                ..Action::default()
            };
            run.record(&action).source(entry.source).emit()
        })?;
    }
    Ok(())
}

/// The files of the photo library by the identifiers of the photos.
fn library(run: &Run) -> Result<HashMap<String, String>> {
    let mut files = HashMap::new();
    let path = format!("{HOME}/Media/PhotoData/Photos.sqlite");
    if let Some(database) = Database::open(run, &path)? {
        let sql = "SELECT ZUUID, ZDIRECTORY || '/' || ZFILENAME AS file FROM ZASSET";
        database.rows(run, sql, |row| {
            files.extend(row.read::<String>("ZUUID").zip(row.read("file")));
            Ok(())
        })?;
    }
    Ok(files)
}
