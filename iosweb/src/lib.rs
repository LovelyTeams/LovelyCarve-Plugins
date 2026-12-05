//! iOS browsers: Safari, browsers built on Chromium, Firefox and DuckDuckGo, and
//! what other apps keep of the web.
//!
//! Analyzers and their sources:
//!   history    Safari `History.db`, Chromium `History`, Firefox `places.db`, DuckDuckGo
//!   searches   recent searches of Safari, result pages in the history
//!   bookmarks  Safari `Bookmarks.db`, Chromium `Bookmarks`, Firefox `places.db`
//!   tabs       Safari `BrowserState.db`, `CloudTabs.db`, `SafariTabs.db`
//!   downloads  Safari `Downloads.plist`, Chromium `History`
//!   cookies    `Cookies.binarycookies` of every app
//!   cache      `Cache.db` of every app
//!   logins     Chromium `Login Data`
//!   forms      Chromium `Web Data`
//!   sites      `observations.db` of every app

mod forms;
mod history;
mod network;
mod saved;
mod stores;

use lovelycarve_ios::analyzer;
use lovelycarve_plugin::{export_plugin, Analyzer, Plugin, Result, Run};

fn web(id: &str, label: &str, code: fn(&Run) -> Result<()>) -> Analyzer {
    analyzer(id, label, code).category("iosweb")
}

fn plugin() -> Plugin {
    Plugin::new("org.lovelycarve.iosweb")
        .name("iOS浏览器")
        .description("iPhone 与 iPad 上 Safari、Chrome、Firefox 等浏览器的记录、保存的登录与表单，以及各应用的 Cookie、网络缓存与加载过的网站")
        .publisher("LovelyTeams")
        .memory("1GiB")
        .uses("sqlite@1")
        .uses("plist@1")
        .icon(include_str!("../icons/plugin.svg"))
        .analyzer(web("history", "浏览记录", history::visits).emits::<history::Visit>())
        .analyzer(web("searches", "搜索记录", history::searches).emits::<history::Search>())
        .analyzer(web("bookmarks", "书签", saved::bookmarks).emits::<saved::Bookmark>())
        .analyzer(web("tabs", "标签页", saved::tabs).emits::<saved::Tab>())
        .analyzer(web("downloads", "下载记录", saved::downloads).emits::<saved::Download>())
        .analyzer(web("logins", "保存的登录", forms::logins).emits::<forms::Login>())
        .analyzer(web("forms", "表单内容", forms::forms).emits::<forms::Form>())
        .analyzer(web("sites", "加载过的网站", forms::sites).emits::<forms::Site>())
        .analyzer(web("cookies", "Cookie", network::cookies).emits::<network::Cookie>())
        .analyzer(web("cache", "网络缓存", network::cache).emits::<network::Cached>())
}

export_plugin!(plugin);

#[cfg(test)]
mod tests;
