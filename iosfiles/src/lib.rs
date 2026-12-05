//! Files of cloud drives on an iOS device, one analyzer for each drive. The
//! category tells the drive.

mod drives;

use lovelycarve_ios::{analyzer, Code};
use lovelycarve_plugin::{export_plugin, Plugin};

/// Identifier, name and code of each drive. The identifier is also the category its
/// results are listed under (`locales/`).
const DRIVES: &[(&str, &str, Code)] = &[
    ("icloud", "iCloud 云盘", drives::icloud),
    ("google_drive", "Google 云端硬盘", drives::google_drive),
    ("onedrive", "OneDrive", drives::onedrive),
    ("box", "Box", drives::box_files),
    ("baidu", "百度网盘与 TeraBox", drives::baidu),
];

fn plugin() -> Plugin {
    let plugin = Plugin::new("org.lovelycarve.iosfiles")
        .name("iOS云盘")
        .description(
            "iPhone 与 iPad 上 iCloud 云盘、百度网盘、Google 云端硬盘、OneDrive 与 Box 中的文件",
        )
        .publisher("LovelyTeams")
        .memory("1GiB")
        .uses("sqlite@1")
        .icon(include_str!("../icons/plugin.svg"));
    DRIVES.iter().fold(plugin, |plugin, (id, label, code)| {
        plugin.analyzer(
            analyzer(id, label, *code)
                .category(*id)
                .emits::<drives::CloudFile>(),
        )
    })
}

export_plugin!(plugin);

#[cfg(test)]
mod tests;
