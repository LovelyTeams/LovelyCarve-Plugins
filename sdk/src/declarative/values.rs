//! Turning what an engine read into a field's value. A value that does not
//! fit its field (text where a number belongs, an undeclared choice, a time
//! out of range) reads as empty rather than failing the record.

use rmpv::Value;

use crate::{
    descriptor::{FieldRule, TimeConversion},
    record::FieldType,
    schema::{validate_value, FieldKind, FieldSchema},
    Timestamp,
};

/// A value as an engine read it.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Raw {
    Missing,
    Text(String),
    Integer(i64),
    Float(f64),
}

impl Raw {
    /// A SQLite column value.
    pub(super) fn of_sql(value: &Value) -> Self {
        match value {
            Value::Boolean(flag) => Self::Integer(i64::from(*flag)),
            Value::Integer(number) => match (number.as_i64(), number.as_u64()) {
                (Some(signed), _) => Self::Integer(signed),
                (None, Some(unsigned)) => Self::Float(unsigned as f64),
                (None, None) => Self::Missing,
            },
            Value::F32(number) => Self::Float(f64::from(*number)),
            Value::F64(number) => Self::Float(*number),
            Value::String(text) => text
                .as_str()
                .map_or(Self::Missing, |text| Self::Text(text.to_owned())),
            Value::Binary(bytes) => Self::Text(String::from_utf8_lossy(bytes).into_owned()),
            _ => Self::Missing,
        }
    }
}

/// Python `str.isspace()`: Unicode whitespace and the `\x1c`–`\x1f`
/// separators.
fn is_space(character: char) -> bool {
    character.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&character)
}

/// `field`'s value from `raw` under `rule`; nil when nothing fits.
pub(super) fn value(field: &FieldSchema, rule: Option<&FieldRule>, raw: Raw) -> Value {
    let raw = match raw {
        Raw::Text(text) if text.chars().all(is_space) => Raw::Missing,
        other => other,
    };
    let raw = match (raw, rule.and_then(|rule| rule.default.as_ref())) {
        (Raw::Missing, Some(default)) => Raw::Text(default.clone()),
        (raw, _) => raw,
    };
    let value = match field.kind {
        FieldKind::Text
        | FieldKind::Path
        | FieldKind::Hash
        | FieldKind::Ip
        | FieldKind::Enum
        | FieldKind::Url => text(raw, rule).map_or(Value::Nil, Value::from),
        FieldKind::Int | FieldKind::Size => integer(&raw).map_or(Value::Nil, Value::from),
        FieldKind::Float | FieldKind::Duration => match raw {
            Raw::Integer(number) => Value::from(number),
            Raw::Float(number) => Value::F64(number),
            Raw::Text(text) => text.trim().parse::<f64>().map_or(Value::Nil, Value::F64),
            Raw::Missing => Value::Nil,
        },
        FieldKind::Bool => boolean(&raw).map_or(Value::Nil, Value::Boolean),
        FieldKind::Timestamp => {
            let time = match rule.and_then(|rule| rule.convert) {
                Some(conversion) => converted(conversion, &raw),
                None => match &raw {
                    Raw::Text(text) => Timestamp::parse(text),
                    Raw::Missing | Raw::Integer(_) | Raw::Float(_) => None,
                },
            };
            time.map_or(Value::Nil, |time| time.to_value())
        }
        FieldKind::List
        | FieldKind::Json
        | FieldKind::Ref
        | FieldKind::File
        | FieldKind::Blob
        | FieldKind::Geo => Value::Nil,
    };
    if validate_value(field, &value).is_ok() {
        value
    } else {
        Value::Nil
    }
}

/// Text with the rule's whitespace collapsing and length cap.
fn text(raw: Raw, rule: Option<&FieldRule>) -> Option<String> {
    let text = match raw {
        Raw::Text(text) => text,
        Raw::Integer(number) => number.to_string(),
        Raw::Float(number) => number.to_string(),
        Raw::Missing => return None,
    };
    let text = match rule {
        Some(rule) if rule.collapse => text
            .split(is_space)
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(" "),
        _ => text,
    };
    if text.is_empty() {
        return None;
    }
    match rule.and_then(|rule| rule.max) {
        Some(max) if text.chars().count() > max as usize => {
            let mut kept: String = text.chars().take(max.saturating_sub(1) as usize).collect();
            kept.push('…');
            Some(kept)
        }
        _ => Some(text),
    }
}

fn integer(raw: &Raw) -> Option<i64> {
    match raw {
        Raw::Integer(number) => Some(*number),
        Raw::Float(number) if number.fract() == 0.0 && number.abs() < 9.0e15 => {
            Some(*number as i64)
        }
        Raw::Text(text) => text.trim().parse::<i64>().ok(),
        Raw::Float(_) | Raw::Missing => None,
    }
}

fn boolean(raw: &Raw) -> Option<bool> {
    match raw {
        Raw::Integer(number) => Some(*number != 0),
        Raw::Float(number) => Some(*number != 0.0),
        Raw::Text(text) => match text.trim().to_ascii_lowercase().as_str() {
            "1" | "true" | "yes" | "on" => Some(true),
            "0" | "false" | "no" | "off" => Some(false),
            _ => None,
        },
        Raw::Missing => None,
    }
}

/// A number read as a time; zero, the usual "never", reads as empty.
fn converted(conversion: TimeConversion, raw: &Raw) -> Option<Timestamp> {
    match raw {
        Raw::Integer(number) => conversion.read(*number),
        Raw::Float(number) => conversion.read(*number),
        Raw::Text(text) => {
            let text = text.trim();
            match text.parse::<i64>() {
                Ok(number) => conversion.read(number),
                Err(_) => conversion.read(text.parse::<f64>().ok()?),
            }
        }
        Raw::Missing => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field(kind: FieldKind) -> FieldSchema {
        FieldSchema::new("value", "值", kind)
    }

    fn rule(edit: impl FnOnce(&mut FieldRule)) -> FieldRule {
        let mut rule = FieldRule::default();
        edit(&mut rule);
        rule
    }

    #[test]
    fn text_is_kept_collapsed_capped_or_defaulted() {
        let text = field(FieldKind::Text);
        assert_eq!(
            value(&text, None, Raw::Text(" root ".into())),
            Value::from(" root ")
        );
        assert_eq!(value(&text, None, Raw::Text(" \t".into())), Value::Nil);
        let members = rule(|rule| {
            rule.collapse = true;
            rule.max = Some(5);
            rule.default = Some("无".into());
        });
        assert_eq!(
            value(&text, Some(&members), Raw::Text("a,  b".into())),
            Value::from("a, b")
        );
        assert_eq!(
            value(&text, Some(&members), Raw::Text("abcdefg".into())),
            Value::from("abcd…")
        );
        assert_eq!(
            value(&text, Some(&members), Raw::Missing),
            Value::from("无")
        );
        assert_eq!(
            value(&text, Some(&members), Raw::Text("  ".into())),
            Value::from("无")
        );
    }

    #[test]
    fn numbers_flags_and_choices_fit_their_kind_or_read_as_empty() {
        assert_eq!(
            value(&field(FieldKind::Int), None, Raw::Text(" 27 ".into())),
            Value::from(27)
        );
        assert_eq!(
            value(&field(FieldKind::Int), None, Raw::Text("x1".into())),
            Value::Nil
        );
        assert_eq!(
            value(&field(FieldKind::Size), None, Raw::Integer(-1)),
            Value::Nil
        );
        assert_eq!(
            value(&field(FieldKind::Float), None, Raw::Text("1.5".into())),
            Value::F64(1.5)
        );
        assert_eq!(
            value(&field(FieldKind::Bool), None, Raw::Text("Yes".into())),
            Value::Boolean(true)
        );
        let choice = field(FieldKind::Enum).choice("ok", "成功");
        assert_eq!(
            value(&choice, None, Raw::Text("ok".into())),
            Value::from("ok")
        );
        assert_eq!(value(&choice, None, Raw::Text("other".into())), Value::Nil);
    }

    #[test]
    fn times_convert_from_every_epoch() {
        let time = field(FieldKind::Timestamp);
        let at = |conversion, raw| {
            value(
                &time,
                Some(&rule(|rule| rule.convert = Some(conversion))),
                raw,
            )
        };
        let expected = Value::from("2023-11-14T22:13:20Z");
        assert_eq!(
            at(TimeConversion::Unix, Raw::Integer(1_700_000_000)),
            expected
        );
        assert_eq!(
            at(TimeConversion::UnixMs, Raw::Integer(1_700_000_000_000)),
            expected
        );
        assert_eq!(
            at(TimeConversion::Webkit, Raw::Integer(13_344_473_600_000_000)),
            expected
        );
        assert_eq!(
            at(
                TimeConversion::Filetime,
                Raw::Integer(133_444_736_000_000_000)
            ),
            expected
        );
        assert_eq!(
            at(TimeConversion::MacAbsolute, Raw::Text("721692800".into())),
            expected
        );
        assert_eq!(at(TimeConversion::Unix, Raw::Integer(0)), Value::Nil);
        assert_eq!(at(TimeConversion::Unix, Raw::Integer(i64::MAX)), Value::Nil);
        assert_eq!(
            at(TimeConversion::Unix, Raw::Float(1_700_000_000.5)),
            Value::from("2023-11-14T22:13:20.5Z")
        );
        assert_eq!(
            value(&time, None, Raw::Text("2024-01-02T03:04:05Z".into())),
            Value::from("2024-01-02T03:04:05Z")
        );
    }
}
