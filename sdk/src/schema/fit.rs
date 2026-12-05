//! Fitting what the evidence holds to the fields of a record. A text can be
//! longer than a field takes, a position off the globe, a time in no calendar;
//! one such value costs its field, not the record or the run.

use rmpv::Value;

use super::{validate_value, FieldKind, FieldSchema, MAX_LIST_ITEMS, MAX_TEXT_BYTES};

/// Makes `value` valid for `field`: long texts and lists are cut, anything else
/// the field cannot hold is dropped. Returns what was wrong with it, `None` for
/// a valid value. A value of another type is a mistake of the analyzer and an
/// error.
pub fn fit_value(field: &FieldSchema, value: &mut Value) -> Result<Option<String>, String> {
    let Err(problem) = validate_value(field, value) else {
        return Ok(None);
    };
    if !has_type(field.kind, value) {
        return Err(problem);
    }
    let cut = match value {
        Value::String(text) => text.as_str().map(|text| Value::from(shorten(text))),
        Value::Array(items) if field.kind == FieldKind::List => {
            let mut left = MAX_TEXT_BYTES;
            Some(Value::Array(
                items
                    .iter()
                    .take(MAX_LIST_ITEMS)
                    .map_while(|item| {
                        left = left.checked_sub(item.as_str()?.len())?;
                        Some(item.clone())
                    })
                    .collect(),
            ))
        }
        _ => None,
    };
    *value = cut
        .filter(|cut| validate_value(field, cut).is_ok())
        .unwrap_or(Value::Nil);
    Ok(Some(problem))
}

/// Whether `value` is of the type values of `kind` have.
fn has_type(kind: FieldKind, value: &Value) -> bool {
    match kind {
        FieldKind::Text
        | FieldKind::Path
        | FieldKind::Hash
        | FieldKind::Ip
        | FieldKind::Enum
        | FieldKind::Timestamp
        | FieldKind::Url => matches!(value, Value::String(_)),
        FieldKind::Int | FieldKind::Size => matches!(value, Value::Integer(_)),
        FieldKind::Float | FieldKind::Duration => {
            matches!(value, Value::Integer(_) | Value::F32(_) | Value::F64(_))
        }
        FieldKind::Bool => matches!(value, Value::Boolean(_)),
        FieldKind::List => {
            matches!(value, Value::Array(items) if items.iter().all(Value::is_str))
        }
        FieldKind::Json => true,
        FieldKind::Ref | FieldKind::File | FieldKind::Blob | FieldKind::Geo => {
            matches!(value, Value::Map(_))
        }
    }
}

/// The start of `text` that fits a field, marked as cut.
fn shorten(text: &str) -> String {
    const MARK: char = '…';
    if text.len() <= MAX_TEXT_BYTES {
        return text.to_owned();
    }
    let mut kept = text[..text.floor_char_boundary(MAX_TEXT_BYTES - MARK.len_utf8())].to_owned();
    kept.push(MARK);
    kept
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{FieldType, Geo};

    fn fitted(kind: FieldKind, mut value: Value) -> (Result<bool, String>, Value) {
        let field = FieldSchema::new("value", "值", kind);
        let changed = fit_value(&field, &mut value).map(|problem| problem.is_some());
        (changed, value)
    }

    #[test]
    fn values_the_evidence_holds_fit_their_field_or_leave_it_empty() {
        assert_eq!(
            fitted(FieldKind::Text, Value::from("短")),
            (Ok(false), Value::from("短"))
        );
        let (changed, text) = fitted(FieldKind::Text, Value::from("长".repeat(100_000)));
        let text = text.as_str().expect("text");
        assert_eq!(changed, Ok(true));
        assert!(text.ends_with("长…") && text.len() <= MAX_TEXT_BYTES);
        let items = vec![Value::from("x".repeat(1000)); 1000];
        let (changed, list) = fitted(FieldKind::List, Value::Array(items));
        assert_eq!(changed, Ok(true));
        assert_eq!(list.as_array().map(Vec::len), Some(MAX_TEXT_BYTES / 1000));
        // What iOS writes for a photo without a position.
        for (kind, value) in [
            (FieldKind::Geo, Geo::new(-180.0, -180.0).to_value()),
            (FieldKind::Url, Value::from("example.com/without-scheme")),
            (FieldKind::Duration, Value::from(-1)),
            (FieldKind::Timestamp, Value::from("10001-01-01T00:00:00Z")),
        ] {
            assert_eq!(fitted(kind, value), (Ok(true), Value::Nil), "{kind:?}");
        }
        // A text where a number belongs is the analyzer's mistake.
        assert!(fitted(FieldKind::Int, Value::from("12")).0.is_err());
    }
}
