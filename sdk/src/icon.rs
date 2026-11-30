//! Plugin and record-type icons: SVG documents compiled into the library.
//!
//! Every plugin ships its own icon ([`crate::Plugin::icon`]) and one per
//! record type it registers ([`crate::RecordSchema::icon`], or
//! `#[record(icon = "icons/user.svg")]`), usually embedded with
//! `include_str!`. They are part of the package descriptor the build writes
//! to `plugin.json` and the library reports in `plugin.hello`, and
//! record-type icons are kept with the stored
//! schema, so results keep their icons after the plugin is removed.
//!
//! The builders store an icon with `\n` line breaks ([`canonical_icon`]), as
//! an XML parser reads it anyway: a library built from a CRLF checkout
//! (`core.autocrlf` on Windows) reports the same descriptor hash, and its
//! record types the same schema hashes, as one built on Linux or macOS.
//!
//! LovelyCarve shows an icon as an image, never as markup of the page: a
//! script would not run and an external reference would not load. The
//! checks here keep icons to what renders that way — a standalone SVG
//! with a `viewBox`, explicit colours (`currentColor` has nothing to
//! inherit in an image) and no scripts, styles, animation, embedded images
//! or links to other files. Both sides run them: the SDK before it reports
//! the plugin, the host at every handshake.

use quick_xml::events::{BytesStart, Event};
use quick_xml::{Reader, XmlVersion};

use crate::record::PROFILE_FACT;
use crate::schema::RecordSchema;

/// Largest icon document.
pub const MAX_ICON_BYTES: usize = 32 * 1024;
/// Most elements of one icon.
const MAX_ELEMENTS: usize = 512;
/// Deepest element nesting of one icon.
const MAX_DEPTH: usize = 32;
const SVG_NAMESPACE: &str = "http://www.w3.org/2000/svg";

/// Elements an icon may not contain, and why.
const REFUSED_ELEMENTS: &[(&str, &str)] = &[
    ("script", "scripts do not run in icons"),
    ("foreignObject", "foreign content does not render in icons"),
    ("image", "icons are vector drawings; embed no images"),
    ("feImage", "icons are vector drawings; embed no images"),
    ("a", "icons do not link"),
    ("iframe", "icons do not embed documents"),
    ("audio", "icons do not play media"),
    ("video", "icons do not play media"),
    (
        "style",
        "style sheets are not supported; use presentation attributes such as fill",
    ),
    ("animate", "icons do not animate"),
    ("animateMotion", "icons do not animate"),
    ("animateTransform", "icons do not animate"),
    ("set", "icons do not animate"),
    ("discard", "icons do not animate"),
];

/// Checks the icons a plugin must carry: its own, and one on every record
/// type it registers (the SDK's built-in profile facts, which the result
/// tree never lists, excepted). Record-type icons themselves are checked by
/// [`RecordSchema::validate`].
pub fn validate_plugin_icons(icon: &str, records: &[RecordSchema]) -> Result<(), String> {
    if icon.trim().is_empty() {
        return Err(
            "the plugin declares no icon; give it one with Plugin::icon \
             (an SVG document embedded in the library, for example with include_str!)"
                .to_owned(),
        );
    }
    validate_icon("plugin icon", icon)?;
    if let Some(schema) = records
        .iter()
        .find(|schema| schema.record_type != PROFILE_FACT && schema.icon.is_none())
    {
        return Err(format!(
            "record type {} declares no icon; every record type carries one \
             (RecordSchema::icon or #[record(icon = \"icons/<name>.svg\")])",
            schema.record_type
        ));
    }
    Ok(())
}

/// `svg` with every line break as `\n`: CRLF pairs and lone CRs become LF,
/// the end-of-line handling an XML parser applies before it reads the
/// document (XML 1.0 §2.11), so the icon renders the same.
/// [`crate::Plugin::icon`], [`RecordSchema::icon`] and declarative packages
/// store icons this way; the host takes descriptors as they are.
pub fn canonical_icon(svg: String) -> String {
    if !svg.contains('\r') {
        return svg;
    }
    svg.replace("\r\n", "\n").replace('\r', "\n")
}

/// Checks one icon document (see the module docs). `label` names it in the
/// error.
pub fn validate_icon(label: &str, svg: &str) -> Result<(), String> {
    check_icon(svg).map_err(|message| format!("{label}: {message}"))
}

fn check_icon(svg: &str) -> Result<(), String> {
    if svg.trim().is_empty() {
        return Err("the SVG document is empty".to_owned());
    }
    if svg.len() > MAX_ICON_BYTES {
        return Err(format!(
            "the SVG document is {} bytes; icons are at most {MAX_ICON_BYTES} bytes",
            svg.len()
        ));
    }
    let mut reader = Reader::from_str(svg);
    let mut depth = 0_usize;
    let mut elements = 0_usize;
    let mut seen_root = false;
    let mut closed_root = false;
    loop {
        let event = reader
            .read_event()
            .map_err(|error| format!("not well-formed XML: {error}"))?;
        match event {
            Event::Start(element) | Event::Empty(element) if closed_root => {
                return Err(format!(
                    "<{}> follows the closed <svg> root",
                    element_name(&element)
                ));
            }
            Event::Start(element) => {
                elements += 1;
                depth += 1;
                check_element(&element, &mut seen_root, depth, elements)?;
            }
            Event::Empty(element) => {
                elements += 1;
                check_element(&element, &mut seen_root, depth + 1, elements)?;
                closed_root |= depth == 0;
            }
            Event::End(_) => {
                depth = depth.saturating_sub(1);
                closed_root |= depth == 0;
            }
            Event::Text(text) => {
                if depth == 0 && !text.trim().is_empty() {
                    return Err("text outside the <svg> root".to_owned());
                }
            }
            Event::CData(_) if depth == 0 => {
                return Err("character data outside the <svg> root".to_owned());
            }
            Event::GeneralRef(reference) => {
                if depth == 0 {
                    return Err("an entity reference outside the <svg> root".to_owned());
                }
                let name: &str = &reference;
                let predefined = matches!(name, "amp" | "lt" | "gt" | "quot" | "apos");
                if !predefined && !name.starts_with('#') {
                    return Err(format!(
                        "the entity &{name}; is not defined; icons declare no entities"
                    ));
                }
            }
            Event::DocType(_) => {
                return Err("document type declarations are not allowed".to_owned());
            }
            Event::Eof => break,
            Event::CData(_) | Event::Comment(_) | Event::Decl(_) | Event::PI(_) => {}
        }
    }
    if !seen_root {
        return Err("the document has no <svg> root element".to_owned());
    }
    if depth != 0 {
        return Err("the document ends inside an element".to_owned());
    }
    Ok(())
}

fn element_name(element: &BytesStart<'_>) -> String {
    element.name().as_ref().to_owned()
}

fn check_element(
    element: &BytesStart<'_>,
    seen_root: &mut bool,
    depth: usize,
    elements: usize,
) -> Result<(), String> {
    let name = element_name(element);
    if elements > MAX_ELEMENTS {
        return Err(format!("more than {MAX_ELEMENTS} elements"));
    }
    if depth > MAX_DEPTH {
        return Err(format!("elements nest deeper than {MAX_DEPTH} levels"));
    }
    let local = name.rsplit(':').next().unwrap_or_default();
    if depth == 1 {
        if *seen_root || name != "svg" {
            return Err(format!(
                "the root element is <{name}>; icons are one <svg> document"
            ));
        }
        *seen_root = true;
    }
    if let Some((_, reason)) = REFUSED_ELEMENTS
        .iter()
        .find(|(refused, _)| refused.eq_ignore_ascii_case(local))
    {
        return Err(format!("<{name}>: {reason}"));
    }
    let mut namespace = None;
    let mut view_box = None;
    for attribute in element.attributes() {
        let attribute = attribute.map_err(|error| format!("<{name}>: {error}"))?;
        let key = attribute.key.as_ref().to_owned();
        let value = attribute
            .normalized_value(XmlVersion::default())
            .map_err(|error| format!("<{name}> {key}: {error}"))?;
        check_attribute(&name, &key, &value)?;
        if depth == 1 {
            match key.as_str() {
                "xmlns" => namespace = Some(value.into_owned()),
                "viewBox" => view_box = Some(value.into_owned()),
                _ => {}
            }
        }
    }
    if depth == 1 {
        if namespace.as_deref() != Some(SVG_NAMESPACE) {
            return Err(format!(
                "the <svg> root needs xmlns=\"{SVG_NAMESPACE}\" to render as an image"
            ));
        }
        let view_box =
            view_box.ok_or_else(|| "the <svg> root needs a viewBox to scale".to_owned())?;
        check_view_box(&view_box)?;
    }
    Ok(())
}

fn check_attribute(element: &str, key: &str, value: &str) -> Result<(), String> {
    let local = key.rsplit(':').next().unwrap_or_default();
    if local.len() > 2 && local[..2].eq_ignore_ascii_case("on") {
        return Err(format!(
            "<{element}> {key}: event handlers do not run in icons"
        ));
    }
    if local == "href" && !value.trim_start().starts_with('#') {
        return Err(format!(
            "<{element}> {key}: icons only refer to their own elements (#id)"
        ));
    }
    let lowered = value.to_ascii_lowercase();
    if lowered.contains("currentcolor") {
        return Err(format!(
            "<{element}> {key}: icons render as images, so currentColor has nothing to \
             inherit; write the colour itself"
        ));
    }
    let mut rest = lowered.as_str();
    while let Some(start) = rest.find("url(") {
        let target = rest[start + 4..]
            .trim_start()
            .trim_start_matches(['"', '\'']);
        if !target.starts_with('#') {
            return Err(format!(
                "<{element}> {key}: icons only refer to their own elements (url(#id))"
            ));
        }
        rest = &rest[start + 4..];
    }
    if lowered.contains("@import") || lowered.contains("javascript:") {
        return Err(format!("<{element}> {key}: not allowed in icons"));
    }
    Ok(())
}

fn check_view_box(view_box: &str) -> Result<(), String> {
    let numbers: Vec<f64> = view_box
        .split(|character: char| character.is_ascii_whitespace() || character == ',')
        .filter(|part| !part.is_empty())
        .map(str::parse)
        .collect::<Result<_, _>>()
        .map_err(|_| format!("viewBox {view_box:?} must be four numbers"))?;
    match numbers.as_slice() {
        [x, y, width, height]
            if [x, y, width, height]
                .iter()
                .all(|number| number.is_finite())
                && *width > 0.0
                && *height > 0.0 =>
        {
            Ok(())
        }
        _ => Err(format!(
            "viewBox {view_box:?} must be four numbers with a positive width and height"
        )),
    }
}

/// A small valid icon for tests and examples. `icons/example.svg` holds the
/// same document for `#[record(icon = "icons/example.svg")]`; written out
/// here, the constant has `\n` line breaks in any checkout, as the builders
/// store them.
#[doc(hidden)]
pub const EXAMPLE_ICON: &str = concat!(
    r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24">"##,
    r##"<rect width="24" height="24" rx="6" fill="#4f6bed"/>"##,
    r##"<circle cx="12" cy="12" r="5" fill="#ffffff"/></svg>"##,
    "\n"
);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::{FieldKind, FieldSchema};

    fn svg(body: &str) -> String {
        format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24">{body}</svg>"#)
    }

    #[test]
    fn accepts_plain_drawings_with_local_references() {
        for icon in [
            EXAMPLE_ICON.to_owned(),
            format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!-- exported -->\n{}\n",
                svg("<path d=\"M4 4h16v16H4z\" fill=\"#22aa66\"/>")
            ),
            svg(concat!(
                "<defs><linearGradient id=\"g\"><stop offset=\"0\" stop-color=\"#fff\"/></linearGradient>",
                "<clipPath id=\"c\"><rect width=\"24\" height=\"24\" rx=\"5\"/></clipPath></defs>",
                "<g clip-path=\"url(#c)\"><rect width=\"24\" height=\"24\" fill=\"url('#g')\"/>",
                "<use href=\"#c\"/><text x=\"6\" y=\"18\" fill=\"#fff\">12 &amp; 3</text></g>"
            )),
        ] {
            validate_icon("icon", &icon).unwrap_or_else(|error| panic!("{icon}: {error}"));
        }
    }

    #[test]
    fn refuses_what_does_not_render_as_an_image() {
        let refused = [
            String::new(),
            "<svg/>".to_owned(),
            r#"<svg viewBox="0 0 24 24"/>"#.to_owned(),
            r#"<svg xmlns="http://www.w3.org/2000/svg"/>"#.to_owned(),
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 0 24"/>"#.to_owned(),
            r#"<html xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"/>"#.to_owned(),
            svg("<script>alert(1)</script>"),
            svg("<style>path{fill:red}</style>"),
            svg("<image href=\"data:image/png;base64,AAAA\"/>"),
            svg("<foreignObject/>"),
            svg("<a href=\"#x\"><path d=\"M0 0\"/></a>"),
            svg("<animate attributeName=\"r\"/>"),
            svg("<path d=\"M0 0\" onclick=\"x()\"/>"),
            svg("<use href=\"other.svg#a\"/>"),
            svg("<path d=\"M0 0\" fill=\"currentColor\"/>"),
            svg("<path d=\"M0 0\" style=\"fill:url(https://example.org/p.svg#a)\"/>"),
            svg("<path d=\"M0 0\""),
            format!("{}<svg/>", svg("")),
            format!(
                "<!DOCTYPE svg [<!ENTITY x \"y\">]>{}",
                svg("<text>&x;</text>")
            ),
            svg(&"<g>".repeat(40)),
            svg(&format!(
                "<path d=\"{}\"/>",
                "M0 0".repeat(MAX_ICON_BYTES / 4)
            )),
        ];
        for icon in refused {
            assert!(validate_icon("icon", &icon).is_err(), "accepted {icon:?}");
        }
    }

    #[test]
    fn plugins_need_an_icon_of_their_own_and_one_per_record_type() {
        let user = RecordSchema::new("test.user", "用户").field(FieldSchema::new(
            "name",
            "用户名",
            FieldKind::Text,
        ));
        let profile = RecordSchema::new(PROFILE_FACT, "检材画像").field(FieldSchema::new(
            "key",
            "键",
            FieldKind::Text,
        ));
        let with_icon = user.clone().icon(EXAMPLE_ICON);
        assert!(validate_plugin_icons("", std::slice::from_ref(&with_icon)).is_err());
        assert!(validate_plugin_icons(EXAMPLE_ICON, &[user]).is_err());
        validate_plugin_icons(EXAMPLE_ICON, &[with_icon, profile]).expect("icons");
    }

    #[test]
    fn icons_keep_lf_line_breaks_whatever_the_checkout() {
        let lf = format!(
            "<?xml version=\"1.0\"?>\n{}",
            svg("\n<path d=\"M4 4h16\"/>\n")
        );
        assert_eq!(canonical_icon(lf.replace('\n', "\r\n")), lf);
        assert_eq!(canonical_icon(lf.replace('\n', "\r")), lf);
        assert_eq!(canonical_icon(lf.clone()), lf);
        // The file in whatever line breaks the checkout gave it.
        assert_eq!(
            canonical_icon(include_str!("../icons/example.svg").to_owned()),
            EXAMPLE_ICON
        );
    }

    #[test]
    fn crlf_checkouts_build_the_same_descriptor() {
        let descriptor = |line_break: &str| {
            let icon = EXAMPLE_ICON.replace('\n', line_break);
            crate::Plugin::new("org.test.icons")
                .icon(icon.clone())
                .schema(
                    RecordSchema::new("test.user", "用户")
                        .icon(icon)
                        .field(FieldSchema::new("name", "用户名", FieldKind::Text)),
                )
                .descriptor(&crate::PackageInfo::TEST)
        };
        let unix = descriptor("\n");
        assert_eq!(descriptor("\r\n"), unix);
        assert_eq!(unix.icon, EXAMPLE_ICON);
    }
}
