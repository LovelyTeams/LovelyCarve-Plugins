//! Host services: the parsers behind LovelyCarve's native file views,
//! offered to analyzers, so a plugin carries no database engine or parsing
//! library of its own and evidence bytes never land in temporary files.
//! Declare each service the plugin calls ([`crate::Plugin::uses`]):
//!
//! ```ignore
//! fn software(run: &Run) -> Result<()> {
//!     let view = run.require_view()?;
//!     if let Some(db) = view.sqlite("var/lib/rpm/rpmdb.sqlite")? {
//!         for row in db.query("SELECT blob FROM Packages", ())? {
//!             let blob: Vec<u8> = row?.get(0)?;
//!             // …
//!         }
//!     }
//!     Ok(())
//! }
//! ```
//!
//! | Service | Opens | Offers |
//! | --- | --- | --- |
//! | `sqlite@1` | [`View::sqlite`], [`FileRef::sqlite`] | read-only queries, deleted rows; the `-wal` comes along |
//! | `text@1` | [`View::text`], [`FileRef::text`] | lines decoded from a detected encoding (GBK, Big5, UTF-16, …) |
//! | `plist@1` | [`View::plist`], [`FileRef::plist`] | the parsed XML or binary property list |
//! | `registry@1` | [`View::registry`], [`FileRef::registry`] | keys and typed values of a hive |
//!
//! Every opened file joins the run's inputs; bytes read from bad sectors
//! are counted in the run's audit. Handles end with the run.

use std::{collections::VecDeque, sync::Arc};

use rmpv::Value;

use crate::{
    descriptor::TimeConversion, file::FileRef, host::LogLevel, record::SourceRef, view::View,
    Context, Error, Result, Timestamp,
};

pub mod wire;
use wire::{
    method, DeletedRow, DeletedRows, PlistDocument, PlistRead, RegistryKey, RegistryKeyRequest,
    RegistryOpen, RegistryOpened, ServiceFile, ServiceHandle, SqliteDeleted, SqliteKey, SqliteOpen,
    SqliteOpened, SqliteQuery, SqliteRows, TextLine, TextLinePage, TextLines, TextOpen, TextOpened,
    MAX_QUERY_ROWS, MAX_TEXT_LINES,
};

fn in_view(view: &View, path: &str) -> ServiceFile {
    ServiceFile {
        view_id: Some(view.id().to_owned()),
        path: Some(path.to_owned()),
        file_id: None,
    }
}

fn of_file(file: &FileRef) -> ServiceFile {
    ServiceFile {
        view_id: None,
        path: None,
        file_id: Some(file.id().to_owned()),
    }
}

fn close(context: &Context, method: &str, handle: &str) {
    let closed: Result<Value> = context.call_typed(
        method,
        &ServiceHandle {
            handle: handle.to_owned(),
        },
    );
    if let Err(error) = closed {
        context.log(
            LogLevel::Debug,
            &format!("{method} {handle}: {}", error.message),
        );
    }
}

// ── sqlite@1 ───────────────────────────────────────────────────────────────

/// A database the host opened read-only (`sqlite@1`).
pub struct Sqlite {
    context: Context,
    opened: SqliteOpened,
}

impl View {
    /// Opens the database at `path`; `None` when there is no such file.
    pub fn sqlite(&self, path: &str) -> Result<Option<Sqlite>> {
        self.sqlite_with_key(path, None)
    }

    /// [`View::sqlite`] for a SQLCipher database (a key an upstream
    /// analyzer recovered).
    pub fn sqlite_with_key(&self, path: &str, key: Option<SqliteKey>) -> Result<Option<Sqlite>> {
        open_sqlite(self.context(), in_view(self, path), key)
    }

    /// Decodes the text file at `path`; `None` when there is no such file.
    pub fn text(&self, path: &str) -> Result<Option<TextReader>> {
        open_text(self.context(), in_view(self, path), None)
    }

    /// Parses the property list at `path`; `None` when there is no such
    /// file.
    pub fn plist(&self, path: &str) -> Result<Option<Plist>> {
        read_plist(self.context(), in_view(self, path))
    }

    /// Opens the registry hive at `path`; `None` when there is no such
    /// file.
    pub fn registry(&self, path: &str) -> Result<Option<Registry>> {
        open_registry(self.context(), in_view(self, path))
    }
}

impl FileRef {
    pub fn sqlite(&self) -> Result<Sqlite> {
        self.sqlite_with_key(None)
    }

    pub fn sqlite_with_key(&self, key: Option<SqliteKey>) -> Result<Sqlite> {
        open_sqlite(self.context(), of_file(self), key)?
            .ok_or_else(|| Error::not_found(self.name()))
    }

    /// Decodes the file as text; `encoding` (a WHATWG label such as `gbk`)
    /// overrides the detected encoding.
    pub fn text(&self, encoding: Option<&str>) -> Result<TextReader> {
        open_text(self.context(), of_file(self), encoding)?
            .ok_or_else(|| Error::not_found(self.name()))
    }

    pub fn plist(&self) -> Result<Plist> {
        read_plist(self.context(), of_file(self))?.ok_or_else(|| Error::not_found(self.name()))
    }

    pub fn registry(&self) -> Result<Registry> {
        open_registry(self.context(), of_file(self))?.ok_or_else(|| Error::not_found(self.name()))
    }
}

fn open_sqlite(
    context: &Context,
    file: ServiceFile,
    key: Option<SqliteKey>,
) -> Result<Option<Sqlite>> {
    let opened: Option<SqliteOpened> =
        context.call_typed(method::SQLITE_OPEN, &SqliteOpen { file, key })?;
    Ok(opened.map(|opened| Sqlite {
        context: context.clone(),
        opened,
    }))
}

impl Sqlite {
    /// The database file, as a record source.
    pub fn source(&self) -> &SourceRef {
        &self.opened.source
    }

    /// The database was decrypted with the key given.
    pub fn encrypted(&self) -> bool {
        self.opened.encrypted
    }

    /// Its `-wal` was read with it.
    pub fn with_wal(&self) -> bool {
        self.opened.wal
    }

    /// Runs a read-only statement; rows arrive page by page. A statement
    /// that writes is refused.
    pub fn query(&self, sql: &str, params: impl Params) -> Result<SqliteRowIter<'_>> {
        Ok(SqliteRowIter {
            database: self,
            sql: sql.to_owned(),
            params: params.into_values(),
            offset: 0,
            columns: Arc::new(Vec::new()),
            page: VecDeque::new(),
            more: true,
        })
    }

    /// The columns of table or view `table`; none when there is no such table.
    /// A database of another version of the app may lack some.
    pub fn columns(&self, table: &str) -> Result<Vec<String>> {
        self.query("SELECT name FROM pragma_table_info(?)", (table,))?
            .map(|row| row?.get(0))
            .collect()
    }

    /// Rows recovered from free space, the WAL or the rollback journal;
    /// only those tied to `table` when given.
    pub fn deleted(&self, table: Option<&str>) -> Result<Vec<DeletedRow>> {
        let rows: DeletedRows = self.context.call_typed(
            method::SQLITE_DELETED,
            &SqliteDeleted {
                handle: self.opened.handle.clone(),
                table: table.map(str::to_owned),
            },
        )?;
        Ok(rows.rows)
    }
}

impl Drop for Sqlite {
    fn drop(&mut self) {
        close(&self.context, method::SQLITE_CLOSE, &self.opened.handle);
    }
}

/// Statement parameters: `()`, a slice of values, or a tuple of up to four
/// values.
pub trait Params {
    fn into_values(self) -> Vec<Value>;
}

impl Params for () {
    fn into_values(self) -> Vec<Value> {
        Vec::new()
    }
}

impl Params for &[Value] {
    fn into_values(self) -> Vec<Value> {
        self.to_vec()
    }
}

impl Params for Vec<Value> {
    fn into_values(self) -> Vec<Value> {
        self
    }
}

macro_rules! tuple_params {
    ($($name:ident),+) => {
        impl<$($name: Into<Value>),+> Params for ($($name,)+) {
            #[allow(non_snake_case)]
            fn into_values(self) -> Vec<Value> {
                let ($($name,)+) = self;
                vec![$($name.into()),+]
            }
        }
    };
}

tuple_params!(A);
tuple_params!(A, B);
tuple_params!(A, B, C);
tuple_params!(A, B, C, D);

/// The rows of a query ([`Sqlite::query`]).
pub struct SqliteRowIter<'a> {
    database: &'a Sqlite,
    sql: String,
    params: Vec<Value>,
    offset: u64,
    columns: Arc<Vec<String>>,
    page: VecDeque<Vec<Value>>,
    more: bool,
}

impl SqliteRowIter<'_> {
    fn fetch(&mut self) -> Result<()> {
        let rows: SqliteRows = self.database.context.call_typed(
            method::SQLITE_QUERY,
            &SqliteQuery {
                handle: self.database.opened.handle.clone(),
                sql: self.sql.clone(),
                params: self.params.clone(),
                offset: self.offset,
                limit: MAX_QUERY_ROWS,
            },
        )?;
        self.offset += rows.rows.len() as u64;
        self.more = rows.more && !rows.rows.is_empty();
        self.columns = Arc::new(rows.columns);
        self.page.extend(rows.rows);
        Ok(())
    }
}

impl Iterator for SqliteRowIter<'_> {
    type Item = Result<SqliteRow>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.page.is_empty() && self.more {
            if let Err(error) = self.fetch() {
                self.more = false;
                return Some(Err(error));
            }
        }
        let values = self.page.pop_front()?;
        Some(Ok(SqliteRow {
            columns: Arc::clone(&self.columns),
            values,
        }))
    }
}

/// One row of a query.
#[derive(Clone, Debug)]
pub struct SqliteRow {
    columns: Arc<Vec<String>>,
    values: Vec<Value>,
}

impl SqliteRow {
    /// Column `index`, converted.
    pub fn get<T: FromSqlValue>(&self, index: usize) -> Result<T> {
        let value = self
            .values
            .get(index)
            .ok_or_else(|| Error::invalid_params(format!("the row has no column {index}")))?;
        T::from_sql_value(value)
    }

    /// The column named `name`, converted.
    pub fn get_named<T: FromSqlValue>(&self, name: &str) -> Result<T> {
        let index = self
            .columns
            .iter()
            .position(|column| column == name)
            .ok_or_else(|| Error::invalid_params(format!("the row has no column {name}")))?;
        self.get(index)
    }

    /// The column named `name`, as far as it can be read as `T`: `None` when the
    /// statement has no such column, for NULL and for values of other types.
    pub fn read<T: FromSqlValue>(&self, name: &str) -> Option<T> {
        let index = self.columns.iter().position(|column| column == name)?;
        let value = self.values.get(index).filter(|value| !value.is_nil())?;
        T::from_sql_value(value).ok()
    }

    /// The time the number in column `name` counts to.
    pub fn time(&self, name: &str, conversion: TimeConversion) -> Option<Timestamp> {
        match self.read::<i64>(name) {
            Some(number) => conversion.read(number),
            None => conversion.read(self.read::<f64>(name)?),
        }
    }

    pub fn values(&self) -> &[Value] {
        &self.values
    }

    pub fn columns(&self) -> &[String] {
        &self.columns
    }
}

/// A Rust type a SQLite value converts to. SQLite columns hold values of any
/// type, so numbers read as text and text that is a number reads as one.
pub trait FromSqlValue: Sized {
    fn from_sql_value(value: &Value) -> Result<Self>;
}

fn mismatch(expected: &str, value: &Value) -> Error {
    Error::invalid_params(format!("expected {expected}, found {value}"))
}

impl FromSqlValue for i64 {
    fn from_sql_value(value: &Value) -> Result<Self> {
        value
            .as_i64()
            .or_else(|| value.as_str()?.trim().parse().ok())
            .ok_or_else(|| mismatch("an integer", value))
    }
}

impl FromSqlValue for u64 {
    fn from_sql_value(value: &Value) -> Result<Self> {
        value
            .as_u64()
            .ok_or_else(|| mismatch("a non-negative integer", value))
    }
}

impl FromSqlValue for f64 {
    fn from_sql_value(value: &Value) -> Result<Self> {
        value
            .as_f64()
            .or_else(|| value.as_i64().map(|number| number as f64))
            .or_else(|| value.as_str()?.trim().parse().ok())
            .ok_or_else(|| mismatch("a number", value))
    }
}

impl FromSqlValue for bool {
    fn from_sql_value(value: &Value) -> Result<Self> {
        value
            .as_i64()
            .map(|number| number != 0)
            .ok_or_else(|| mismatch("an integer", value))
    }
}

impl FromSqlValue for String {
    fn from_sql_value(value: &Value) -> Result<Self> {
        match value {
            Value::String(text) => Ok(text.as_str().unwrap_or_default().to_owned()),
            Value::Binary(bytes) => Ok(String::from_utf8_lossy(bytes).into_owned()),
            Value::Integer(number) => Ok(number.to_string()),
            Value::F64(number) => Ok(number.to_string()),
            _ => Err(mismatch("text", value)),
        }
    }
}

impl FromSqlValue for Vec<u8> {
    fn from_sql_value(value: &Value) -> Result<Self> {
        match value {
            Value::Binary(bytes) => Ok(bytes.clone()),
            Value::String(text) => Ok(text.as_bytes().to_vec()),
            _ => Err(mismatch("a blob", value)),
        }
    }
}

impl FromSqlValue for Value {
    fn from_sql_value(value: &Value) -> Result<Self> {
        Ok(value.clone())
    }
}

impl<T: FromSqlValue> FromSqlValue for Option<T> {
    fn from_sql_value(value: &Value) -> Result<Self> {
        if value.is_nil() {
            Ok(None)
        } else {
            T::from_sql_value(value).map(Some)
        }
    }
}

// ── text@1 ─────────────────────────────────────────────────────────────────

/// A text file decoded by the host (`text@1`).
pub struct TextReader {
    context: Context,
    opened: TextOpened,
    done: bool,
    had_errors: bool,
}

fn open_text(
    context: &Context,
    file: ServiceFile,
    encoding: Option<&str>,
) -> Result<Option<TextReader>> {
    let opened: Option<TextOpened> = context.call_typed(
        method::TEXT_OPEN,
        &TextOpen {
            file,
            encoding: encoding.map(str::to_owned),
        },
    )?;
    Ok(opened.map(|opened| TextReader {
        context: context.clone(),
        opened,
        done: false,
        had_errors: false,
    }))
}

impl TextReader {
    /// The WHATWG name of the encoding (`UTF-8`, `GBK`, `UTF-16LE`, …).
    pub fn encoding(&self) -> &str {
        &self.opened.encoding
    }

    /// A byte order mark declared the encoding.
    pub fn from_bom(&self) -> bool {
        self.opened.from_bom
    }

    pub fn source(&self) -> &SourceRef {
        &self.opened.source
    }

    /// Bytes the encoding cannot map were replaced so far.
    pub fn had_errors(&self) -> bool {
        self.had_errors
    }

    /// The file's lines in order, with numbers and byte offsets.
    pub fn lines(&mut self) -> TextLineIter<'_> {
        TextLineIter {
            reader: self,
            page: VecDeque::new(),
        }
    }
}

impl Drop for TextReader {
    fn drop(&mut self) {
        close(&self.context, method::TEXT_CLOSE, &self.opened.handle);
    }
}

/// The lines of a text ([`TextReader::lines`]).
pub struct TextLineIter<'a> {
    reader: &'a mut TextReader,
    page: VecDeque<TextLine>,
}

impl Iterator for TextLineIter<'_> {
    type Item = Result<TextLine>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.page.is_empty() && !self.reader.done {
            let page: Result<TextLinePage> = self.reader.context.call_typed(
                method::TEXT_LINES,
                &TextLines {
                    handle: self.reader.opened.handle.clone(),
                    limit: MAX_TEXT_LINES,
                },
            );
            match page {
                Ok(page) => {
                    self.reader.done = page.done || page.lines.is_empty();
                    self.reader.had_errors |= page.had_errors;
                    self.page.extend(page.lines);
                }
                Err(error) => {
                    self.reader.done = true;
                    return Some(Err(error));
                }
            }
        }
        self.page.pop_front().map(Ok)
    }
}

// ── plist@1 ────────────────────────────────────────────────────────────────

/// A parsed property list (`plist@1`).
#[derive(Clone, Debug)]
pub struct Plist {
    document: PlistDocument,
}

fn read_plist(context: &Context, file: ServiceFile) -> Result<Option<Plist>> {
    let document: Option<PlistDocument> =
        context.call_typed(method::PLIST_READ, &PlistRead { file })?;
    Ok(document.map(|document| Plist { document }))
}

impl Plist {
    /// The root value: dictionaries are maps, dates RFC 3339 text, data
    /// binaries.
    pub fn value(&self) -> &Value {
        &self.document.value
    }

    /// The values of an `NSKeyedArchiver` archive ([`crate::plist::unarchive`]);
    /// `None` for another property list.
    pub fn unarchive(&self) -> Option<Value> {
        crate::plist::unarchive(&self.document.value)
    }

    /// The value at `keys` below the root dictionary.
    pub fn get(&self, keys: &[&str]) -> Option<&Value> {
        let mut current = &self.document.value;
        for key in keys {
            let Value::Map(pairs) = current else {
                return None;
            };
            current = pairs
                .iter()
                .find_map(|(name, item)| (name.as_str() == Some(key)).then_some(item))?;
        }
        Some(current)
    }

    /// The text at `keys`.
    pub fn text(&self, keys: &[&str]) -> Option<&str> {
        self.get(keys).and_then(Value::as_str)
    }

    /// `xml` or `binary`.
    pub fn format(&self) -> &str {
        &self.document.format
    }

    pub fn source(&self) -> &SourceRef {
        &self.document.source
    }
}

// ── registry@1 ─────────────────────────────────────────────────────────────

/// An opened registry hive (`registry@1`).
pub struct Registry {
    context: Context,
    opened: RegistryOpened,
}

fn open_registry(context: &Context, file: ServiceFile) -> Result<Option<Registry>> {
    let opened: Option<RegistryOpened> =
        context.call_typed(method::REGISTRY_OPEN, &RegistryOpen { file })?;
    Ok(opened.map(|opened| Registry {
        context: context.clone(),
        opened,
    }))
}

impl Registry {
    /// The root key's name.
    pub fn root(&self) -> &str {
        &self.opened.root
    }

    pub fn source(&self) -> &SourceRef {
        &self.opened.source
    }

    /// The key at `path` below the root (`Software\Microsoft`, matched
    /// case-insensitively; `""` is the root); `None` when there is none.
    pub fn key(&self, path: &str) -> Result<Option<RegistryKey>> {
        self.context.call_typed(
            method::REGISTRY_KEY,
            &RegistryKeyRequest {
                handle: self.opened.handle.clone(),
                path: path.to_owned(),
            },
        )
    }
}

impl Drop for Registry {
    fn drop(&mut self) {
        close(&self.context, method::REGISTRY_CLOSE, &self.opened.handle);
    }
}
