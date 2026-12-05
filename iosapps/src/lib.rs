//! Apps of other makers on iOS, one analyzer each. Their records are the same for
//! every app ([`records`]); the category tells the app.

mod encrypted;
mod line;
mod messengers;
mod more;
mod potato;
mod records;
mod social;
mod telegram;
mod wechat;
mod whatsapp;

use lovelycarve_ios::{analyzer, Code};
use lovelycarve_plugin::{export_plugin, Plugin};
use records::{Account, Call, Contact, Group, Message};

/// Identifier, name and code of each app. The identifier is also the category its
/// results are listed under (`locales/`).
const APPS: &[(&str, &str, Code)] = &[
    ("wechat", "微信", wechat::analyze),
    ("whatsapp", "WhatsApp", whatsapp::analyze),
    ("telegram", "Telegram", telegram::analyze),
    ("potato", "Potato Chat", potato::analyze),
    ("messenger", "Messenger", social::messenger),
    ("instagram", "Instagram", social::instagram),
    ("twitter", "X（Twitter）", more::twitter),
    ("line", "LINE", line::analyze),
    ("signal", "Signal", encrypted::signal),
    ("snapchat", "Snapchat", social::snapchat),
    ("discord", "Discord", social::discord),
    ("tiktok", "抖音与 TikTok", social::tiktok),
    ("kakaotalk", "KakaoTalk", more::kakaotalk),
    ("viber", "Viber", messengers::viber),
    ("kik", "Kik", messengers::kik),
    ("imo", "imo", messengers::imo),
    ("zalo", "Zalo", social::zalo),
    ("vk", "VK", social::vk),
    ("odnoklassniki", "Odnoklassniki", more::odnoklassniki),
    ("threema", "Threema", social::threema),
    ("wire", "Wire", messengers::wire),
    ("session", "Session", encrypted::session),
    ("simplex", "SimpleX", encrypted::simplex),
    ("teams", "Microsoft Teams", social::teams),
    ("slack", "Slack", messengers::slack),
    ("zoom", "Zoom", social::zoom),
    ("google_chat", "Google Chat", messengers::google_chat),
    ("google_voice", "Google Voice", messengers::google_voice),
    ("google_duo", "Google Duo", messengers::google_duo),
    ("groupme", "GroupMe", messengers::groupme),
    ("linkedin", "LinkedIn", social::linkedin),
    ("reddit", "Reddit", social::reddit),
    ("mastodon", "Mastodon", more::mastodon),
    ("truth_social", "Truth Social", more::truth_social),
    ("mewe", "MeWe", more::mewe),
    ("tinder", "Tinder", more::tinder),
    ("chatgpt", "ChatGPT", more::chatgpt),
    ("claude", "Claude", more::claude),
    ("botim", "BOTIM", social::botim),
    ("zangi", "Zangi", messengers::zangi),
    ("teleguard", "TeleGuard", messengers::teleguard),
    ("textnow", "TextNow", social::textnow),
    ("text_free", "TextFree", messengers::text_free),
    ("burner", "Burner", messengers::burner),
    ("coverme", "CoverMe", messengers::cover_me),
    ("mega", "MEGA", more::mega),
    ("baidu", "百度网盘与 TeraBox", more::baidu),
    ("rongcloud", "融云", messengers::rongcloud),
];

fn plugin() -> Plugin {
    let plugin = Plugin::new("org.lovelycarve.iosapps")
        .name("iOS聊天应用")
        .description("iPhone 与 iPad 上微信、WhatsApp、LINE 等聊天应用的消息、联系人、群组与通话")
        .publisher("LovelyTeams")
        .memory("1GiB")
        .uses("sqlite@1")
        .uses("plist@1")
        .icon(include_str!("../icons/plugin.svg"));
    APPS.iter().fold(plugin, |plugin, (id, label, code)| {
        plugin.analyzer(
            analyzer(id, label, *code)
                .category(*id)
                .emits::<Message>()
                .emits::<Contact>()
                .emits::<Group>()
                .emits::<Call>()
                .emits::<Account>(),
        )
    })
}

export_plugin!(plugin);

#[cfg(test)]
mod tests;
