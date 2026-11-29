//! Validation of the structured field values: `ref`, `file`, `blob`, `geo`
//! and `url`. `ref`, `file` and `geo` values are maps with fixed keys,
//! `blob` values name bytes the run uploaded (`run.blob`), `url` values are
//! text with a scheme.

use rmpv::Value;

use super::{text_value, MAX_TEXT_BYTES};

/// Most key fields one `ref` value names.
pub const MAX_REF_KEYS: usize = 16;
/// Largest `blob` value.
pub const MAX_BLOB_BYTES: u64 = 16 * 1024 * 1024;
/// Most `blob` bytes one run stores; later values are refused with a
/// warning.
pub const MAX_RUN_BLOB_BYTES: u64 = 1024 * 1024 * 1024;
/// Longest MIME type.
const MAX_MIME_BYTES: usize = 255;

/// The `(key, value)` pairs of a map value.
pub(crate) fn map_entries(value: &Value) -> Result<&[(Value, Value)], String> {
    match value {
        Value::Map(pairs) => Ok(pairs),
        _ => Err("expected a map".to_owned()),
    }
}

/// The entry `key` of a map value.
pub(crate) fn map_get<'a>(pairs: &'a [(Value, Value)], key: &str) -> Option<&'a Value> {
    pairs
        .iter()
        .find_map(|(name, item)| (name.as_str() == Some(key)).then_some(item))
}

/// Refuses keys outside `allowed`, repeated keys and non-text keys.
fn check_keys(pairs: &[(Value, Value)], allowed: &[&str]) -> Result<(), String> {
    let mut seen = std::collections::HashSet::new();
    for (key, _) in pairs {
        let key = key
            .as_str()
            .ok_or_else(|| "map keys must be text".to_owned())?;
        if !allowed.contains(&key) {
            return Err(format!(
                "unknown key {key:?}; expected {}",
                allowed.join(", ")
            ));
        }
        if !seen.insert(key) {
            return Err(format!("key {key:?} appears twice"));
        }
    }
    Ok(())
}

fn required_text<'a>(pairs: &'a [(Value, Value)], key: &str) -> Result<&'a str, String> {
    match map_get(pairs, key) {
        Some(value) if !value.is_nil() => {
            let text = text_value(value).map_err(|error| format!("{key}: {error}"))?;
            if text.is_empty() {
                Err(format!("{key} must not be empty"))
            } else {
                Ok(text)
            }
        }
        _ => Err(format!("{key} is required")),
    }
}

fn optional_unsigned(pairs: &[(Value, Value)], key: &str) -> Result<(), String> {
    match map_get(pairs, key) {
        None | Some(Value::Nil) => Ok(()),
        Some(Value::Integer(number)) if number.as_u64().is_some() => Ok(()),
        Some(_) => Err(format!("{key} must be a non-negative integer")),
    }
}

fn number(value: &Value) -> Option<f64> {
    match value {
        Value::Integer(number) => number.as_f64(),
        Value::F32(number) => Some(f64::from(*number)),
        Value::F64(number) => Some(*number),
        _ => None,
    }
}

/// A `ref` value: the key field values of the referenced record, as a map
/// of field id to text, integer or boolean.
pub(super) fn validate_ref(value: &Value) -> Result<(), String> {
    let pairs = map_entries(value)?;
    if pairs.is_empty() || pairs.len() > MAX_REF_KEYS {
        return Err(format!("a ref names 1..={MAX_REF_KEYS} key fields"));
    }
    let mut seen = std::collections::HashSet::new();
    for (key, item) in pairs {
        let key = key
            .as_str()
            .ok_or_else(|| "ref keys must be field ids".to_owned())?;
        super::validate_identifier("ref key", key)?;
        if !seen.insert(key) {
            return Err(format!("ref key {key:?} appears twice"));
        }
        match item {
            Value::Nil | Value::Boolean(_) | Value::Integer(_) => {}
            Value::String(_) => {
                text_value(item)?;
            }
            _ => {
                return Err(format!(
                    "ref key {key:?} must be text, an integer or a bool"
                ))
            }
        }
    }
    Ok(())
}

/// A `file` value: a file or byte range of the evidence (`root` volume
/// key, `path` inside it, optional `offset` / `length`, `mime` and `node`).
pub(super) fn validate_file(value: &Value) -> Result<(), String> {
    let pairs = map_entries(value)?;
    check_keys(pairs, &["root", "path", "offset", "length", "mime", "node"])?;
    required_text(pairs, "root")?;
    required_text(pairs, "path")?;
    optional_unsigned(pairs, "offset")?;
    optional_unsigned(pairs, "length")?;
    if let Some(mime) = map_get(pairs, "mime").filter(|mime| !mime.is_nil()) {
        validate_mime(text_value(mime)?)?;
    }
    if let Some(node) = map_get(pairs, "node").filter(|node| !node.is_nil()) {
        text_value(node)?;
    }
    Ok(())
}

/// A `blob` value as a record carries it: the id `run.blob` returned and
/// the bytes' MIME type.
pub(super) fn validate_blob(value: &Value) -> Result<(), String> {
    let pairs = map_entries(value)?;
    check_keys(pairs, &["blob", "mime"])?;
    required_text(pairs, "blob")?;
    validate_mime(required_text(pairs, "mime")?)
}

/// A `geo` value: `lat` / `lon` in degrees, optional `accuracy` in meters.
pub(super) fn validate_geo(value: &Value) -> Result<(), String> {
    let pairs = map_entries(value)?;
    check_keys(pairs, &["lat", "lon", "accuracy"])?;
    let coordinate = |key: &str, limit: f64| -> Result<(), String> {
        let degrees = map_get(pairs, key)
            .and_then(number)
            .ok_or_else(|| format!("{key} is required and must be a number"))?;
        if degrees.is_finite() && degrees.abs() <= limit {
            Ok(())
        } else {
            Err(format!("{key} must lie within ±{limit}°"))
        }
    };
    coordinate("lat", 90.0)?;
    coordinate("lon", 180.0)?;
    match map_get(pairs, "accuracy") {
        None | Some(Value::Nil) => Ok(()),
        Some(accuracy) => match number(accuracy) {
            Some(meters) if meters.is_finite() && meters >= 0.0 => Ok(()),
            _ => Err("accuracy must be a non-negative number of meters".to_owned()),
        },
    }
}

/// A `url` value: text that starts with a scheme (`https:`, `file:`, …).
pub(super) fn validate_url(value: &Value) -> Result<(), String> {
    let text = text_value(value)?;
    if has_scheme(text) {
        Ok(())
    } else {
        Err(format!(
            "{:?} does not start with a URL scheme",
            short(text)
        ))
    }
}

fn has_scheme(text: &str) -> bool {
    let Some((scheme, _)) = text.split_once(':') else {
        return false;
    };
    let mut bytes = scheme.bytes();
    bytes
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic())
        && bytes.all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'-' | b'.'))
}

fn short(text: &str) -> &str {
    let mut end = text.len().min(64);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

/// A MIME type `type/subtype` (parameters after `;` allowed), ASCII.
pub fn validate_mime(text: &str) -> Result<(), String> {
    let essence = text.split(';').next().unwrap_or_default().trim();
    let token = |part: &str| {
        !part.is_empty()
            && part.bytes().all(|byte| {
                byte.is_ascii_alphanumeric()
                    || matches!(
                        byte,
                        b'!' | b'#' | b'$' | b'&' | b'^' | b'_' | b'.' | b'+' | b'-'
                    )
            })
    };
    let valid = text.len() <= MAX_MIME_BYTES
        && text.is_ascii()
        && essence
            .split_once('/')
            .is_some_and(|(kind, subtype)| token(kind) && token(subtype));
    if valid {
        Ok(())
    } else {
        Err(format!("{:?} is not a MIME type", short(text)))
    }
}

/// The MIME type of a `file` or `blob` value, when it has one.
pub fn value_mime(value: &Value) -> Option<&str> {
    let pairs = map_entries(value).ok()?;
    map_get(pairs, "mime").and_then(Value::as_str)
}

const _: () = assert!(MAX_TEXT_BYTES >= MAX_MIME_BYTES);

#[cfg(test)]
mod tests {
    use super::*;

    fn map(pairs: &[(&str, Value)]) -> Value {
        Value::Map(
            pairs
                .iter()
                .map(|(key, value)| (Value::from(*key), value.clone()))
                .collect(),
        )
    }

    #[test]
    fn structured_values_are_checked() {
        assert_eq!(validate_ref(&map(&[("id", Value::from("s1"))])), Ok(()));
        assert!(validate_ref(&map(&[])).is_err());
        assert!(validate_ref(&map(&[("Id", Value::from("s1"))])).is_err());

        let file = map(&[
            ("root", Value::from("part:2")),
            ("path", Value::from("home/a/photo.jpg")),
            ("offset", Value::from(0_u64)),
            ("mime", Value::from("image/jpeg")),
        ]);
        assert_eq!(validate_file(&file), Ok(()));
        assert!(validate_file(&map(&[("root", Value::from("part:2"))])).is_err());
        assert!(validate_file(&map(&[
            ("root", Value::from("part:2")),
            ("path", Value::from("a")),
            ("size", Value::from(3_u64)),
        ]))
        .is_err());

        let blob = map(&[
            ("blob", Value::from("run.b1")),
            ("mime", Value::from("audio/amr")),
        ]);
        assert_eq!(validate_blob(&blob), Ok(()));
        assert!(validate_blob(&map(&[("blob", Value::from("run.b1"))])).is_err());

        let geo = map(&[("lat", Value::from(31.2)), ("lon", Value::from(121.5))]);
        assert_eq!(validate_geo(&geo), Ok(()));
        assert!(validate_geo(&map(&[
            ("lat", Value::from(91.0)),
            ("lon", Value::from(0.0))
        ]))
        .is_err());

        assert_eq!(validate_url(&Value::from("https://example.com/a")), Ok(()));
        assert_eq!(validate_url(&Value::from("file:///C:/a.txt")), Ok(()));
        assert!(validate_url(&Value::from("example.com/a")).is_err());

        assert_eq!(validate_mime("video/mp4"), Ok(()));
        assert_eq!(validate_mime("text/plain; charset=utf-8"), Ok(()));
        assert!(validate_mime("video").is_err());
    }
}
