//! Property lists as plugin values.
//!
//! The `plist@1` host service reads a property list file of the evidence;
//! [`parse`] (feature `plist`) reads one an analyzer took out of other data, such
//! as a database column. Both give the same tree: dictionaries are maps, dates
//! RFC 3339 text, data binaries and UIDs `{"CF$UID": n}`, as XML property lists
//! write them. [`unarchive`] turns an `NSKeyedArchiver` archive in such a tree
//! into the values it holds.

use rmpv::Value;

use crate::{descriptor::TimeConversion, value};

/// The key of the one-entry map a UID is.
pub const UID: &str = "CF$UID";
/// Deepest object [`unarchive`] resolves.
const MAX_DEPTH: usize = 64;
/// Most objects it resolves; an object can be shared many times over.
const MAX_OBJECTS: usize = 1_000_000;

/// Parses an XML or binary property list.
#[cfg(feature = "plist")]
pub fn parse(bytes: &[u8]) -> crate::Result<Value> {
    plist::Value::from_reader(std::io::Cursor::new(bytes))
        .map(value_of)
        .map_err(|error| crate::Error::new("CORRUPT", error.to_string()))
}

#[cfg(feature = "plist")]
fn value_of(value: plist::Value) -> Value {
    match value {
        plist::Value::Array(items) => Value::Array(items.into_iter().map(value_of).collect()),
        plist::Value::Dictionary(entries) => Value::Map(
            entries
                .into_iter()
                .map(|(key, item)| (Value::from(key), value_of(item)))
                .collect(),
        ),
        plist::Value::Boolean(flag) => Value::Boolean(flag),
        plist::Value::Data(bytes) => Value::Binary(bytes),
        plist::Value::Date(date) => Value::from(date.to_xml_format()),
        plist::Value::Real(number) => Value::F64(number),
        plist::Value::Integer(number) => number
            .as_signed()
            .map(Value::from)
            .or_else(|| number.as_unsigned().map(Value::from))
            .unwrap_or(Value::Nil),
        plist::Value::String(text) => Value::from(text),
        plist::Value::Uid(uid) => Value::Map(vec![(Value::from(UID), Value::from(uid.get()))]),
        _ => Value::Nil,
    }
}

/// The values an `NSKeyedArchiver` archive holds: its root object, or the named
/// ones when it has no single root. Foundation's collections, strings, data,
/// dates, UUIDs and URLs become plain values; an object of another class is a map
/// of its fields with the class name under `$class`. `None` when `archive` is no
/// such archive.
pub fn unarchive(archive: &Value) -> Option<Value> {
    value::get(archive, "$archiver")?.as_str()?;
    let objects = value::get(archive, "$objects")?.as_array()?;
    let top = value::get(archive, "$top")?.as_map()?;
    let mut graph = Graph {
        objects,
        open: Vec::new(),
        resolved: 0,
    };
    match top.as_slice() {
        [(_, root)] => Some(graph.resolve(root)),
        named => Some(Value::Map(
            named
                .iter()
                .map(|(name, object)| (name.clone(), graph.resolve(object)))
                .collect(),
        )),
    }
}

struct Graph<'a> {
    objects: &'a [Value],
    /// The objects being resolved, outermost first.
    open: Vec<u64>,
    resolved: usize,
}

impl<'a> Graph<'a> {
    fn resolve(&mut self, value: &'a Value) -> Value {
        let Some(uid) = uid(value) else {
            return match value {
                Value::Array(items) => {
                    Value::Array(items.iter().map(|item| self.resolve(item)).collect())
                }
                _ => value.clone(),
            };
        };
        let Some(object) = self.object(uid) else {
            return Value::Nil;
        };
        // An object inside itself, such as a child naming its parent.
        if self.open.contains(&uid) || self.open.len() == MAX_DEPTH || self.resolved == MAX_OBJECTS
        {
            return Value::Nil;
        }
        self.resolved += 1;
        self.open.push(uid);
        let resolved = match object {
            Value::String(text) if text.as_str() == Some("$null") => Value::Nil,
            Value::Map(fields) => self.instance(object, fields),
            _ => object.clone(),
        };
        self.open.pop();
        resolved
    }

    fn object(&self, uid: u64) -> Option<&'a Value> {
        self.objects.get(usize::try_from(uid).ok()?)
    }

    fn instance(&mut self, object: &'a Value, fields: &'a [(Value, Value)]) -> Value {
        let class = value::get(object, "$class")
            .and_then(uid)
            .and_then(|uid| self.object(uid))
            .and_then(|class| value::get(class, "$classname"))
            .and_then(Value::as_str)
            .unwrap_or_default();
        let field = |name: &str| value::get(object, name);
        if let (Some(Value::Array(keys)), Some(Value::Array(items))) =
            (field("NS.keys"), field("NS.objects"))
        {
            return Value::Map(
                keys.iter()
                    .zip(items)
                    .map(|(key, item)| (self.resolve(key), self.resolve(item)))
                    .collect(),
            );
        }
        if let Some(items) = field("NS.objects").filter(|items| items.is_array()) {
            return self.resolve(items);
        }
        for name in ["NS.string", "NS.bytes", "NS.data"] {
            if let Some(content) = field(name) {
                return self.resolve(content);
            }
        }
        if let Some(seconds) = field("NS.time").and_then(Value::as_f64) {
            return TimeConversion::MacAbsolute
                .read(seconds)
                .map_or(Value::Nil, |time| Value::from(time.as_str()));
        }
        if let Some(bytes) = field("NS.uuidbytes").and_then(Value::as_slice) {
            return uuid_text(bytes).map_or(Value::Nil, Value::from);
        }
        if let Some(relative) = field("NS.relative") {
            let base = field("NS.base").map_or(Value::Nil, |base| self.resolve(base));
            let relative = self.resolve(relative);
            return match (base.as_str(), relative.as_str()) {
                (Some(base), Some(relative)) => Value::from(format!("{base}{relative}")),
                _ => relative,
            };
        }
        let mut entries: Vec<(Value, Value)> = fields
            .iter()
            .filter(|(name, _)| name.as_str() != Some("$class"))
            .map(|(name, item)| (name.clone(), self.resolve(item)))
            .collect();
        if !class.is_empty() {
            entries.push((Value::from("$class"), Value::from(class)));
        }
        Value::Map(entries)
    }
}

fn uid(value: &Value) -> Option<u64> {
    match value.as_map()?.as_slice() {
        [(key, uid)] if key.as_str() == Some(UID) => uid.as_u64(),
        _ => None,
    }
}

/// The text form of a 16-byte UUID.
pub fn uuid_text(bytes: &[u8]) -> Option<String> {
    if bytes.len() != 16 {
        return None;
    }
    let mut text = String::with_capacity(36);
    for (index, byte) in bytes.iter().enumerate() {
        if matches!(index, 4 | 6 | 8 | 10) {
            text.push('-');
        }
        text.push_str(&format!("{byte:02X}"));
    }
    Some(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::value::map;

    fn reference(uid: u64) -> Value {
        map([(UID, Value::from(uid))])
    }

    fn class(name: &str) -> Value {
        map([("$classname", Value::from(name))])
    }

    #[test]
    fn archives_resolve_to_the_values_they_hold() {
        let list = |uids: &[u64]| Value::Array(uids.iter().map(|uid| reference(*uid)).collect());
        let archive = map([
            ("$version", Value::from(100_000)),
            ("$archiver", Value::from("NSKeyedArchiver")),
            ("$top", map([("root", reference(1))])),
            (
                "$objects",
                Value::Array(vec![
                    Value::from("$null"),
                    map([
                        ("NS.keys", list(&[2, 3, 4, 5])),
                        ("NS.objects", list(&[6, 7, 8, 0])),
                        ("$class", reference(9)),
                    ]),
                    Value::from("names"),
                    Value::from("when"),
                    Value::from("owner"),
                    Value::from("nothing"),
                    map([("NS.objects", list(&[2, 2])), ("$class", reference(10))]),
                    map([
                        ("NS.time", Value::F64(721_692_800.0)),
                        ("$class", reference(11)),
                    ]),
                    // An object of the app's own, pointing back at the root.
                    map([
                        ("age", Value::from(7)),
                        ("parent", reference(1)),
                        ("$class", reference(12)),
                    ]),
                    class("NSMutableDictionary"),
                    class("NSArray"),
                    class("NSDate"),
                    class("Person"),
                ]),
            ),
        ]);
        assert_eq!(
            unarchive(&archive),
            Some(map([
                (
                    "names",
                    Value::Array(vec![Value::from("names"), Value::from("names")])
                ),
                ("when", Value::from("2023-11-14T22:13:20Z")),
                (
                    "owner",
                    map([
                        ("age", Value::from(7)),
                        ("parent", Value::Nil),
                        ("$class", Value::from("Person")),
                    ])
                ),
                ("nothing", Value::Nil),
            ]))
        );
        assert_eq!(unarchive(&map([("$top", Value::Nil)])), None);
        assert_eq!(
            uuid_text(&[0xab; 16]).as_deref(),
            Some("ABABABAB-ABAB-ABAB-ABAB-ABABABABABAB")
        );
    }

    #[cfg(feature = "plist")]
    #[test]
    fn property_lists_keep_uids_apart_from_numbers() {
        let mut bytes = Vec::new();
        plist::Value::Array(vec![
            plist::Value::Uid(plist::Uid::new(3)),
            plist::Value::Integer(3.into()),
        ])
        .to_writer_binary(&mut bytes)
        .expect("plist");
        assert_eq!(
            parse(&bytes).expect("parse"),
            Value::Array(vec![reference(3), Value::from(3)])
        );
        assert!(parse(b"not a property list").is_err());
    }
}
