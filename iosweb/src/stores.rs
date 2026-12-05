//! Where each browser keeps its databases.

use lovelycarve_ios::{Containers, Database, APPS, GROUPS, HOME};
use lovelycarve_plugin::{Result, Run, SqliteRow, TimeConversion, Timestamp};

/// A database of a browser.
pub struct Store {
    pub database: Database,
    pub browser: String,
    pub profile: Option<String>,
}

/// The libraries that can hold `file` of a web view: the user's, those of apps and
/// extensions, and the one an app has for the Safari pages it shows.
pub fn libraries(file: &str) -> [String; 4] {
    [
        format!("{HOME}/Library/{file}"),
        format!("{APPS}/*/Library/{file}"),
        format!("{APPS}/*/SystemData/*/Library/{file}"),
        format!("{HOME}/Containers/Data/PluginKitPlugin/*/Library/{file}"),
    ]
}

/// The directories Safari keeps its data in: the user's library, or the app's
/// own container since iOS 13; each has one more per profile.
pub fn safari_places(name: &str) -> [String; 4] {
    [
        format!("{HOME}/Library/Safari/{name}"),
        format!("{HOME}/Library/Safari/Profiles/*/{name}"),
        format!("{APPS}/*/Library/Safari/{name}"),
        format!("{APPS}/*/Library/Safari/Profiles/*/{name}"),
    ]
}

/// Safari's databases called `name`.
pub fn safari(run: &Run, name: &str) -> Result<Vec<Store>> {
    let places = safari_places(name);
    let databases = Database::open_all(run, &places.each_ref().map(String::as_str))?;
    Ok(databases
        .into_iter()
        .map(|database| Store {
            profile: database
                .path()
                .split_once("/Profiles/")
                .and_then(|(_, rest)| rest.split('/').next())
                .map(str::to_owned),
            browser: "Safari".to_owned(),
            database,
        })
        .collect())
}

/// The places of `names` in the profiles of browsers built on Chromium:
/// `<vendor>/<browser>/<profile>` or `<browser>/<profile>` in an app's support
/// directory.
pub fn chromium_places(names: &[&str]) -> Vec<String> {
    let support = format!("{APPS}/*/Library/Application Support");
    let places =
        |name: &&str| ["*/*", "*/*/*"].map(|profile| format!("{support}/{profile}/{name}"));
    names.iter().flat_map(places).collect()
}

/// The browser and the profile a Chromium path belongs to.
pub fn chromium_profile(path: &str) -> Option<(String, String)> {
    let mut parts = path
        .split_once("/Application Support/")?
        .1
        .rsplit('/')
        .skip(1);
    let profile = parts.next()?.to_owned();
    Some((parts.next()?.to_owned(), profile))
}

/// The databases `names` of browsers built on Chromium, which have `table`.
pub fn chromium(run: &Run, names: &[&str], table: &str) -> Result<Vec<Store>> {
    let mut places = chromium_places(names);
    // Some browsers have no profiles.
    places.extend(
        names
            .iter()
            .map(|name| format!("{APPS}/*/Library/Application Support/{name}")),
    );
    let mut stores = Vec::new();
    for database in Database::open_all(run, &places)? {
        // Other apps have files of this name.
        if !database.has_table(table)? {
            continue;
        }
        let (browser, profile) = match chromium_profile(database.path()) {
            Some((browser, profile)) => (browser, Some(profile)),
            None => {
                let app = Containers::default().owner(run, database.path())?;
                (app.unwrap_or_default(), None)
            }
        };
        stores.push(Store {
            database,
            browser,
            profile,
        });
    }
    Ok(stores)
}

/// Firefox's databases of visits and bookmarks.
pub fn firefox(run: &Run) -> Result<Vec<Store>> {
    let place = format!("{GROUPS}/*/profile.profile/places.db");
    Ok(Database::open_all(run, &[&place])?
        .into_iter()
        .map(|database| Store {
            database,
            browser: "Firefox".to_owned(),
            profile: None,
        })
        .collect())
}

/// A time of Safari: seconds since 2001, or since 1970 in some versions.
pub fn safari_time(row: &SqliteRow, column: &str) -> Option<Timestamp> {
    let seconds: f64 = row.read(column)?;
    if seconds > 978_307_200.0 {
        TimeConversion::Unix.read(seconds)
    } else {
        TimeConversion::MacAbsolute.read(seconds)
    }
}
