//! Values out of the XML apps keep in their messages. Such documents are often
//! cut short or not well formed; the first match counts.

/// The content of the first element `name`, without its markup escapes.
pub fn element(xml: &str, name: &str) -> Option<String> {
    let open = format!("<{name}");
    let start = xml.match_indices(&open).find_map(|(start, _)| {
        let rest = &xml[start + open.len()..];
        rest.starts_with(['>', ' ']).then_some(rest)
    })?;
    let content = &start[start.find('>')? + 1..];
    let content = content.split_once(&format!("</{name}>"))?.0.trim();
    let content = match content.strip_prefix("<![CDATA[") {
        Some(data) => data.strip_suffix("]]>").unwrap_or(data).to_owned(),
        None => unescaped(content),
    };
    (!content.trim().is_empty()).then_some(content)
}

/// The first attribute `name` of any element.
pub fn attribute(xml: &str, name: &str) -> Option<String> {
    for quote in ['"', '\''] {
        let open = format!("{name}={quote}");
        let value = xml.match_indices(&open).find_map(|(start, _)| {
            let before = xml[..start].chars().next_back()?;
            before
                .is_whitespace()
                .then(|| &xml[start + open.len()..])?
                .split_once(quote)
                .map(|(value, _)| value)
        });
        if let Some(value) = value {
            return (!value.trim().is_empty()).then(|| unescaped(value));
        }
    }
    None
}

/// The text of a piece of HTML, a line for each paragraph.
pub fn plain_text(html: &str) -> Option<String> {
    let mut text = String::with_capacity(html.len());
    for (index, part) in html.split('<').enumerate() {
        let is_tag = |tag: &str| tag.starts_with(|it: char| it.is_ascii_alphabetic() || it == '/');
        let tag = part
            .split_once('>')
            .filter(|(tag, _)| index > 0 && is_tag(tag));
        let content = match tag {
            Some((tag, content)) => {
                if matches!(tag.trim_end_matches([' ', '/']), "br" | "/p" | "/div") {
                    text.push('\n');
                } else if tag.contains("/Emoji") {
                    text.extend(attribute(tag, "alt"));
                }
                content
            }
            None => {
                text.extend((index > 0).then_some('<'));
                part
            }
        };
        for character in content.chars() {
            if !character.is_whitespace() {
                text.push(character);
            } else if !text.ends_with(char::is_whitespace) {
                text.push(' ');
            }
        }
    }
    let lines: Vec<&str> = text.lines().map(str::trim).collect();
    let lines = lines.into_iter().filter(|line| !line.is_empty());
    let text = unescaped(&lines.collect::<Vec<_>>().join("\n"));
    (!text.trim().is_empty()).then_some(text)
}

fn unescaped(text: &str) -> String {
    if !text.contains('&') {
        return text.to_owned();
    }
    let mut plain = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('&') {
        plain.push_str(before);
        let entity = after.split_once(';').and_then(|(name, after)| {
            let character = match name {
                "amp" => '&',
                "lt" => '<',
                "gt" => '>',
                "quot" => '"',
                "apos" => '\'',
                "nbsp" => ' ',
                _ => {
                    let number = name.strip_prefix('#')?;
                    let code = match number.strip_prefix(['x', 'X']) {
                        Some(digits) => u32::from_str_radix(digits, 16).ok()?,
                        None => number.parse().ok()?,
                    };
                    char::from_u32(code)?
                }
            };
            Some((character, after))
        });
        match entity {
            Some((character, after)) => {
                plain.push(character);
                rest = after;
            }
            None => {
                plain.push('&');
                rest = after;
            }
        }
    }
    plain.push_str(rest);
    plain
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn html_becomes_lines_of_text() {
        let html = "<div>\n <p>Tom &amp; <b>Jerry</b>&#39;s<br/>AT&T, 1 < 2</p>\n <p>\n  <a href=\"x\">link</a> \
                    <img alt=\"\u{1f937}\" itemtype=\"http://schema.skype.com/Emoji\"> <img alt=\"Media\"> </p></div>";
        assert_eq!(
            plain_text(html).as_deref(),
            Some("Tom & Jerry's\nAT&T, 1 < 2\nlink \u{1f937}")
        );
        assert_eq!(plain_text("<p>&nbsp;</p>"), None);
    }

    #[test]
    fn the_first_element_and_attribute_of_a_name() {
        let xml = "<msg username=\"wxid_1\"><appmsg appid=\"\"><titles>no</titles><title>a &amp; b</title>\
                   <des><![CDATA[<x>]]></des><type>5</type><url/></appmsg><title>later</title></msg>";
        assert_eq!(element(xml, "title").as_deref(), Some("a & b"));
        assert_eq!(element(xml, "des").as_deref(), Some("<x>"));
        assert_eq!(element(xml, "url"), None);
        assert_eq!(attribute(xml, "username").as_deref(), Some("wxid_1"));
        assert_eq!(attribute(xml, "appid"), None);
        assert_eq!(attribute(xml, "name"), None);
        assert_eq!(
            unescaped("&#20320;&#x597d; &unknown; &"),
            "你好 &unknown; &"
        );
    }
}
