//! Fields of Protocol Buffers messages read without their schema.

/// The value of one field.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Field<'a> {
    Varint(u64),
    Fixed64(u64),
    Fixed32(u32),
    /// Text, bytes or a message.
    Bytes(&'a [u8]),
}

/// An encoded message.
#[derive(Clone, Copy, Debug)]
pub struct Message<'a>(pub &'a [u8]);

impl<'a> Message<'a> {
    /// The fields in order. A malformed message ends at its first bad field.
    pub fn fields(self) -> Fields<'a> {
        Fields(self.0)
    }

    /// The last value of field `number`: later values replace earlier ones.
    pub fn field(self, number: u32) -> Option<Field<'a>> {
        self.fields()
            .filter(|(field, _)| *field == number)
            .last()
            .map(|(_, value)| value)
    }

    pub fn bytes(self, number: u32) -> Option<&'a [u8]> {
        match self.field(number)? {
            Field::Bytes(bytes) => Some(bytes),
            Field::Varint(_) | Field::Fixed64(_) | Field::Fixed32(_) => None,
        }
    }

    pub fn message(self, number: u32) -> Option<Self> {
        self.bytes(number).map(Message)
    }

    /// Every message in field `number`.
    pub fn messages(self, number: u32) -> impl Iterator<Item = Self> {
        self.fields().filter_map(move |(field, value)| match value {
            Field::Bytes(bytes) if field == number => Some(Message(bytes)),
            _ => None,
        })
    }

    /// The text at `path`, a field number for each level; the first there is
    /// among repeated fields.
    pub fn text_at(self, path: &[u32]) -> Option<String> {
        match path {
            [] => None,
            [number] => self.text(*number),
            [number, rest @ ..] => self
                .messages(*number)
                .find_map(|message| message.text_at(rest)),
        }
    }

    pub fn text(self, number: u32) -> Option<String> {
        String::from_utf8(self.bytes(number)?.to_vec()).ok()
    }

    /// Whether the whole message is well formed.
    fn is_complete(self) -> bool {
        let mut fields = Fields(self.0);
        while !fields.0.is_empty() {
            if fields.read().is_none() {
                return false;
            }
        }
        !self.0.is_empty()
    }

    /// Every text in the message and in those it holds, in order.
    pub fn texts(self) -> Vec<String> {
        fn collect(message: Message<'_>, depth: u8, texts: &mut Vec<String>) {
            for (_, field) in message.fields() {
                let Field::Bytes(bytes) = field else {
                    continue;
                };
                let inner = Message(bytes);
                // The keys that start a message are control characters, mostly.
                let text = std::str::from_utf8(bytes)
                    .ok()
                    .filter(|text| !text.contains(char::is_control) || !inner.is_complete());
                match text {
                    Some(text) if !text.trim().is_empty() => texts.push(text.to_owned()),
                    None if depth > 0 && inner.is_complete() => collect(inner, depth - 1, texts),
                    _ => {}
                }
            }
        }
        let mut texts = Vec::new();
        collect(self, 16, &mut texts);
        texts
    }

    pub fn int(self, number: u32) -> Option<i64> {
        match self.field(number)? {
            Field::Varint(value) => Some(value as i64),
            Field::Fixed64(value) => Some(value as i64),
            Field::Fixed32(value) => Some(i64::from(value)),
            Field::Bytes(_) => None,
        }
    }

    pub fn float(self, number: u32) -> Option<f64> {
        match self.field(number)? {
            Field::Fixed64(value) => Some(f64::from_bits(value)),
            Field::Fixed32(value) => Some(f64::from(f32::from_bits(value))),
            Field::Varint(_) | Field::Bytes(_) => None,
        }
    }
}

/// See [`Message::fields`].
pub struct Fields<'a>(&'a [u8]);

impl<'a> Fields<'a> {
    fn varint(&mut self) -> Option<u64> {
        let mut value = 0_u64;
        for shift in (0..64).step_by(7) {
            let (byte, rest) = self.0.split_first()?;
            self.0 = rest;
            value |= u64::from(byte & 0x7f) << shift;
            if byte & 0x80 == 0 {
                return Some(value);
            }
        }
        None
    }

    fn take(&mut self, length: usize) -> Option<&'a [u8]> {
        let (taken, rest) = self.0.split_at_checked(length)?;
        self.0 = rest;
        Some(taken)
    }

    fn read(&mut self) -> Option<(u32, Field<'a>)> {
        let key = self.varint()?;
        let number = u32::try_from(key >> 3).ok().filter(|number| *number > 0)?;
        let value = match key & 7 {
            0 => Field::Varint(self.varint()?),
            1 => Field::Fixed64(u64::from_le_bytes(self.take(8)?.try_into().ok()?)),
            2 => {
                let length = usize::try_from(self.varint()?).ok()?;
                Field::Bytes(self.take(length)?)
            }
            5 => Field::Fixed32(u32::from_le_bytes(self.take(4)?.try_into().ok()?)),
            _ => return None,
        };
        Some((number, value))
    }
}

impl<'a> Iterator for Fields<'a> {
    type Item = (u32, Field<'a>);

    fn next(&mut self) -> Option<Self::Item> {
        let field = self.read();
        if field.is_none() {
            self.0 = &[];
        }
        field
    }
}

/// A message of `fields`.
#[cfg(any(test, feature = "testing"))]
pub fn encode(fields: &[(u32, Field<'_>)]) -> Vec<u8> {
    fn varint(message: &mut Vec<u8>, mut value: u64) {
        while value >= 0x80 {
            message.push(value as u8 | 0x80);
            value >>= 7;
        }
        message.push(value as u8);
    }
    let mut message = Vec::new();
    for (number, field) in fields {
        let key = u64::from(*number) << 3;
        match field {
            Field::Varint(value) => {
                varint(&mut message, key);
                varint(&mut message, *value);
            }
            Field::Fixed64(value) => {
                varint(&mut message, key | 1);
                message.extend(value.to_le_bytes());
            }
            Field::Bytes(bytes) => {
                varint(&mut message, key | 2);
                varint(&mut message, bytes.len() as u64);
                message.extend(*bytes);
            }
            Field::Fixed32(value) => {
                varint(&mut message, key | 5);
                message.extend(value.to_le_bytes());
            }
        }
    }
    message
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fields_read_by_number_and_type() {
        // 1: 150, 2: "testing", 3: { 1: 1.5 }, 4: 2.0f, then a cut field.
        let bytes = [
            &[0x08, 0x96, 0x01, 0x12, 0x07][..],
            b"testing",
            &[0x1a, 0x09, 0x09, 0, 0, 0, 0, 0, 0, 0xf8, 0x3f],
            &[0x25, 0, 0, 0, 0x40, 0x32, 0x7f, 0x01],
        ]
        .concat();
        let message = Message(&bytes);
        assert_eq!(message.int(1), Some(150));
        assert_eq!(message.text(2).as_deref(), Some("testing"));
        assert_eq!(
            message.message(3).and_then(|inner| inner.float(1)),
            Some(1.5)
        );
        assert_eq!(message.float(4), Some(2.0));
        assert_eq!(message.field(6), None);
        assert_eq!(message.fields().count(), 4);
    }

    #[test]
    fn a_path_leads_through_repeated_messages() {
        let name = encode(&[(3, Field::Bytes(b"Library"))]);
        let empty = encode(&[(1, Field::Varint(1))]);
        let place = encode(&[(4, Field::Bytes(&empty)), (4, Field::Bytes(&name))]);
        assert_eq!(Message(&place).text_at(&[4, 3]).as_deref(), Some("Library"));
        assert_eq!(Message(&place).text_at(&[4, 2]), None);
    }
}
