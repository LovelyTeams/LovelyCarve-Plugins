//! `#[derive(Record)]` for LovelyCarve plugin record types.
//!
//! ```ignore
//! #[derive(lovelycarve_plugin::Record)]
//! #[record(
//!     id = "linux.login",
//!     label = "登录信息",
//!     title = "{user} @ {terminal}",
//!     icon = "icons/login.svg",
//!     group = "user",
//! )]
//! struct Login {
//!     #[field(label = "用户", key)]
//!     user: String,
//!     #[field(label = "终端")]
//!     terminal: Option<String>,
//!     #[field(label = "登录时间", timeline = "login")]
//!     login_time: Option<lovelycarve_plugin::Timestamp>,
//!     #[field(label = "在线时长", kind = "duration")]
//!     duration: Option<f64>,
//! }
//! ```
//!
//! The field kind follows the Rust type (`String` → text, integers → int,
//! `Timestamp` → timestamp, `Vec<String>` → list, …); `kind = "…"` picks a
//! more specific kind of the same representation (`size`, `duration`,
//! `path`, `hash`, `ip`, `enum`). The field id is the Rust field name unless
//! `rename = "…"` says otherwise. Enum choices are written as
//! `choices = "success=成功,failure=失败"`. `key` marks the fields that
//! identify the record and form its default title; `hidden` leaves a field
//! out of the result table until the user shows it, while the record
//! details always list it.
//!
//! `icon = "icons/login.svg"` embeds that SVG file, relative to the crate's
//! `Cargo.toml`, into the library as the result item's icon. `group` names a
//! field whose values split the item into sub-items of the result tree,
//! `deleted` a `bool` field marking deleted records,
//! `messages(body = "content", time = "time", sender = "number", outgoing =
//! "sent")` shows the records as a conversation, and
//! `properties(value = "value", label = "name", secondary = "key")` as a
//! vertical list of properties. `media(field = "attachment", caption =
//! "title")` names the `file` or `blob` field shown as the record's image,
//! sound or video. A trait maps its roles to fields: `account(id = "wxid",
//! name = "nickname")`, `contact(…)`, `location(…)`, `web_visit(…)` and
//! `call(…)` (see `lovelycarve_plugin::schema::traits`). A `ref` field names
//! the record type it points to with `references = "chat.session"`.

use proc_macro::TokenStream;
use proc_macro2::{Span, TokenStream as TokenStream2};
use quote::quote;
use syn::{parse_macro_input, spanned::Spanned, Data, DeriveInput, Fields, LitStr};

#[proc_macro_derive(Record, attributes(record, field))]
pub fn derive_record(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    match expand(&input) {
        Ok(tokens) => tokens.into(),
        Err(error) => error.to_compile_error().into(),
    }
}

/// `#[derive(Reads)]`: a record type (or trait) an analyzer reads from
/// other analyzers.
///
/// ```ignore
/// #[derive(lovelycarve_plugin::Reads)]
/// #[reads(type = "wechat.key")]
/// struct Key {
///     wxid: String,
///     #[read(kind = "hash")]
///     key: String,
///     uin: Option<u64>,
/// }
/// ```
///
/// `#[reads(trait = "account")]` reads every record type implementing the
/// trait, its fields named by role. The kind follows the Rust type as for
/// `#[derive(Record)]`; `kind = "…"` names another kind of the same
/// representation, `rename = "…"` another field id. A field read as `text`
/// accepts text, path, hash, ip, enum and url values.
#[proc_macro_derive(Reads, attributes(reads, read))]
pub fn derive_reads(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    match expand_reads(&input) {
        Ok(tokens) => tokens.into(),
        Err(error) => error.to_compile_error().into(),
    }
}

fn expand_reads(input: &DeriveInput) -> syn::Result<TokenStream2> {
    let name = &input.ident;
    let mut source = None;
    for attribute in input
        .attrs
        .iter()
        .filter(|attribute| attribute.path().is_ident("reads"))
    {
        attribute.parse_nested_meta(|meta| {
            let value = meta.value()?.parse::<LitStr>()?.value();
            if meta.path.is_ident("type") {
                validate_record_type(&value, meta.path.span())?;
                source = Some(value);
            } else if meta.path.is_ident("trait") {
                validate_identifier(&value, meta.path.span(), "trait")?;
                source = Some(format!("@{value}"));
            } else {
                return Err(meta.error("expected type = \"…\" or trait = \"…\""));
            }
            Ok(())
        })?;
    }
    let source = source.ok_or_else(|| {
        syn::Error::new_spanned(
            name,
            "#[reads(type = \"namespace.type\")] or #[reads(trait = \"…\")] is required",
        )
    })?;
    let Data::Struct(data) = &input.data else {
        return Err(syn::Error::new_spanned(
            name,
            "#[derive(Reads)] supports structs with named fields only",
        ));
    };
    let Fields::Named(fields) = &data.fields else {
        return Err(syn::Error::new_spanned(
            name,
            "#[derive(Reads)] supports structs with named fields only",
        ));
    };
    let mut declared = Vec::new();
    let mut taken = Vec::new();
    for field in &fields.named {
        let ident = field
            .ident
            .as_ref()
            .ok_or_else(|| syn::Error::new_spanned(field, "read fields must be named"))?;
        let mut rename = None;
        let mut kind = None;
        for attribute in field
            .attrs
            .iter()
            .filter(|attribute| attribute.path().is_ident("read"))
        {
            attribute.parse_nested_meta(|meta| {
                let value = meta.value()?.parse::<LitStr>()?.value();
                if meta.path.is_ident("rename") {
                    rename = Some(value);
                } else if meta.path.is_ident("kind") {
                    kind = Some(value);
                } else {
                    return Err(meta.error("expected rename or kind"));
                }
                Ok(())
            })?;
        }
        let id = rename.unwrap_or_else(|| ident.to_string().trim_start_matches("r#").to_owned());
        validate_identifier(&id, ident.span(), "field id")?;
        let ty = &field.ty;
        let kind = match kind {
            Some(kind) => {
                let variant = KINDS
                    .iter()
                    .find(|(name, _)| *name == kind)
                    .map(|(_, variant)| *variant)
                    .ok_or_else(|| {
                        syn::Error::new(ident.span(), format!("unknown field kind {kind:?}"))
                    })?;
                let variant = syn::Ident::new(variant, Span::call_site());
                quote! { ::lovelycarve_plugin::schema::FieldKind::#variant }
            }
            None => quote! { <#ty as ::lovelycarve_plugin::ReadValue>::KIND },
        };
        declared.push(quote! {
            ::lovelycarve_plugin::descriptor::ReadField {
                id: ::std::string::String::from(#id),
                kind: #kind,
            }
        });
        taken.push(quote! { #ident: values.take(#id)? });
    }
    if declared.is_empty() {
        return Err(syn::Error::new_spanned(
            name,
            "a read needs at least one field",
        ));
    }
    let (impl_generics, type_generics, where_clause) = input.generics.split_for_impl();
    Ok(quote! {
        impl #impl_generics ::lovelycarve_plugin::ReadRecord for #name #type_generics #where_clause {
            const SOURCE: &'static str = #source;

            fn fields() -> ::std::vec::Vec<::lovelycarve_plugin::descriptor::ReadField> {
                ::std::vec![#(#declared),*]
            }

            fn from_values(
                values: &mut ::lovelycarve_plugin::reads::ReadValues,
            ) -> ::lovelycarve_plugin::Result<Self> {
                ::std::result::Result::Ok(Self { #(#taken),* })
            }
        }
    })
}

struct RecordAttributes {
    id: String,
    label: Option<String>,
    title: Option<String>,
    category: Option<String>,
    icon: Option<String>,
    group: Option<String>,
    deleted: Option<String>,
    messages: Option<MessageAttributes>,
    properties: Option<PropertyAttributes>,
    /// `media(field = "…", caption = "…")`.
    media: Option<(String, Option<String>)>,
    /// `account(id = "…", name = "…")` and the other traits: name, then
    /// (role, field) pairs.
    traits: Vec<(String, Vec<(String, String)>)>,
}

/// Traits declared as `#[record(<trait>(<role> = "<field>", …))]`; the
/// message trait is `messages(…)`.
const TRAITS: &[&str] = &["account", "contact", "location", "web_visit", "call"];

/// `messages(body = "…", time = "…", sender = "…", outgoing = "…")`.
#[derive(Default)]
struct MessageAttributes {
    body: Option<String>,
    time: Option<String>,
    sender: Option<String>,
    outgoing: Option<String>,
}

/// `properties(value = "…", label = "…", secondary = "…")`.
#[derive(Default)]
struct PropertyAttributes {
    value: Option<String>,
    label: Option<String>,
    secondary: Option<String>,
}

#[derive(Default)]
struct FieldAttributes {
    rename: Option<String>,
    label: Option<String>,
    kind: Option<String>,
    key: bool,
    hidden: bool,
    timeline: Option<String>,
    choices: Vec<(String, String)>,
    references: Option<String>,
    skip: bool,
}

const KINDS: &[(&str, &str)] = &[
    ("ref", "Ref"),
    ("file", "File"),
    ("blob", "Blob"),
    ("geo", "Geo"),
    ("url", "Url"),
    ("text", "Text"),
    ("int", "Int"),
    ("float", "Float"),
    ("bool", "Bool"),
    ("timestamp", "Timestamp"),
    ("size", "Size"),
    ("duration", "Duration"),
    ("path", "Path"),
    ("hash", "Hash"),
    ("ip", "Ip"),
    ("enum", "Enum"),
    ("list", "List"),
    ("json", "Json"),
];

fn expand(input: &DeriveInput) -> syn::Result<TokenStream2> {
    let name = &input.ident;
    let record = record_attributes(input)?;
    let Data::Struct(data) = &input.data else {
        return Err(syn::Error::new_spanned(
            name,
            "#[derive(Record)] supports structs with named fields only",
        ));
    };
    let Fields::Named(fields) = &data.fields else {
        return Err(syn::Error::new_spanned(
            name,
            "#[derive(Record)] supports structs with named fields only",
        ));
    };
    let mut field_schemas = Vec::new();
    let mut field_values = Vec::new();
    let mut field_ids = Vec::new();
    for field in &fields.named {
        let attributes = field_attributes(field)?;
        if attributes.skip {
            continue;
        }
        let ident = field
            .ident
            .as_ref()
            .ok_or_else(|| syn::Error::new_spanned(field, "record fields must be named"))?;
        let ty = &field.ty;
        let id = attributes
            .rename
            .clone()
            .unwrap_or_else(|| ident.to_string().trim_start_matches("r#").to_owned());
        validate_identifier(&id, ident.span(), "field id")?;
        field_ids.push(id.clone());
        let label = attributes.label.clone().unwrap_or_else(|| id.clone());
        let kind = match &attributes.kind {
            Some(kind) => {
                let variant = KINDS
                    .iter()
                    .find(|(name, _)| name == kind)
                    .map(|(_, variant)| *variant)
                    .ok_or_else(|| {
                        syn::Error::new(
                            ident.span(),
                            format!(
                                "unknown field kind {kind:?}; expected one of {}",
                                KINDS
                                    .iter()
                                    .map(|(name, _)| *name)
                                    .collect::<Vec<_>>()
                                    .join(", ")
                            ),
                        )
                    })?;
                let variant = syn::Ident::new(variant, Span::call_site());
                quote! { ::lovelycarve_plugin::schema::FieldKind::#variant }
            }
            None => quote! { <#ty as ::lovelycarve_plugin::record::FieldType>::KIND },
        };
        let mut modifiers = Vec::new();
        if attributes.key {
            modifiers.push(quote! { .key() });
        }
        if attributes.hidden {
            modifiers.push(quote! { .hidden() });
        }
        if let Some(role) = &attributes.timeline {
            validate_identifier(role, ident.span(), "timeline role")?;
            modifiers.push(quote! { .timeline(#role) });
        }
        for (choice, choice_label) in &attributes.choices {
            modifiers.push(quote! { .choice(#choice, #choice_label) });
        }
        if let Some(target) = &attributes.references {
            validate_record_type(target, ident.span())?;
            modifiers.push(quote! { .references(#target) });
        }
        field_schemas.push(quote! {
            .field(::lovelycarve_plugin::schema::FieldSchema::new(#id, #label, #kind) #(#modifiers)*)
        });
        field_values.push(quote! {
            ::lovelycarve_plugin::record::FieldType::to_value(&self.#ident)
        });
    }
    if field_schemas.is_empty() {
        return Err(syn::Error::new_spanned(
            name,
            "a record type needs at least one field",
        ));
    }
    let id = &record.id;
    let label = record.label.clone().unwrap_or_else(|| record.id.clone());
    let title = record.title.as_ref().map(|title| quote! { .title(#title) });
    let category = record
        .category
        .as_ref()
        .map(|category| quote! { .category(#category) });
    let icon = record.icon.as_ref().map(|path| {
        let path = format!("/{path}");
        quote! {
            .icon(::std::include_str!(::std::concat!(::std::env!("CARGO_MANIFEST_DIR"), #path)))
        }
    });
    let known = |role: &str, field: &str| -> syn::Result<()> {
        if field_ids.iter().any(|id| id == field) {
            Ok(())
        } else {
            Err(syn::Error::new_spanned(
                &input.ident,
                format!("{role} names {field:?}, which is not a field of this record"),
            ))
        }
    };
    let group = match &record.group {
        Some(field) => {
            known("group", field)?;
            Some(quote! { .group(#field) })
        }
        None => None,
    };
    let deleted = match &record.deleted {
        Some(field) => {
            known("deleted", field)?;
            Some(quote! { .deleted(#field) })
        }
        None => None,
    };
    let messages = match &record.messages {
        Some(layout) => {
            let body = layout.body.as_ref().ok_or_else(|| {
                syn::Error::new_spanned(&input.ident, "messages(…) needs body = \"<field>\"")
            })?;
            known("messages body", body)?;
            let mut roles = Vec::new();
            for (role, field) in [
                ("time", &layout.time),
                ("sender", &layout.sender),
                ("outgoing", &layout.outgoing),
            ] {
                if let Some(field) = field {
                    known(&format!("messages {role}"), field)?;
                    let method = syn::Ident::new(role, Span::call_site());
                    roles.push(quote! { .#method(#field) });
                }
            }
            Some(quote! {
                .messages(::lovelycarve_plugin::schema::MessageLayout::new(#body) #(#roles)*)
            })
        }
        None => None,
    };
    let properties = match &record.properties {
        Some(layout) => {
            let value = layout.value.as_ref().ok_or_else(|| {
                syn::Error::new_spanned(&input.ident, "properties(…) needs value = \"<field>\"")
            })?;
            known("properties value", value)?;
            let mut roles = Vec::new();
            for (role, field) in [("label", &layout.label), ("secondary", &layout.secondary)] {
                if let Some(field) = field {
                    known(&format!("properties {role}"), field)?;
                    let method = syn::Ident::new(role, Span::call_site());
                    roles.push(quote! { .#method(#field) });
                }
            }
            Some(quote! {
                .properties(::lovelycarve_plugin::schema::PropertyLayout::new(#value) #(#roles)*)
            })
        }
        None => None,
    };
    let media = match &record.media {
        Some((field, caption)) => {
            known("media field", field)?;
            let caption = match caption {
                Some(caption) => {
                    known("media caption", caption)?;
                    Some(quote! { .caption(#caption) })
                }
                None => None,
            };
            Some(quote! {
                .media(::lovelycarve_plugin::schema::MediaLayout::new(#field) #caption)
            })
        }
        None => None,
    };
    let mut traits = Vec::new();
    for (trait_name, roles) in &record.traits {
        let mut pairs = Vec::new();
        for (role, field) in roles {
            known(&format!("{trait_name} {role}"), field)?;
            pairs.push(quote! { (#role, #field) });
        }
        traits.push(quote! { .implements(#trait_name, [#(#pairs),*]) });
    }
    let (impl_generics, type_generics, where_clause) = input.generics.split_for_impl();
    Ok(quote! {
        impl #impl_generics ::lovelycarve_plugin::Record for #name #type_generics #where_clause {
            const TYPE: &'static str = #id;

            fn schema() -> ::lovelycarve_plugin::schema::RecordSchema {
                ::lovelycarve_plugin::schema::RecordSchema::new(#id, #label)
                    #title
                    #category
                    #icon
                    #group
                    #deleted
                    #messages
                    #(#field_schemas)*
                    #properties
                    #media
                    #(#traits)*
            }

            fn values(&self) -> ::std::vec::Vec<::lovelycarve_plugin::Value> {
                ::std::vec![#(#field_values),*]
            }
        }
    })
}

fn record_attributes(input: &DeriveInput) -> syn::Result<RecordAttributes> {
    let mut id = None;
    let mut label = None;
    let mut title = None;
    let mut category = None;
    let mut icon = None;
    let mut group = None;
    let mut deleted = None;
    let mut messages = None;
    let mut properties = None;
    let mut media = None;
    let mut traits: Vec<(String, Vec<(String, String)>)> = Vec::new();
    for attribute in input
        .attrs
        .iter()
        .filter(|attribute| attribute.path().is_ident("record"))
    {
        attribute.parse_nested_meta(|meta| {
            let value = || -> syn::Result<String> { Ok(meta.value()?.parse::<LitStr>()?.value()) };
            if meta.path.is_ident("id") {
                id = Some(value()?);
            } else if meta.path.is_ident("label") {
                label = Some(value()?);
            } else if meta.path.is_ident("title") {
                title = Some(value()?);
            } else if meta.path.is_ident("category") {
                category = Some(value()?);
            } else if meta.path.is_ident("icon") {
                let path = value()?;
                validate_icon_path(&path, meta.path.span())?;
                icon = Some(path);
            } else if meta.path.is_ident("group") {
                group = Some(value()?);
            } else if meta.path.is_ident("deleted") {
                deleted = Some(value()?);
            } else if meta.path.is_ident("messages") {
                let mut layout = MessageAttributes::default();
                meta.parse_nested_meta(|role| {
                    let value =
                        || -> syn::Result<String> { Ok(role.value()?.parse::<LitStr>()?.value()) };
                    if role.path.is_ident("body") {
                        layout.body = Some(value()?);
                    } else if role.path.is_ident("time") {
                        layout.time = Some(value()?);
                    } else if role.path.is_ident("sender") {
                        layout.sender = Some(value()?);
                    } else if role.path.is_ident("outgoing") {
                        layout.outgoing = Some(value()?);
                    } else {
                        return Err(role.error("expected body, time, sender or outgoing"));
                    }
                    Ok(())
                })?;
                messages = Some(layout);
            } else if meta.path.is_ident("properties") {
                let mut layout = PropertyAttributes::default();
                meta.parse_nested_meta(|role| {
                    let value =
                        || -> syn::Result<String> { Ok(role.value()?.parse::<LitStr>()?.value()) };
                    if role.path.is_ident("value") {
                        layout.value = Some(value()?);
                    } else if role.path.is_ident("label") {
                        layout.label = Some(value()?);
                    } else if role.path.is_ident("secondary") {
                        layout.secondary = Some(value()?);
                    } else {
                        return Err(role.error("expected value, label or secondary"));
                    }
                    Ok(())
                })?;
                properties = Some(layout);
            } else if meta.path.is_ident("media") {
                let mut field = None;
                let mut caption = None;
                meta.parse_nested_meta(|role| {
                    let value =
                        || -> syn::Result<String> { Ok(role.value()?.parse::<LitStr>()?.value()) };
                    if role.path.is_ident("field") {
                        field = Some(value()?);
                    } else if role.path.is_ident("caption") {
                        caption = Some(value()?);
                    } else {
                        return Err(role.error("expected field or caption"));
                    }
                    Ok(())
                })?;
                let field =
                    field.ok_or_else(|| meta.error("media(…) needs field = \"<field>\""))?;
                media = Some((field, caption));
            } else if let Some(name) = TRAITS.iter().find(|name| meta.path.is_ident(name)) {
                if traits.iter().any(|(declared, _)| declared == name) {
                    return Err(meta.error(format!("trait {name} is declared twice")));
                }
                let mut roles = Vec::new();
                meta.parse_nested_meta(|role| {
                    let field = role.value()?.parse::<LitStr>()?.value();
                    let role = role
                        .path
                        .get_ident()
                        .ok_or_else(|| role.error("expected <role> = \"<field>\""))?
                        .to_string();
                    roles.push((role, field));
                    Ok(())
                })?;
                traits.push(((*name).to_owned(), roles));
            } else {
                return Err(meta.error(format!(
                    "expected id, label, title, category, icon, group, deleted, messages, \
                     properties, media or a trait ({})",
                    TRAITS.join(", ")
                )));
            }
            Ok(())
        })?;
    }
    let id = id.ok_or_else(|| {
        syn::Error::new_spanned(
            &input.ident,
            "#[record(id = \"namespace.type\")] is required",
        )
    })?;
    validate_record_type(&id, input.ident.span())?;
    Ok(RecordAttributes {
        id,
        label,
        title,
        category,
        icon,
        group,
        deleted,
        messages,
        properties,
        media,
        traits,
    })
}

/// An icon is an `.svg` file inside the crate, named relative to its
/// `Cargo.toml`.
fn validate_icon_path(path: &str, span: Span) -> syn::Result<()> {
    let relative = !path.is_empty()
        && !path.starts_with(['/', '\\'])
        && !path.contains(':')
        && path.split(['/', '\\']).all(|part| part != "..");
    if relative && path.to_ascii_lowercase().ends_with(".svg") {
        Ok(())
    } else {
        Err(syn::Error::new(
            span,
            format!("icon {path:?} must be an .svg file relative to the crate's Cargo.toml"),
        ))
    }
}

fn field_attributes(field: &syn::Field) -> syn::Result<FieldAttributes> {
    let mut attributes = FieldAttributes::default();
    for attribute in field
        .attrs
        .iter()
        .filter(|attribute| attribute.path().is_ident("field"))
    {
        attribute.parse_nested_meta(|meta| {
            let value = || -> syn::Result<String> { Ok(meta.value()?.parse::<LitStr>()?.value()) };
            if meta.path.is_ident("rename") {
                attributes.rename = Some(value()?);
            } else if meta.path.is_ident("label") {
                attributes.label = Some(value()?);
            } else if meta.path.is_ident("kind") {
                attributes.kind = Some(value()?);
            } else if meta.path.is_ident("timeline") {
                attributes.timeline = Some(value()?);
            } else if meta.path.is_ident("choices") {
                attributes.choices = parse_choices(&value()?, meta.path.span())?;
            } else if meta.path.is_ident("references") {
                attributes.references = Some(value()?);
            } else if meta.path.is_ident("key") {
                attributes.key = true;
            } else if meta.path.is_ident("hidden") {
                attributes.hidden = true;
            } else if meta.path.is_ident("skip") {
                attributes.skip = true;
            } else {
                return Err(meta.error(
                    "expected rename, label, kind, timeline, choices, references, key, hidden or skip",
                ));
            }
            Ok(())
        })?;
    }
    if !attributes.choices.is_empty() && attributes.kind.as_deref() != Some("enum") {
        return Err(syn::Error::new_spanned(
            field,
            "choices need kind = \"enum\"",
        ));
    }
    Ok(attributes)
}

fn parse_choices(text: &str, span: Span) -> syn::Result<Vec<(String, String)>> {
    text.split(',')
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .map(|item| {
            let (id, label) = item.split_once('=').unwrap_or((item, item));
            let id = id.trim().to_owned();
            validate_identifier(&id, span, "enum choice")?;
            Ok((id, label.trim().to_owned()))
        })
        .collect()
}

fn validate_identifier(value: &str, span: Span, label: &str) -> syn::Result<()> {
    let valid = !value.is_empty()
        && value.len() <= 64
        && value
            .bytes()
            .next()
            .is_some_and(|byte| byte.is_ascii_lowercase())
        && value
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_');
    if valid {
        Ok(())
    } else {
        Err(syn::Error::new(
            span,
            format!("{label} {value:?} must be a lowercase identifier (a-z, 0-9, _)"),
        ))
    }
}

fn validate_record_type(value: &str, span: Span) -> syn::Result<()> {
    let valid = value.len() <= 128
        && value.contains('.')
        && value.split('.').all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
        });
    if valid {
        Ok(())
    } else {
        Err(syn::Error::new(
            span,
            format!(
                "record id {value:?} must be a namespaced lowercase identifier such as linux.login"
            ),
        ))
    }
}
