//! SQLite databases of any iOS version.

use std::borrow::Cow;

use lovelycarve_plugin::{Record, Result, Run, SourceRef, Sqlite, SqliteKey, SqliteRow};

use crate::unreadable;

/// A database of the device.
pub struct Database {
    sqlite: Sqlite,
    path: String,
}

impl Database {
    /// Opens the database at `path`; `None` when the device has none, or with a
    /// warning when it cannot be read.
    pub fn open(run: &Run, path: &str) -> Result<Option<Self>> {
        Self::open_with(run, path, None)
    }

    /// [`Database::open`] for a database encrypted with `key`.
    pub fn open_with(run: &Run, path: &str, key: Option<SqliteKey>) -> Result<Option<Self>> {
        match run.require_view()?.sqlite_with_key(path, key) {
            Ok(opened) => Ok(opened.map(|sqlite| Self {
                sqlite,
                path: path.to_owned(),
            })),
            Err(error) => {
                unreadable(run, path, error)?;
                Ok(None)
            }
        }
    }

    /// Opens every database whose path matches one of `patterns`.
    pub fn open_all(run: &Run, patterns: &[impl AsRef<str>]) -> Result<Vec<Self>> {
        let patterns: Vec<&str> = patterns.iter().map(AsRef::as_ref).collect();
        let mut databases = Vec::new();
        for path in run.require_view()?.find(&patterns)? {
            databases.extend(Self::open(run, &path)?);
        }
        Ok(databases)
    }

    /// Its path in the view.
    pub fn path(&self) -> &str {
        &self.path
    }

    /// The directory it is in.
    pub fn directory(&self) -> &str {
        self.path
            .rsplit_once('/')
            .map_or("", |(directory, _)| directory)
    }

    pub fn sqlite(&self) -> &Sqlite {
        &self.sqlite
    }

    pub fn has_table(&self, table: &str) -> Result<bool> {
        Ok(!self.sqlite.columns(table)?.is_empty())
    }

    /// Hands every row of `sql` to `read`. A column this version of the database
    /// lacks is NULL; a table it lacks that only adds to the rows is empty. A
    /// statement the database cannot answer leaves a warning, and the rows before
    /// it.
    pub fn rows(
        &self,
        run: &Run,
        sql: &str,
        mut read: impl FnMut(&SqliteRow) -> Result<()>,
    ) -> Result<()> {
        let mut sql = Cow::Borrowed(sql);
        loop {
            let mut rows = self.sqlite.query(&sql, ())?.peekable();
            if let Some(Err(error)) = rows.peek() {
                if let Some(adapted) = adapted(&sql, &error.message) {
                    sql = Cow::Owned(adapted);
                    continue;
                }
            }
            for row in rows {
                match row {
                    Ok(row) => read(&row)?,
                    Err(error) => return unreadable(run, &self.path, error),
                }
            }
            return Ok(());
        }
    }

    /// Emits what `record` makes of every row of `sql`. The source is the row of
    /// `table` that column `pk` numbers.
    pub fn records<R: Record>(
        &self,
        run: &Run,
        table: &str,
        sql: &str,
        mut record: impl FnMut(&SqliteRow) -> Result<Option<R>>,
    ) -> Result<()> {
        self.rows(run, sql, |row| match record(row)? {
            Some(record) => run
                .record(&record)
                .source(self.row(table, row.read("pk")))
                .emit(),
            None => Ok(()),
        })
    }

    /// The column of `table` that keeps attribute `name` for the rows where
    /// `condition` holds. Core Data puts entities with a common parent into one
    /// table and numbers the columns of attributes of one name (`ZTITLE`,
    /// `ZTITLE1`, …), differently in every version; the rows of an entity fill
    /// one of them.
    pub fn attribute(&self, table: &str, name: &str, condition: &str) -> Result<Option<String>> {
        let mut columns = self.sqlite.columns(table)?;
        columns.retain(|column| {
            column
                .strip_prefix(name)
                .is_some_and(|number| number.bytes().all(|byte| byte.is_ascii_digit()))
        });
        if columns.is_empty() {
            return Ok(None);
        }
        let counts = columns
            .iter()
            .map(|column| format!("count({column})"))
            .collect::<Vec<_>>()
            .join(", ");
        let sql = format!("SELECT {counts} FROM {table} WHERE {condition}");
        let Some(row) = self.sqlite.query(&sql, ())?.next().transpose()? else {
            return Ok(None);
        };
        let mut best = (0, None);
        for (index, column) in columns.into_iter().enumerate() {
            let count: i64 = row.get(index)?;
            if count > 0 && count >= best.0 {
                best = (count, Some(column));
            }
        }
        Ok(best.1)
    }

    /// [`Database::attribute`] as an expression of `place`, the name a statement
    /// gives the table; `NULL` when no row has a value.
    pub fn property(
        &self,
        table: &str,
        condition: &str,
        name: &str,
        place: &str,
    ) -> Result<String> {
        let column = self.attribute(table, name, condition)?;
        Ok(column.map_or_else(|| "NULL".to_owned(), |column| format!("{place}.{column}")))
    }

    /// The table that relates rows many to many, with its columns for the two
    /// sides. Core Data names all three after the relation and numbers them by
    /// entities, which differ between versions: `Z_28ASSETS(Z_28ALBUMS,
    /// Z_3ASSETS)`.
    pub fn relation(&self, left: &str, right: &str) -> Result<Option<[String; 3]>> {
        let sql = "SELECT name FROM sqlite_master
                   WHERE type = 'table' AND name LIKE 'Z\\_%' ESCAPE '\\' ORDER BY name";
        for row in self.sqlite.query(sql, ())? {
            let table: String = row?.get(0)?;
            if !table.ends_with(left) && !table.ends_with(right) {
                continue;
            }
            let columns = self.sqlite.columns(&table)?;
            let column = |end: &str| columns.iter().find(|column| column.ends_with(end)).cloned();
            if let (Some(left), Some(right)) = (column(left), column(right)) {
                return Ok(Some([table, left, right]));
            }
        }
        Ok(None)
    }

    /// Row `id` of `table`, as a record's source.
    pub fn row(&self, table: &str, id: Option<i64>) -> SourceRef {
        let source = self.sqlite.source().clone();
        match id {
            Some(id) => source.note(format!("{table} 表，行 {id}")),
            None => source.note(format!("{table} 表")),
        }
    }
}

/// The condition that a Core Data row is an `entity`.
pub fn is_entity(entity: &str) -> String {
    format!("Z_ENT = (SELECT Z_ENT FROM Z_PRIMARYKEY WHERE Z_NAME = '{entity}')")
}

/// Whether the table named after `before` only adds to the rows of a statement:
/// it is joined, or a subquery reads it.
fn adds(before: &str) -> bool {
    let before = before.trim_end();
    if !before.ends_with("FROM") {
        return before.ends_with("JOIN");
    }
    let mut depth = 0;
    let subquery = before.char_indices().rev().find(|(_, character)| {
        depth += match character {
            '(' => 1,
            ')' => -1,
            _ => 0,
        };
        depth > 0
    });
    subquery.is_some_and(|(start, _)| !before[..start].trim_end().ends_with("FROM"))
}

/// `sql` without what `message` says the database lacks: NULL for a column, no
/// rows for a table that only [`adds`] to others.
fn adapted(sql: &str, message: &str) -> Option<String> {
    let missing = |what| message.split_once(what)?.1.split_whitespace().next();
    let (name, value, table) = match missing("no such column: ") {
        Some(column) => (column, "NULL", false),
        None => (missing("no such table: ")?, "(SELECT NULL WHERE 0)", true),
    };
    let is_name = |character: char| character.is_alphanumeric() || "_.".contains(character);
    let mut adapted = String::with_capacity(sql.len());
    let mut done = 0;
    for (start, _) in sql.match_indices(name) {
        let (before, after) = (&sql[..start], &sql[start + name.len()..]);
        if before.ends_with(is_name) || after.starts_with(is_name) || table && !adds(before) {
            continue;
        }
        adapted.push_str(&sql[done..start]);
        adapted.push_str(value);
        done = start + name.len();
    }
    adapted.push_str(&sql[done..]);
    (done > 0).then_some(adapted)
}

#[cfg(test)]
mod tests {
    use super::adapted;

    #[test]
    fn statements_go_without_what_the_database_lacks() {
        let sql = "SELECT i.url, i.urls, ifnull(i.url, '') FROM item i WHERE xi.url = 1";
        assert_eq!(
            adapted(sql, "no such column: i.url in SELECT i.url at offset 7").as_deref(),
            Some("SELECT NULL, i.urls, ifnull(NULL, '') FROM item i WHERE xi.url = 1")
        );
        assert_eq!(adapted(sql, "no such column: i.gone"), None);
        assert_eq!(adapted(sql, "no such table: item"), None);
        assert_eq!(
            adapted(
                "SELECT n.a FROM item LEFT JOIN\n note n",
                "no such table: note"
            )
            .as_deref(),
            Some("SELECT n.a FROM item LEFT JOIN\n (SELECT NULL WHERE 0) n")
        );
        let sql = "SELECT (SELECT max(t) FROM note), i.a FROM (SELECT * FROM item) i";
        assert_eq!(
            adapted(sql, "no such table: note").as_deref(),
            Some("SELECT (SELECT max(t) FROM (SELECT NULL WHERE 0)), i.a FROM (SELECT * FROM item) i")
        );
        assert_eq!(adapted(sql, "no such table: item"), None);
    }
}
