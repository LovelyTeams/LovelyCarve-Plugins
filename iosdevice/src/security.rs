//! Secrets and rules of the device: the keychain and configuration profiles.

use lovelycarve_ios::{present, property_list, Dictionary, Keychain};
use lovelycarve_plugin::{Record, Result, Run, Timestamp, Value};

#[derive(Record)]
#[record(
    id = "ios.credential",
    label = "钥匙串密码",
    title = "{place} {account}",
    icon = "icons/credential.svg",
    group = "kind"
)]
pub struct Credential {
    #[field(
        label = "类型",
        kind = "enum",
        choices = "wifi=Wi-Fi,web=网站,mail=邮件与日历,bluetooth=蓝牙,app=应用"
    )]
    kind: &'static str,
    #[field(label = "位置", key)]
    place: Option<String>,
    #[field(label = "账号", key)]
    account: Option<String>,
    #[field(label = "密码")]
    secret: Option<String>,
    #[field(label = "所属应用", key)]
    app: Option<String>,
    #[field(label = "创建时间", timeline = "created")]
    created: Option<Timestamp>,
    #[field(label = "修改时间", timeline = "modified")]
    modified: Option<Timestamp>,
}

pub fn credentials(run: &Run) -> Result<()> {
    let Some(keychain) = Keychain::read(run)? else {
        return Ok(());
    };
    for item in keychain.items() {
        let text = |key| present(item.text(key));
        let (group, service, server) = (text("agrp"), text("svce"), text("srvr"));
        let service_name = service.as_deref().unwrap_or_default();
        let kind = if server.is_some() {
            "web"
        } else if service_name == "AirPort" {
            "wifi"
        } else if service_name.starts_with("com.apple.account.") {
            "mail"
        } else if group.as_deref() == Some("com.apple.bluetooth") {
            "bluetooth"
        } else {
            "app"
        };
        // Wi-Fi passwords are filed under the name of the network.
        let (place, account) = match kind {
            "wifi" => (text("acct"), None),
            _ => (server.or(service), text("acct")),
        };
        let credential = Credential {
            kind,
            place,
            account,
            secret: item.get("v_Data").and_then(secret),
            app: group,
            created: item.time("cdat"),
            modified: item.time("mdat"),
        };
        run.record(&credential)
            .source(keychain.source().clone())
            .emit()?;
    }
    Ok(())
}

/// A password as text; keys and other bytes in hexadecimal.
fn secret(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => present(text.as_str().map(str::to_owned)),
        Value::Binary(bytes) if bytes.is_empty() => None,
        Value::Binary(bytes) => match std::str::from_utf8(bytes) {
            Ok(text) if !text.contains(char::is_control) => Some(text.to_owned()),
            _ => Some(bytes.iter().map(|byte| format!("{byte:02x}")).collect()),
        },
        _ => None,
    }
}

#[derive(Record)]
#[record(
    id = "ios.profile",
    label = "配置描述文件",
    title = "{name}",
    icon = "icons/profile.svg"
)]
pub struct Profile {
    #[field(label = "名称")]
    name: Option<String>,
    #[field(label = "组织")]
    organization: Option<String>,
    #[field(label = "说明")]
    description: Option<String>,
    #[field(label = "安装时间", timeline = "install")]
    installed: Option<Timestamp>,
    #[field(label = "安装来源")]
    installer: Option<String>,
    #[field(label = "内容")]
    payloads: Vec<String>,
    #[field(label = "标识符", key)]
    identifier: Option<String>,
}

pub fn profiles(run: &Run) -> Result<()> {
    let view = run.require_view()?;
    let pattern =
        "private/var/containers/Shared/SystemGroup/*/Library/ConfigurationProfiles/profile-*.stub";
    for path in view.find(&[pattern])? {
        let Some(list) = property_list(run, &path)? else {
            continue;
        };
        let Some(profile) = Dictionary::of(list.value()) else {
            continue;
        };
        let text = |key| present(profile.text(key));
        let installer = profile.dictionary("InstallOptions");
        let record = Profile {
            name: text("PayloadDisplayName"),
            organization: text("PayloadOrganization"),
            description: text("PayloadDescription"),
            installed: profile.time("InstallDate"),
            installer: installer.and_then(|options| options.text("installedBy")),
            payloads: profile
                .dictionaries("PayloadContent")
                .filter_map(|payload| payload.text("PayloadType"))
                .collect(),
            identifier: text("PayloadIdentifier"),
        };
        run.record(&record).source(list.source().clone()).emit()?;
    }
    Ok(())
}
