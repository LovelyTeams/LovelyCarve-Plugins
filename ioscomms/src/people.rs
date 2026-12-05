//! The names the address book knows numbers and mail addresses by.

use std::collections::HashMap;

use lovelycarve_ios::{present, Database, HOME};
use lovelycarve_plugin::{Result, Run, SqliteRow};

/// The device's address book.
pub fn address_book(run: &Run) -> Result<Option<Database>> {
    Database::open(
        run,
        &format!("{HOME}/Library/AddressBook/AddressBook.sqlitedb"),
    )
}

/// The name of the person whose names are in the columns of `row`.
pub fn name(row: &SqliteRow) -> Option<String> {
    let part = |column| present(row.read::<String>(column));
    let mut parts: Vec<String> = ["First", "Middle", "Last"]
        .into_iter()
        .filter_map(part)
        .collect();
    if parts.is_empty() {
        return part("Nickname").or_else(|| part("Organization"));
    }
    if parts.iter().all(|part| part.chars().all(is_han)) {
        // The family name comes first.
        parts.reverse();
        return Some(parts.concat());
    }
    Some(parts.join(" "))
}

fn is_han(character: char) -> bool {
    matches!(character, '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}' | '\u{20000}'..='\u{323af}')
}

/// Names by number or mail address.
#[derive(Default)]
pub struct People(HashMap<String, String>);

impl People {
    pub fn load(run: &Run) -> Result<Self> {
        let mut names = HashMap::new();
        if let Some(database) = address_book(run)? {
            let sql = "SELECT v.value, p.First, p.Middle, p.Last, p.Nickname, p.Organization
                       FROM ABMultiValue v JOIN ABPerson p ON p.ROWID = v.record_id
                       WHERE v.property IN (3, 4) ORDER BY v.UID";
            database.rows(run, sql, |row| {
                if let (Some(handle), Some(name)) = (row.read::<String>("value"), name(row)) {
                    names.entry(key(&handle)).or_insert(name);
                }
                Ok(())
            })?;
        }
        Ok(Self(names))
    }

    pub fn name(&self, handle: &str) -> Option<&str> {
        self.0.get(&key(handle)).map(String::as_str)
    }

    /// `handle`, after its owner's name when the address book has it.
    pub fn named(&self, handle: String) -> String {
        match self.name(&handle) {
            Some(name) => format!("{name} ({handle})"),
            None => handle,
        }
    }
}

/// What the spellings of one number or address have in common: numbers are
/// written with or without country code, spaces and brackets.
fn key(handle: &str) -> String {
    if handle.contains('@') {
        return handle.trim().to_lowercase();
    }
    let digits: String = handle.chars().filter(char::is_ascii_digit).collect();
    if digits.is_empty() {
        return handle.trim().to_lowercase();
    }
    digits[digits.len().saturating_sub(10)..].to_owned()
}

#[cfg(test)]
mod tests {
    use super::key;

    #[test]
    fn spellings_of_one_handle_share_a_key() {
        assert_eq!(key("(919) 888-7386"), key("+19198887386"));
        assert_eq!(key("138 0013 8000"), key("+86 13800138000"));
        assert_eq!(key("User@Example.com "), key("user@example.com"));
        assert_ne!(key("10086"), key("10010"));
        assert_ne!(key("urn:biz:one"), key("urn:biz:two"));
    }
}
