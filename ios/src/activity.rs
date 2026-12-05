//! What the device notes about its own use: knowledgeC, a database of events
//! kept for about four weeks, and Biome, the logs that replace it since iOS 16.

use lovelycarve_plugin::{Result, Run, SourceRef, TimeConversion, Timestamp};

use crate::{protobuf::Message, segb, unreadable, Database, HOME};

/// An event of a stream, such as an app being in the foreground.
pub struct Event {
    pub start: Option<Timestamp>,
    pub end: Option<Timestamp>,
    /// The value of the event, as the stream has it: an app, an address, …
    pub text: Option<String>,
    /// … or a number, a state.
    pub number: Option<i64>,
    /// It happened on another device of the user's.
    pub remote: bool,
    pub source: SourceRef,
}

/// Hands the events of `stream` (`/app/inFocus`) to `read`, from knowledgeC and
/// from the log Biome keeps in its place.
pub fn events(run: &Run, stream: &str, mut read: impl FnMut(Event) -> Result<()>) -> Result<()> {
    if let Some(database) = knowledge(run)? {
        let sql = format!(
            "SELECT o.Z_PK AS id, o.ZSTARTDATE, o.ZENDDATE, o.ZVALUESTRING, o.ZVALUEINTEGER,
                    o.ZVALUEDOUBLE, s.ZDEVICEID
             FROM ZOBJECT o LEFT JOIN ZSOURCE s ON s.Z_PK = o.ZSOURCE
             WHERE o.ZSTREAMNAME = '{stream}' ORDER BY o.Z_PK"
        );
        database.rows(run, &sql, |row| {
            read(Event {
                start: row.time("ZSTARTDATE", TimeConversion::MacAbsolute),
                end: row.time("ZENDDATE", TimeConversion::MacAbsolute),
                text: row.read("ZVALUESTRING"),
                number: row
                    .read("ZVALUEINTEGER")
                    .or_else(|| row.read::<f64>("ZVALUEDOUBLE").map(|value| value as i64)),
                remote: row.read::<String>("ZDEVICEID").is_some(),
                source: database.row("ZOBJECT", row.read("id")),
            })
        })?;
    }
    let name = format!("_DKEvent.{}", stream.trim_matches('/').replace('/', "."));
    log(run, &name, |entry| {
        let value = entry.message.message(4);
        read(Event {
            start: entry.time(2),
            end: entry.time(3),
            text: value.and_then(|value| value.text(3)),
            number: value.and_then(|value| value.int(4)),
            remote: entry.remote,
            source: entry.source,
        })
    })
}

/// The database of events.
pub fn knowledge(run: &Run) -> Result<Option<Database>> {
    Database::open(
        run,
        &format!("{HOME}/Library/CoreDuet/Knowledge/knowledgeC.db"),
    )
}

/// An entry of a Biome log.
pub struct Logged<'a> {
    pub written: Option<Timestamp>,
    /// See [`segb::Entry::version`].
    pub version: u32,
    pub message: Message<'a>,
    /// It came from another device of the user's.
    pub remote: bool,
    pub source: SourceRef,
}

impl Logged<'_> {
    /// The time in field `number`.
    pub fn time(&self, number: u32) -> Option<Timestamp> {
        TimeConversion::MacAbsolute.read(self.message.float(number)?)
    }
}

/// Largest log file read; the system starts a new one far below.
const MAX_LOG: u64 = 256 * 1024 * 1024;

/// Hands the entries of the Biome stream `name` (`App.InFocus`) to `read`.
pub fn log(run: &Run, name: &str, read: impl FnMut(Logged<'_>) -> Result<()>) -> Result<()> {
    let places = [
        format!("{HOME}/Library/Biome/streams/*/{name}/local/*"),
        format!("{HOME}/Library/Biome/streams/*/{name}/remote/*/*"),
        format!("private/var/db/biome/streams/*/{name}/local/*"),
    ];
    logs(run, &places, read)
}

/// Hands the entries of the logs that match `patterns` to `read`.
pub fn logs(
    run: &Run,
    patterns: &[String],
    mut read: impl FnMut(Logged<'_>) -> Result<()>,
) -> Result<()> {
    let view = run.require_view()?;
    let patterns: Vec<&str> = patterns.iter().map(String::as_str).collect();
    for path in view.find(&patterns)? {
        let Some(file) = view.open(&path)? else {
            continue;
        };
        let bytes = match file.read_all(MAX_LOG) {
            Ok(bytes) => bytes,
            Err(error) => {
                unreadable(run, &path, error)?;
                continue;
            }
        };
        // Other files lie beside the logs.
        for entry in segb::entries(&bytes).unwrap_or_default() {
            read(Logged {
                message: Message(entry.data),
                remote: path.contains("/remote/"),
                source: file.source_at(entry.offset as u64, entry.data.len() as u64),
                written: entry.written,
                version: entry.version,
            })?;
        }
    }
    Ok(())
}
