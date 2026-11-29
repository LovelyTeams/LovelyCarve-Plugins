//! Semantic traits: generic meanings a record type takes on by mapping a
//! trait's roles to its own fields, such as
//! `account(id = "wxid", name = "nickname")`. Storage does not change; the
//! host builds cross-plugin views from traits (accounts, contacts,
//! locations, web visits, calls) and analyzers and the CLI read records by
//! trait (`@account`). The `message` trait is the record type's
//! `messages(...)` layout, so existing schemas keep their serialization.

use std::collections::BTreeMap;

use super::{FieldKind, FieldSchema, RecordSchema};

/// One role of a trait.
#[derive(Debug)]
pub struct TraitRole {
    pub name: &'static str,
    pub required: bool,
    /// The field kinds that can play the role.
    pub kinds: &'static [FieldKind],
}

/// A trait the SDK defines.
#[derive(Debug)]
pub struct TraitDefinition {
    pub name: &'static str,
    pub roles: &'static [TraitRole],
}

/// The trait of the `messages(...)` layout.
pub const MESSAGE: &str = "message";

const IDENTIFIER: &[FieldKind] = &[
    FieldKind::Text,
    FieldKind::Hash,
    FieldKind::Enum,
    FieldKind::Int,
    FieldKind::Path,
    FieldKind::Ip,
];
const TEXT: &[FieldKind] = &[FieldKind::Text];
const TIME: &[FieldKind] = &[FieldKind::Timestamp];

const fn role(name: &'static str, required: bool, kinds: &'static [FieldKind]) -> TraitRole {
    TraitRole {
        name,
        required,
        kinds,
    }
}

/// Every trait, in the order views list them.
pub const TRAITS: &[TraitDefinition] = &[
    TraitDefinition {
        name: MESSAGE,
        roles: &[
            role("body", true, TEXT),
            role("time", false, TIME),
            role("sender", false, &[FieldKind::Text, FieldKind::Enum]),
            role("outgoing", false, &[FieldKind::Bool]),
        ],
    },
    TraitDefinition {
        name: "account",
        roles: &[role("id", true, IDENTIFIER), role("name", false, TEXT)],
    },
    TraitDefinition {
        name: "contact",
        roles: &[
            role("id", true, IDENTIFIER),
            role("name", false, TEXT),
            role("account", false, IDENTIFIER),
        ],
    },
    TraitDefinition {
        name: "location",
        roles: &[
            role("position", true, &[FieldKind::Geo]),
            role("time", false, TIME),
        ],
    },
    TraitDefinition {
        name: "web_visit",
        roles: &[
            role("url", true, &[FieldKind::Url]),
            role("title", false, TEXT),
            role("time", false, TIME),
        ],
    },
    TraitDefinition {
        name: "call",
        roles: &[
            role("party", true, IDENTIFIER),
            role("time", false, TIME),
            role("duration", false, &[FieldKind::Duration]),
            role(
                "direction",
                false,
                &[FieldKind::Enum, FieldKind::Text, FieldKind::Bool],
            ),
        ],
    },
];

/// The definition of trait `name`.
pub fn definition(name: &str) -> Option<&'static TraitDefinition> {
    TRAITS.iter().find(|definition| definition.name == name)
}

/// Checks the declared traits against the definitions and the fields.
pub(super) fn validate(
    traits: &BTreeMap<String, BTreeMap<String, String>>,
    fields: &[FieldSchema],
) -> Result<(), String> {
    for (name, roles) in traits {
        if name == MESSAGE {
            return Err("the message trait is declared with messages(...)".to_owned());
        }
        let definition = definition(name).ok_or_else(|| {
            format!(
                "unknown trait {name}; expected one of {}",
                TRAITS
                    .iter()
                    .filter(|definition| definition.name != MESSAGE)
                    .map(|definition| definition.name)
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        })?;
        for (role_name, field_id) in roles {
            let role = definition
                .roles
                .iter()
                .find(|role| role.name == role_name)
                .ok_or_else(|| format!("trait {name} has no role {role_name}"))?;
            let field = fields
                .iter()
                .find(|field| &field.id == field_id)
                .ok_or_else(|| {
                    format!("trait {name} {role_name} references unknown field {field_id}")
                })?;
            if !role.kinds.contains(&field.kind) {
                return Err(format!(
                    "trait {name} {role_name} field {field_id} must be {}",
                    role.kinds
                        .iter()
                        .map(|kind| kind.as_str())
                        .collect::<Vec<_>>()
                        .join(" or ")
                ));
            }
        }
        if let Some(missing) = definition
            .roles
            .iter()
            .find(|role| role.required && !roles.contains_key(role.name))
        {
            return Err(format!("trait {name} needs its {} role", missing.name));
        }
    }
    Ok(())
}

/// The traits `schema` implements, `message` included.
pub fn implemented(schema: &RecordSchema) -> Vec<&str> {
    schema
        .messages
        .iter()
        .map(|_| MESSAGE)
        .chain(schema.traits.keys().map(String::as_str))
        .collect()
}

/// Role → field id of trait `name` in `schema`, when it implements it.
pub fn roles(schema: &RecordSchema, name: &str) -> Option<BTreeMap<String, String>> {
    if name == MESSAGE {
        let layout = schema.messages.as_ref()?;
        let mut roles = BTreeMap::from([("body".to_owned(), layout.body.clone())]);
        for (role, field) in [
            ("time", &layout.time),
            ("sender", &layout.sender),
            ("outgoing", &layout.outgoing),
        ] {
            if let Some(field) = field {
                roles.insert(role.to_owned(), field.clone());
            }
        }
        return Some(roles);
    }
    schema.traits.get(name).cloned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::{FieldSchema, MessageLayout};

    fn account() -> RecordSchema {
        RecordSchema::new("chat.account", "账户")
            .field(FieldSchema::new("wxid", "账号", FieldKind::Text).key())
            .field(FieldSchema::new("nickname", "昵称", FieldKind::Text))
            .field(FieldSchema::new("seen", "时间", FieldKind::Timestamp))
    }

    #[test]
    fn traits_map_roles_to_fields_of_the_right_kind() {
        let schema = account().implements("account", [("id", "wxid"), ("name", "nickname")]);
        assert_eq!(schema.validate(), Ok(()));
        assert_eq!(implemented(&schema), vec!["account"]);
        assert_eq!(
            roles(&schema, "account"),
            Some(BTreeMap::from([
                ("id".to_owned(), "wxid".to_owned()),
                ("name".to_owned(), "nickname".to_owned()),
            ]))
        );

        let missing = account().implements("account", [("name", "nickname")]);
        assert!(missing
            .validate()
            .unwrap_err()
            .contains("needs its id role"));
        let wrong_kind = account().implements("account", [("id", "wxid"), ("name", "seen")]);
        assert!(wrong_kind.validate().unwrap_err().contains("must be text"));
        let unknown = account().implements("payment", [("id", "wxid")]);
        assert!(unknown.validate().unwrap_err().contains("unknown trait"));
        let message = account().implements(MESSAGE, [("body", "nickname")]);
        assert!(message.validate().is_err());

        let chat = account().messages(MessageLayout::new("nickname").time("seen"));
        assert_eq!(implemented(&chat), vec![MESSAGE]);
        assert_eq!(
            roles(&chat, MESSAGE),
            Some(BTreeMap::from([
                ("body".to_owned(), "nickname".to_owned()),
                ("time".to_owned(), "seen".to_owned()),
            ]))
        );
    }

    #[test]
    fn schemas_without_traits_keep_their_serialization() {
        let encoded = rmp_serde::to_vec_named(&account()).expect("schema encoding");
        let mentions = |name: &[u8]| encoded.windows(name.len()).any(|window| window == name);
        assert!(!mentions(b"traits"));
        assert!(!mentions(b"media"));
        assert!(!mentions(b"references"));
    }
}
