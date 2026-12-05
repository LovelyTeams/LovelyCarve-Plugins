//! Accounts signed in on the device, and its SIM cards.

use lovelycarve_ios::{present, Database, HOME};
use lovelycarve_plugin::{Record, Result, Run, SqliteRow, TimeConversion, Timestamp};

#[derive(Record)]
#[record(
    id = "ios.account",
    label = "账号",
    title = "{username} ({kind})",
    icon = "icons/account.svg",
    group = "kind",
    account(id = "identifier", name = "username")
)]
pub struct Account {
    #[field(label = "类型")]
    kind: Option<String>,
    #[field(label = "用户名", key)]
    username: Option<String>,
    #[field(label = "说明")]
    description: Option<String>,
    #[field(label = "添加时间", timeline = "created")]
    added: Option<Timestamp>,
    #[field(label = "所属应用")]
    bundle: Option<String>,
    #[field(label = "账号标识", key, hidden)]
    identifier: Option<String>,
}

pub fn accounts(run: &Run) -> Result<()> {
    let path = format!("{HOME}/Library/Accounts/Accounts3.sqlite");
    let Some(database) = Database::open(run, &path)? else {
        return Ok(());
    };
    let sql = "SELECT a.Z_PK, a.ZDATE, a.ZUSERNAME, a.ZACCOUNTDESCRIPTION, a.ZIDENTIFIER,
                      a.ZOWNINGBUNDLEID, t.ZACCOUNTTYPEDESCRIPTION
               FROM ZACCOUNT a LEFT JOIN ZACCOUNTTYPE t ON t.Z_PK = a.ZACCOUNTTYPE
               ORDER BY a.ZDATE";
    database.rows(run, sql, |row| {
        run.record(&Account {
            kind: row.read("ZACCOUNTTYPEDESCRIPTION"),
            username: row.read("ZUSERNAME"),
            description: row.read("ZACCOUNTDESCRIPTION"),
            added: row.time("ZDATE", TimeConversion::MacAbsolute),
            bundle: row.read("ZOWNINGBUNDLEID"),
            identifier: row.read("ZIDENTIFIER"),
        })
        .source(database.row("ZACCOUNT", row.read("Z_PK")))
        .emit()
    })
}

#[derive(Record)]
#[record(
    id = "ios.sim",
    label = "SIM 卡",
    title = "{phone} {iccid}",
    icon = "icons/sim.svg"
)]
pub struct Sim {
    #[field(label = "手机号码", key)]
    phone: Option<String>,
    #[field(label = "ICCID", key)]
    iccid: Option<String>,
    #[field(label = "卡槽")]
    slot: Option<i64>,
    #[field(label = "最后更新", timeline = "modified")]
    updated: Option<Timestamp>,
}

pub fn sims(run: &Run) -> Result<()> {
    let path = "private/var/wireless/Library/Databases/CellularUsage.db";
    let Some(database) = Database::open(run, path)? else {
        return Ok(());
    };
    let sql = "SELECT rowid AS id, subscriber_mdn, subscriber_id, slot_id, last_update_time
               FROM subscriber_info ORDER BY rowid";
    database.rows(run, sql, |row| {
        run.record(&Sim {
            phone: row.read("subscriber_mdn"),
            iccid: row.read("subscriber_id"),
            slot: row.read("slot_id"),
            updated: row.time("last_update_time", TimeConversion::MacAbsolute),
        })
        .source(database.row("subscriber_info", row.read("id")))
        .emit()
    })
}

#[derive(Record)]
#[record(
    id = "ios.account_device",
    label = "Apple 账户设备",
    title = "{name}",
    icon = "icons/account_device.svg",
    deleted = "removed"
)]
pub struct AccountDevice {
    #[field(label = "名称")]
    name: Option<String>,
    #[field(label = "型号")]
    model: Option<String>,
    #[field(label = "系统")]
    system: Option<String>,
    #[field(label = "序列号")]
    serial: Option<String>,
    #[field(label = "更新时间", timeline = "modified")]
    updated: Option<Timestamp>,
    #[field(label = "移除时间", timeline = "deleted")]
    removed_at: Option<Timestamp>,
    #[field(label = "已移除", hidden)]
    removed: bool,
    #[field(label = "设备标识", key, hidden)]
    id: Option<String>,
}

/// The devices signed in to the Apple Account, as two-factor authentication knows them.
pub fn devices(run: &Run) -> Result<()> {
    let path = format!("{HOME}/Library/Application Support/com.apple.akd/devicelist.db");
    let Some(database) = Database::open(run, &path)? else {
        return Ok(());
    };
    for (table, sql) in [
        (
            "device_list",
            "SELECT rowid AS pk, name, model, trim(coalesce(os, '') || ' ' || coalesce(os_version, '')) AS system,
                    serial_number, last_updated_date AS updated, mid, NULL AS removed
             FROM device_list ORDER BY rowid",
        ),
        (
            "deleted_device_list",
            "SELECT rowid AS pk, NULL AS name, NULL AS model, NULL AS system, NULL AS serial_number,
                    last_updated_date AS updated, mid, deleted_date AS removed
             FROM deleted_device_list ORDER BY rowid",
        ),
    ] {
        if !database.has_table(table)? {
            continue;
        }
        database.records(run, table, sql, |row| {
            Ok(Some(AccountDevice {
                name: present(row.read("name")),
                model: present(row.read("model")),
                system: present(row.read("system")),
                serial: present(row.read("serial_number")),
                updated: date(row, "updated"),
                removed_at: date(row, "removed"),
                removed: table == "deleted_device_list",
                id: row.read("mid"),
            }))
        })?;
    }
    Ok(())
}

/// A date of the list: text, or a number of seconds.
fn date(row: &SqliteRow, column: &str) -> Option<Timestamp> {
    row.read::<String>(column)
        .and_then(|text| Timestamp::parse(&text))
        .or_else(|| row.time(column, TimeConversion::Unix))
}
