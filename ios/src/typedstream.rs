//! The text of an archived attributed string.
//!
//! Messages keeps the body of a message as an `NSAttributedString` in a
//! typedstream, the archive format of `NSArchiver`. Its first value of type `+`
//! (counted bytes) is the string's text; the attributes follow.

/// Starts a value of the new type `+`.
const COUNTED_BYTES: &[u8] = b"\x84\x01+";

/// The text of the attributed string archived in `stream`.
pub fn attributed_text(stream: &[u8]) -> Option<String> {
    if !stream.starts_with(b"\x04\x0bstreamtyped") {
        return None;
    }
    let start = stream
        .windows(COUNTED_BYTES.len())
        .position(|window| window == COUNTED_BYTES)?;
    let rest = &stream[start + COUNTED_BYTES.len()..];
    let (length, rest) = count(rest)?;
    String::from_utf8(rest.get(..length)?.to_vec()).ok()
}

/// A byte count: one byte, or two or four after a marker.
fn count(bytes: &[u8]) -> Option<(usize, &[u8])> {
    let (first, rest) = bytes.split_first()?;
    match first {
        0x81 => {
            let (count, rest) = rest.split_at_checked(2)?;
            Some((
                usize::from(u16::from_le_bytes(count.try_into().ok()?)),
                rest,
            ))
        }
        0x82 => {
            let (count, rest) = rest.split_at_checked(4)?;
            let count = u32::from_le_bytes(count.try_into().ok()?);
            Some((usize::try_from(count).ok()?, rest))
        }
        count => Some((usize::from(*count), rest)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stream(count: &[u8], text: &str) -> Vec<u8> {
        [
            b"\x04\x0bstreamtyped\x81\xe8\x03\x84\x01@\x84\x84\x84\x12NSAttributedString\x00\x84\x84\x08NSObject\x00\x85\x92\x84\x84\x84\x08NSString\x01\x94\x84\x01+".as_slice(),
            count,
            text.as_bytes(),
            b"\x86\x84\x02iI\x01\x05",
        ]
        .concat()
    }

    #[test]
    fn the_text_precedes_its_attributes() {
        assert_eq!(
            attributed_text(&stream(&[9], "你好吗")).as_deref(),
            Some("你好吗")
        );
        let long = "long ".repeat(60);
        assert_eq!(
            attributed_text(&stream(&[0x81, 0x2c, 0x01], &long)).as_deref(),
            Some(long.as_str())
        );
        assert_eq!(attributed_text(b"bplist00"), None);
        assert_eq!(attributed_text(&stream(&[0x82, 1], "")), None);
    }
}
