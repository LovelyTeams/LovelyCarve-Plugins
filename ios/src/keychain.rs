//! The keychain of a device: passwords, and the keys apps encrypt their databases
//! with. Its own database is encrypted by the device's hardware, so only an
//! extraction tool can read it. Two kinds of dump are known:
//!
//! - decrypted items, in lists named after the classes of the keychain (`genp`,
//!   `inet`);
//! - `keychainEntries`, encrypted items with the keys to open them.

use aes_gcm::{aead::AeadInPlace, Aes256Gcm, KeyInit};
use lovelycarve_plugin::{plist, value, Result, Run, SourceRef, Timestamp, Value};

use crate::{property_list, Dictionary};

/// Where extractions keep the dump.
const DUMPS: [&str; 2] = [
    "extra/KeychainDump/backup_keychain_v2.plist",
    "private/var/Keychains/keychain-backup.plist",
];

pub struct Keychain {
    items: Vec<Value>,
    source: SourceRef,
}

impl Keychain {
    /// The items of the dump the extraction has; `None` when it has none that can
    /// be read.
    pub fn read(run: &Run) -> Result<Option<Self>> {
        for path in DUMPS {
            let Some(dump) = property_list(run, path)? else {
                continue;
            };
            let Some(contents) = Dictionary::of(dump.value()) else {
                continue;
            };
            let mut items: Vec<Value> = ["genp", "inet"]
                .iter()
                .filter_map(|class| contents.get(class)?.as_array())
                .flatten()
                // Items the dump could not decrypt have no access group.
                .filter(|item| value::get(item, "agrp").is_some())
                .cloned()
                .collect();
            let keys = contents.dictionary("classKeyIdxToUnwrappedMetadataClassKey");
            if let Some(keys) = keys {
                items.extend(
                    contents
                        .dictionaries("keychainEntries")
                        .filter_map(|entry| opened(entry, keys)),
                );
            }
            if !items.is_empty() {
                return Ok(Some(Self {
                    items,
                    source: dump.source().clone(),
                }));
            }
        }
        Ok(None)
    }

    pub fn source(&self) -> &SourceRef {
        &self.source
    }

    /// Attributes by the names the keychain gives them: `agrp` the access group,
    /// `acct` the account, `svce` the service, `srvr` the server, `v_Data` the
    /// secret.
    pub fn items(&self) -> impl Iterator<Item = Dictionary<'_>> {
        self.items.iter().filter_map(Dictionary::of)
    }

    /// The secret app `group` keeps under `account`.
    pub fn secret(&self, group: &str, account: &str) -> Option<Vec<u8>> {
        let named = |item: Dictionary<'_>, key: &str, name: &str| {
            item.text(key).is_some_and(|text| text.contains(name))
        };
        self.items()
            .filter(|item| named(*item, "agrp", group) && named(*item, "acct", account))
            .find_map(|item| match item.get("v_Data")? {
                Value::Binary(secret) => Some(secret.clone()),
                Value::String(secret) => Some(secret.as_bytes().to_vec()),
                _ => None,
            })
    }
}

/// An encrypted item. A key of its class opens the key of its attributes; its
/// secret comes with its own.
fn opened(entry: Dictionary<'_>, keys: Dictionary<'_>) -> Option<Value> {
    let bytes = |entry: Dictionary<'_>, key: &str| match entry.get(key)? {
        Value::Binary(bytes) => Some(bytes.clone()),
        _ => None,
    };
    let metadata = entry.dictionary("metadata")?;
    let class_key = bytes(keys, &entry.text("classKeyIdx")?)?;
    let key = decrypted(&bytes(metadata, "wrappedKey")?, &class_key)?;
    let mut attributes = attributes(&decrypted(&bytes(metadata, "ciphertext")?, &key)?);
    let data = entry.dictionary("data")?;
    let secret = decrypted(&bytes(data, "ciphertext")?, &bytes(data, "unwrappedKey")?)?;
    attributes.extend(self::attributes(&secret));
    Some(Value::Map(attributes))
}

/// What an archived AES-GCM message says.
fn decrypted(archive: &[u8], key: &[u8]) -> Option<Vec<u8>> {
    let message = plist::unarchive(&plist::parse(archive).ok()?)?;
    let part = |name| value::get(&message, name)?.as_slice();
    let cipher = Aes256Gcm::new_from_slice(key.get(..32)?).ok()?;
    let mut text = part("SFCiphertext")?.to_vec();
    let nonce: [u8; 12] = part("SFInitializationVector")?.try_into().ok()?;
    let tag: [u8; 16] = part("SFAuthenticationCode")?.try_into().ok()?;
    cipher
        .decrypt_in_place_detached(&nonce.into(), b"", &mut text, &tag.into())
        .ok()?;
    Some(text)
}

/// A DER set of pairs of a name and a value.
fn attributes(der: &[u8]) -> Vec<(Value, Value)> {
    let Some((_, pairs, _)) = element(der) else {
        return Vec::new();
    };
    elements(pairs)
        .filter_map(|(_, pair)| {
            let mut pair = elements(pair);
            let (_, name) = pair.next()?;
            let (tag, content) = pair.next()?;
            let name = std::str::from_utf8(name).ok()?;
            Some((Value::from(name), attribute(tag, content)))
        })
        .collect()
}

fn attribute(tag: u8, content: &[u8]) -> Value {
    match tag {
        // INTEGER
        0x02 if content.len() <= 8 => Value::from(content.iter().fold(
            if content.first().is_some_and(|byte| byte & 0x80 != 0) {
                -1_i64
            } else {
                0
            },
            |number, byte| number << 8 | i64::from(*byte),
        )),
        // UTF8String
        0x0c => Value::from(String::from_utf8_lossy(content).as_ref()),
        // GeneralizedTime: 20240102030405.678Z
        0x18 => match time(content) {
            Some(time) => Value::from(time.as_str()),
            None => Value::Nil,
        },
        _ => Value::Binary(content.to_vec()),
    }
}

fn time(content: &[u8]) -> Option<Timestamp> {
    let text = std::str::from_utf8(content).ok()?;
    let part = |start: usize, end: usize| text.get(start..end);
    Timestamp::parse(&format!(
        "{}-{}-{}T{}:{}:{}Z",
        part(0, 4)?,
        part(4, 6)?,
        part(6, 8)?,
        part(8, 10)?,
        part(10, 12)?,
        part(12, 14)?
    ))
}

fn elements(mut der: &[u8]) -> impl Iterator<Item = (u8, &[u8])> {
    std::iter::from_fn(move || {
        let (tag, content, rest) = element(der)?;
        der = rest;
        Some((tag, content))
    })
}

/// The first element of `der`: its tag, its content and what follows it.
fn element(der: &[u8]) -> Option<(u8, &[u8], &[u8])> {
    let (tag, rest) = der.split_first()?;
    let (length, rest) = rest.split_first()?;
    let (length, rest) = match length {
        0..=0x7f => (usize::from(*length), rest),
        0x81..=0x84 => {
            let (bytes, rest) = rest.split_at_checked(usize::from(length & 0x7f))?;
            let length = bytes
                .iter()
                .fold(0, |length, byte| length << 8 | usize::from(*byte));
            (length, rest)
        }
        _ => return None,
    };
    let (content, rest) = rest.split_at_checked(length)?;
    Some((*tag, content, rest))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn attributes_keep_the_types_of_their_values() {
        let pair = |tag: u8, content: &[u8]| {
            let mut pair = vec![0x0c, 1, b'k', tag, content.len() as u8];
            pair.extend_from_slice(content);
            let mut element = vec![0x30, pair.len() as u8];
            element.extend(pair);
            element
        };
        let pairs: Vec<u8> = [
            pair(0x0c, "密码".as_bytes()),
            pair(0x02, &[0xff]),
            pair(0x04, &[1, 2]),
            pair(0x18, b"20240102030405.678Z"),
        ]
        .concat();
        let mut set = vec![0x31, 0x81, pairs.len() as u8];
        set.extend(pairs);
        let values: Vec<Value> = attributes(&set)
            .into_iter()
            .map(|(_, value)| value)
            .collect();
        assert_eq!(
            values,
            [
                Value::from("密码"),
                Value::from(-1),
                Value::Binary(vec![1, 2]),
                Value::from("2024-01-02T03:04:05Z"),
            ]
        );
        assert!(attributes(&set[..9]).is_empty());
    }
}
