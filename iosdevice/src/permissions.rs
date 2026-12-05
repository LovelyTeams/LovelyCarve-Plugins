//! What the user allowed each app to access.

use lovelycarve_ios::{Database, HOME};
use lovelycarve_plugin::{Record, Result, Run, TimeConversion, Timestamp};

#[derive(Record)]
#[record(
    id = "ios.permission",
    label = "应用权限",
    title = "{app}: {service}",
    icon = "icons/permission.svg",
    group = "service"
)]
pub struct Permission {
    #[field(label = "应用", key)]
    app: Option<String>,
    #[field(label = "权限", key)]
    service: Option<String>,
    #[field(
        label = "结果",
        kind = "enum",
        choices = "denied=拒绝,unknown=未知,allowed=允许,limited=部分允许"
    )]
    access: Option<&'static str>,
    #[field(label = "最后修改", timeline = "modified")]
    modified: Option<Timestamp>,
    #[field(label = "询问次数")]
    prompts: Option<i64>,
}

pub fn run(run: &Run) -> Result<()> {
    let path = format!("{HOME}/Library/TCC/TCC.db");
    let Some(database) = Database::open(run, &path)? else {
        return Ok(());
    };
    let sql =
        "SELECT rowid AS id, client, service, auth_value, allowed, last_modified, prompt_count
               FROM access ORDER BY client, rowid";
    database.rows(run, sql, |row| {
        // `allowed` is the flag older versions keep instead.
        let access = match (row.read::<i64>("auth_value"), row.read::<i64>("allowed")) {
            (Some(0), _) | (None, Some(0)) => Some("denied"),
            (Some(1), _) => Some("unknown"),
            (Some(2), _) | (None, Some(_)) => Some("allowed"),
            (Some(3), _) => Some("limited"),
            (Some(_), _) | (None, None) => None,
        };
        run.record(&Permission {
            app: row.read("client"),
            service: row
                .read::<String>("service")
                .map(|service| service.trim_start_matches("kTCCService").to_owned()),
            access,
            modified: row.time("last_modified", TimeConversion::Unix),
            prompts: row.read("prompt_count"),
        })
        .source(database.row("access", row.read("id")))
        .emit()
    })
}
