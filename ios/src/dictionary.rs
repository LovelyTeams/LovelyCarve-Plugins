//! Typed entries of a property list dictionary.

use lovelycarve_plugin::{value, Timestamp, Value};

/// A dictionary of a property list ([`lovelycarve_plugin::plist`]).
#[derive(Clone, Copy)]
pub struct Dictionary<'a>(&'a Value);

impl<'a> Dictionary<'a> {
    /// `None` for any other value.
    pub fn of(value: &'a Value) -> Option<Self> {
        value.is_map().then_some(Self(value))
    }

    /// Every `(key, value)` with a text key.
    pub fn entries(self) -> impl Iterator<Item = (&'a str, &'a Value)> {
        self.0
            .as_map()
            .into_iter()
            .flatten()
            .filter_map(|(key, item)| Some((key.as_str()?, item)))
    }

    pub fn get(self, key: &str) -> Option<&'a Value> {
        value::get(self.0, key).filter(|item| !item.is_nil())
    }

    /// A value as text: strings, numbers, and data that is UTF-8.
    pub fn text(self, key: &str) -> Option<String> {
        self.get(key).and_then(text)
    }

    pub fn int(self, key: &str) -> Option<i64> {
        self.get(key)?.as_i64()
    }

    pub fn float(self, key: &str) -> Option<f64> {
        self.get(key)?.as_f64()
    }

    pub fn flag(self, key: &str) -> Option<bool> {
        let item = self.get(key)?;
        item.as_bool().or_else(|| Some(item.as_i64()? != 0))
    }

    pub fn time(self, key: &str) -> Option<Timestamp> {
        Timestamp::parse(self.get(key)?.as_str()?)
    }

    pub fn dictionary(self, key: &str) -> Option<Self> {
        Self::of(self.get(key)?)
    }

    /// The dictionaries of the array at `key`.
    pub fn dictionaries(self, key: &str) -> impl Iterator<Item = Self> {
        self.get(key)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Self::of)
    }
}

/// A plain value as text; `None` for collections and data that is no text.
pub fn text(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => text.as_str().map(str::to_owned),
        Value::Boolean(flag) => Some(flag.to_string()),
        Value::Integer(number) => Some(number.to_string()),
        Value::F64(number) => Some(number.to_string()),
        Value::Binary(bytes) => String::from_utf8(bytes.clone())
            .ok()
            .filter(|text| !text.contains(char::is_control)),
        _ => None,
    }
}

/// Six bytes as a hardware address.
pub fn hardware_address(value: &Value) -> Option<String> {
    let bytes = value.as_slice()?;
    (bytes.len() == 6).then(|| {
        bytes
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<Vec<_>>()
            .join(":")
    })
}

#[cfg(test)]
mod tests {
    use lovelycarve_plugin::value::map;

    use super::*;

    #[test]
    fn entries_read_as_the_type_asked_for() {
        let plist = map([
            ("SSID", Value::Binary(b"Caf\xc3\xa9".to_vec())),
            ("Hidden", Value::from(1)),
            ("AddedAt", Value::from("2024-04-03T07:26:18Z")),
            (
                "Address",
                Value::Binary(vec![0x36, 0x56, 0xee, 0x50, 0x83, 0x97]),
            ),
            (
                "List",
                Value::Array(vec![map([("CHANNEL", Value::from(36))])]),
            ),
        ]);
        let entries = Dictionary::of(&plist).expect("dictionary");
        assert_eq!(entries.text("SSID").as_deref(), Some("Café"));
        assert_eq!(entries.text("Address"), None);
        assert_eq!(
            entries.get("Address").and_then(hardware_address).as_deref(),
            Some("36:56:ee:50:83:97")
        );
        assert_eq!(entries.flag("Hidden"), Some(true));
        assert_eq!(
            entries.time("AddedAt"),
            Timestamp::parse("2024-04-03T07:26:18Z")
        );
        let channels: Vec<_> = entries
            .dictionaries("List")
            .map(|item| item.int("CHANNEL"))
            .collect();
        assert_eq!(channels, vec![Some(36)]);
        assert!(Dictionary::of(&Value::from("text")).is_none());
    }
}
