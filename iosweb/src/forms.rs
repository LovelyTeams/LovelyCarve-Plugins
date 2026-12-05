//! What browsers remember of forms, and the sites pages were loaded from.

use lovelycarve_ios::{present, Containers, Database};
use lovelycarve_plugin::{Record, Result, Run, TimeConversion, Timestamp};

use crate::stores::{chromium, libraries};

#[derive(Record)]
#[record(
    id = "ios.web_login",
    label = "保存的登录",
    title = "{username} {site}",
    icon = "icons/login.svg",
    account(id = "username", name = "username")
)]
pub struct Login {
    #[field(label = "网站", key)]
    site: Option<String>,
    #[field(label = "用户名", key)]
    username: Option<String>,
    #[field(label = "创建时间", timeline = "created")]
    created: Option<Timestamp>,
    #[field(label = "上次使用", timeline = "used")]
    used: Option<Timestamp>,
    #[field(label = "使用次数")]
    uses: Option<i64>,
    #[field(label = "从不保存")]
    refused: Option<bool>,
    #[field(label = "浏览器")]
    browser: String,
}

/// Browsers built on Chromium. Passwords are encrypted with a key of the keychain.
pub fn logins(run: &Run) -> Result<()> {
    for store in chromium(run, &["Login Data", "Login Data For Account"], "logins")? {
        let sql = "SELECT rowid AS pk, origin_url, username_value, date_created, date_last_used,
                          times_used, blacklisted_by_user
                   FROM logins ORDER BY rowid";
        store.database.records(run, "logins", sql, |row| {
            Ok(Some(Login {
                site: present(row.read("origin_url")),
                username: present(row.read("username_value")),
                created: row.time("date_created", TimeConversion::Webkit),
                used: row.time("date_last_used", TimeConversion::Webkit),
                uses: row.read("times_used"),
                refused: row.read("blacklisted_by_user"),
                browser: store.browser.clone(),
            }))
        })?;
    }
    Ok(())
}

#[derive(Record)]
#[record(
    id = "ios.web_form",
    label = "表单内容",
    title = "{value}",
    icon = "icons/form.svg"
)]
pub struct Form {
    #[field(label = "内容", key)]
    value: Option<String>,
    #[field(label = "字段", key)]
    name: Option<String>,
    #[field(label = "首次填写", timeline = "created")]
    created: Option<Timestamp>,
    #[field(label = "上次填写", timeline = "used")]
    used: Option<Timestamp>,
    #[field(label = "次数")]
    count: Option<i64>,
    #[field(label = "浏览器")]
    browser: String,
}

pub fn forms(run: &Run) -> Result<()> {
    for store in chromium(run, &["Web Data", "Account Web Data"], "autofill")? {
        let sql = "SELECT rowid AS pk, name, value, date_created, date_last_used, count
                   FROM autofill ORDER BY rowid";
        store.database.records(run, "autofill", sql, |row| {
            Ok(Some(Form {
                value: present(row.read("value")),
                name: present(row.read("name")),
                created: row.time("date_created", TimeConversion::Unix),
                used: row.time("date_last_used", TimeConversion::Unix),
                count: row.read("count"),
                browser: store.browser.clone(),
            }))
        })?;
    }
    Ok(())
}

#[derive(Record)]
#[record(
    id = "ios.web_site",
    label = "加载过的网站",
    title = "{domain}",
    icon = "icons/site.svg"
)]
pub struct Site {
    #[field(label = "网站", key)]
    domain: Option<String>,
    #[field(label = "上次加载", timeline = "accessed")]
    seen: Option<Timestamp>,
    #[field(label = "上次操作", timeline = "used")]
    touched: Option<Timestamp>,
    #[field(label = "应用", key)]
    app: Option<String>,
}

/// Sites any page of an app loaded something from. They stay when the history is
/// deleted.
pub fn sites(run: &Run) -> Result<()> {
    let containers = Containers::default();
    for database in Database::open_all(run, &libraries("WebKit/**/observations.db"))? {
        let app = containers.owner(run, database.path())?;
        let sql =
            "SELECT domainID AS pk, registrableDomain, lastSeen, mostRecentUserInteractionTime
                   FROM ObservedDomains ORDER BY domainID";
        database.records(run, "ObservedDomains", sql, |row| {
            let time = |column| row.time(column, TimeConversion::Unix);
            Ok(Some(Site {
                domain: present(row.read("registrableDomain")),
                seen: time("lastSeen"),
                // Earlier than the web, when the user did nothing there.
                touched: row
                    .read::<f64>("mostRecentUserInteractionTime")
                    .filter(|seconds| *seconds > 0.0)
                    .and_then(|_| time("mostRecentUserInteractionTime")),
                app: app.clone(),
            }))
        })?;
    }
    Ok(())
}
