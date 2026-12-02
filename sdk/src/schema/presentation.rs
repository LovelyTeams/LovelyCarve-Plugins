//! Optional presentation roles, separate from field storage and identity.
use super::{FieldKind, FieldSchema};
use serde::{Deserialize, Serialize};

/// A conversation: each record is one message bubble. `body` is the
/// message text; the time, the sender and the direction head the bubble
/// when declared. Fields without a role that are not `hidden` are shown
/// under the bubble, so the view loses no data. Only `outgoing` may name a
/// `hidden` field.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct MessageLayout {
    /// The message text (a `text` field).
    pub body: String,
    /// When the message was sent or received (a `timestamp` field).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time: Option<String>,
    /// Who sent it: a number, an account or a name (a `text` field).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sender: Option<String>,
    /// True for messages the evidence's owner sent (a `bool` field); they
    /// sit on the other side of the conversation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outgoing: Option<String>,
}

impl MessageLayout {
    pub fn new(body: impl Into<String>) -> Self {
        Self {
            body: body.into(),
            time: None,
            sender: None,
            outgoing: None,
        }
    }

    pub fn time(mut self, field: impl Into<String>) -> Self {
        self.time = Some(field.into());
        self
    }

    pub fn sender(mut self, field: impl Into<String>) -> Self {
        self.sender = Some(field.into());
        self
    }

    pub fn outgoing(mut self, field: impl Into<String>) -> Self {
        self.outgoing = Some(field.into());
        self
    }

    pub(super) fn validate(&self, fields: &[FieldSchema]) -> Result<(), String> {
        let mut roles = std::collections::HashSet::new();
        for (role, id, kinds) in [
            ("body", Some(&self.body), &[FieldKind::Text][..]),
            ("time", self.time.as_ref(), &[FieldKind::Timestamp][..]),
            (
                "sender",
                self.sender.as_ref(),
                &[FieldKind::Text, FieldKind::Enum][..],
            ),
            ("outgoing", self.outgoing.as_ref(), &[FieldKind::Bool][..]),
        ] {
            let Some(id) = id else {
                continue;
            };
            let field = fields
                .iter()
                .find(|field| &field.id == id)
                .ok_or_else(|| format!("message layout {role} references unknown field {id}"))?;
            if !kinds.contains(&field.kind) {
                return Err(format!(
                    "message {role} field {id} must be {}",
                    kinds
                        .iter()
                        .map(|kind| kind.as_str())
                        .collect::<Vec<_>>()
                        .join(" or ")
                ));
            }
            if (role != "outgoing" && field.hidden) || !roles.insert(id.as_str()) {
                return Err(format!(
                    "message {role} field {id} must be visible and used once"
                ));
            }
        }
        Ok(())
    }
}

/// A grouping field: categories, not measurements (no times, sizes or
/// fractions), and no lists or JSON, whose cells are not single values.
pub(super) fn validate_group(fields: &[FieldSchema], id: &str) -> Result<(), String> {
    let field = fields
        .iter()
        .find(|field| field.id == id)
        .ok_or_else(|| format!("group references unknown field {id}"))?;
    match field.kind {
        FieldKind::Text
        | FieldKind::Enum
        | FieldKind::Bool
        | FieldKind::Int
        | FieldKind::Path
        | FieldKind::Ip
        | FieldKind::Hash
        | FieldKind::Url => Ok(()),
        FieldKind::Float
        | FieldKind::Timestamp
        | FieldKind::Size
        | FieldKind::Duration
        | FieldKind::List
        | FieldKind::Json
        | FieldKind::Ref
        | FieldKind::File
        | FieldKind::Blob
        | FieldKind::Geo => Err(format!(
            "group field {id} is {}; group by a text, enum, bool, int, path, ip, hash or url field",
            field.kind.as_str()
        )),
    }
}

/// The record's media: a `file` or `blob` field shown as an image, a sound
/// or a video (thumbnails in the table, a viewer or player in the details,
/// attachments in a conversation), with an optional caption field.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct MediaLayout {
    pub field: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caption: Option<String>,
}

impl MediaLayout {
    pub fn new(field: impl Into<String>) -> Self {
        Self {
            field: field.into(),
            caption: None,
        }
    }

    pub fn caption(mut self, field: impl Into<String>) -> Self {
        self.caption = Some(field.into());
        self
    }

    pub(super) fn validate(&self, fields: &[FieldSchema]) -> Result<(), String> {
        let media = fields
            .iter()
            .find(|field| field.id == self.field)
            .ok_or_else(|| format!("media references unknown field {}", self.field))?;
        if !matches!(media.kind, FieldKind::File | FieldKind::Blob) {
            return Err(format!("media field {} must be file or blob", self.field));
        }
        if let Some(caption) = &self.caption {
            let field = fields
                .iter()
                .find(|field| &field.id == caption)
                .ok_or_else(|| format!("media caption references unknown field {caption}"))?;
            if !matches!(
                field.kind,
                FieldKind::Text | FieldKind::Path | FieldKind::Enum | FieldKind::Url
            ) || field.id == self.field
            {
                return Err(format!(
                    "media caption field {caption} must be another text field"
                ));
            }
        }
        Ok(())
    }
}

/// The deletion flag is a `bool` field.
pub(super) fn validate_deleted(fields: &[FieldSchema], id: &str) -> Result<(), String> {
    let field = fields
        .iter()
        .find(|field| field.id == id)
        .ok_or_else(|| format!("deleted references unknown field {id}"))?;
    if field.kind == FieldKind::Bool {
        Ok(())
    } else {
        Err(format!("deleted field {id} must be bool"))
    }
}

/// A vertical property list. Each record contributes one named value;
/// optional secondary text (for example an original key) sits below its label.
/// Every field that is not `hidden` must have exactly one role so the view
/// loses no data, and no role may name a `hidden` field.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct PropertyLayout {
    pub value: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub secondary: Option<String>,
}

impl PropertyLayout {
    pub fn new(value: impl Into<String>) -> Self {
        Self {
            value: value.into(),
            label: None,
            secondary: None,
        }
    }

    pub fn label(mut self, field: impl Into<String>) -> Self {
        self.label = Some(field.into());
        self
    }

    pub fn secondary(mut self, field: impl Into<String>) -> Self {
        self.secondary = Some(field.into());
        self
    }

    pub(super) fn validate(&self, fields: &[FieldSchema]) -> Result<(), String> {
        let mut roles = std::collections::HashSet::new();
        for id in std::iter::once(&self.value)
            .chain(self.label.iter())
            .chain(self.secondary.iter())
        {
            let field = fields
                .iter()
                .find(|field| &field.id == id)
                .ok_or_else(|| format!("property layout references unknown field {id}"))?;
            if field.hidden || !roles.insert(id.as_str()) {
                return Err(format!("property field {id} must be visible and used once"));
            }
        }
        if fields
            .iter()
            .any(|field| !field.hidden && !roles.contains(field.id.as_str()))
        {
            return Err("property layout must include every visible field".to_owned());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::{FieldKind, RecordSchema};

    fn schema() -> RecordSchema {
        RecordSchema::new("test.property", "属性")
            .field(FieldSchema::new("name", "名称", FieldKind::Text))
            .field(FieldSchema::new("value", "值", FieldKind::Text))
            .field(FieldSchema::new("extra", "其他", FieldKind::Json).hidden())
    }

    #[test]
    fn presentation_roundtrips_and_tables_keep_their_original_serialization() {
        let original = schema();
        let encoded = rmp_serde::to_vec_named(&original).expect("serialize");
        assert!(!encoded
            .windows(b"properties".len())
            .any(|bytes| bytes == b"properties"));
        assert!(rmp_serde::from_slice::<RecordSchema>(&encoded)
            .expect("old schema")
            .properties
            .is_none());
        let properties = original.properties(PropertyLayout::new("value").label("name"));
        properties.validate().expect("valid layout");
        let encoded = rmp_serde::to_vec_named(&properties).expect("serialize");
        assert_eq!(
            rmp_serde::from_slice::<RecordSchema>(&encoded).expect("decode"),
            properties
        );
    }

    #[test]
    fn rejects_missing_hidden_duplicate_and_omitted_fields() {
        for layout in [
            PropertyLayout::new("missing").label("name"),
            PropertyLayout::new("extra").label("name"),
            PropertyLayout::new("value").label("value"),
            PropertyLayout::new("value"),
        ] {
            assert!(schema().properties(layout).validate().is_err());
        }
    }

    fn sms() -> RecordSchema {
        RecordSchema::new("test.sms", "短信")
            .field(FieldSchema::new("number", "号码", FieldKind::Text))
            .field(FieldSchema::new("content", "内容", FieldKind::Text))
            .field(FieldSchema::new("time", "时间", FieldKind::Timestamp))
            .field(FieldSchema::new("sent", "发出", FieldKind::Bool).hidden())
            .field(FieldSchema::new("folder", "文件夹", FieldKind::Text))
            .field(FieldSchema::new("removed", "已删除", FieldKind::Bool).hidden())
            .field(FieldSchema::new("size", "大小", FieldKind::Size))
    }

    #[test]
    fn messages_groups_and_deletion_flags_name_fields_of_the_right_kind() {
        let layout = MessageLayout::new("content")
            .time("time")
            .sender("number")
            .outgoing("sent");
        let schema = sms().messages(layout).group("folder").deleted("removed");
        schema.validate().expect("valid roles");
        let encoded = rmp_serde::to_vec_named(&schema).expect("serialize");
        assert_eq!(
            rmp_serde::from_slice::<RecordSchema>(&encoded).expect("decode"),
            schema
        );
        let plain = rmp_serde::to_vec_named(&sms()).expect("serialize");
        for role in ["messages", "group", "deleted", "icon"] {
            assert!(
                !plain
                    .windows(role.len())
                    .any(|bytes| bytes == role.as_bytes()),
                "{role} is serialized without being declared"
            );
        }
        for invalid in [
            sms().messages(MessageLayout::new("missing")),
            sms().messages(MessageLayout::new("time")),
            sms().messages(MessageLayout::new("content").sender("content")),
            sms().messages(MessageLayout::new("content").outgoing("number")),
            sms().group("size"),
            sms().group("missing"),
            sms().deleted("folder"),
        ] {
            assert!(invalid.validate().is_err(), "{invalid:?}");
        }
    }
}
