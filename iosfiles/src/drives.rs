//! Cloud drives: the files an account has there, on the device or not.

use std::collections::HashMap;

use lovelycarve_ios::{places, present, unix_time, Database, APPS, GROUPS, HOME};
use lovelycarve_plugin::{FileLocation, Record, Result, Run, SqliteRow, Timestamp};

#[derive(Default, Record)]
#[record(
    id = "ios.cloud_file",
    label = "云端文件",
    title = "{name}",
    icon = "icons/cloud_file.svg",
    deleted = "deleted"
)]
pub struct CloudFile {
    #[field(label = "名称")]
    name: Option<String>,
    #[field(label = "文件夹")]
    folder: Option<String>,
    #[field(label = "大小", kind = "size")]
    size: Option<i64>,
    #[field(label = "创建时间", timeline = "created")]
    created: Option<Timestamp>,
    #[field(label = "修改时间", timeline = "modified")]
    modified: Option<Timestamp>,
    #[field(label = "上次打开", timeline = "accessed")]
    opened: Option<Timestamp>,
    #[field(label = "所有者或设备")]
    owner: Option<String>,
    #[field(label = "本机文件")]
    local: Option<FileLocation>,
    #[field(label = "已共享")]
    shared: Option<bool>,
    #[field(label = "已删除", hidden)]
    deleted: bool,
    #[field(label = "文件标识", key, hidden)]
    id: Option<String>,
}

impl CloudFile {
    /// The columns named after the fields.
    fn of(row: &SqliteRow) -> Self {
        Self {
            name: present(row.read("name")),
            folder: present(row.read("folder")),
            size: row.read("size"),
            created: unix_time(row, "created"),
            modified: unix_time(row, "modified"),
            opened: unix_time(row, "opened"),
            owner: present(row.read("owner")),
            local: None,
            shared: row.read("shared"),
            deleted: row.read("deleted").unwrap_or_default(),
            id: row.read("id"),
        }
    }
}

/// Where items are: names and parents by identifier.
#[derive(Default)]
struct Folders(HashMap<String, (Option<String>, String)>);

impl Folders {
    /// Reads `id`, `parent` and `name` of every item.
    fn read(run: &Run, database: &Database, sql: &str) -> Result<Self> {
        let mut folders = HashMap::new();
        database.rows(run, sql, |row| {
            if let (Some(id), Some(name)) = (row.read("id"), present(row.read("name"))) {
                folders.insert(id, (row.read("parent"), name));
            }
            Ok(())
        })?;
        Ok(Self(folders))
    }

    /// The names from the top down to folder `id`.
    fn path(&self, id: Option<String>) -> Option<String> {
        let mut names = Vec::new();
        let mut next = id.as_ref();
        while let Some((parent, name)) = next.and_then(|id| self.0.get(id)) {
            names.push(name.as_str());
            // A damaged database may loop.
            if names.len() > 64 {
                break;
            }
            next = parent.as_ref();
        }
        names.reverse();
        present(Some(names.join("/")))
    }
}

pub fn icloud(run: &Run) -> Result<()> {
    let view = run.require_view()?;
    let directory = format!("{HOME}/Library/Application Support/CloudDocs/session/db");
    let Some(database) = Database::open(run, &format!("{directory}/client.db"))? else {
        return Ok(());
    };
    let mut devices: HashMap<String, String> = HashMap::new();
    if let Some(server) = Database::open(run, &format!("{directory}/server.db"))? {
        server.rows(run, "SELECT key, name FROM devices", |row| {
            if let (Some(key), Some(name)) = (row.read("key"), row.read("name")) {
                devices.insert(key, name);
            }
            Ok(())
        })?;
    }
    let sql = "SELECT hex(item_id) AS id, hex(item_parent_id) AS parent, item_filename AS name
               FROM client_items WHERE item_type <> 1";
    let folders = Folders::read(run, &database, sql)?;
    let sql = "SELECT i.rowid AS pk, hex(i.item_id) AS id, i.item_filename AS name, i.version_size AS size,
                      i.item_birthtime AS created, i.version_mtime AS modified,
                      i.item_lastusedtime AS opened, i.item_sharing_options > 4 AS shared,
                      i.item_trash_put_back_path IS NOT NULL AS deleted,
                      hex(i.item_parent_id) AS parent, i.version_device AS device, l.app_library_name AS library
               FROM client_items i LEFT JOIN app_libraries l ON l.rowid = i.app_library_rowid
               WHERE i.item_type = 1 ORDER BY i.rowid";
    database.records(run, "client_items", sql, |row| {
        let mut file = CloudFile::of(row);
        let library: Option<String> = row.read("library");
        let folder = folders.path(row.read("parent"));
        let device: Option<String> = row.read("device");
        file.owner = device.and_then(|device| devices.get(&device).cloned());
        if let (Some(library), Some(name)) = (&library, &file.name) {
            // Directories of the device spell identifiers with tildes.
            let root = format!(
                "{HOME}/Library/Mobile Documents/{}",
                library.replace('.', "~")
            );
            let inside = match &folder {
                Some(folder) => format!("{folder}/{name}"),
                None => name.clone(),
            };
            file.local = match view.file(&format!("{root}/{inside}"))? {
                Some(local) => Some(local),
                None => view.file(&format!("{root}/Documents/{inside}"))?,
            };
        }
        file.folder = lovelycarve_ios::joined([library, folder], "/");
        Ok(Some(file))
    })
}

pub fn google_drive(run: &Run) -> Result<()> {
    let patterns = [format!(
        "{APPS}/*/Documents/drivekit/users/*/*cello/cello.db"
    )];
    for database in Database::open_all(run, &patterns)? {
        let sql = "SELECT i.stable_id AS id, p.parent_stable_id AS parent, i.title AS name
                   FROM items i LEFT JOIN stable_parents p ON p.item_stable_id = i.stable_id
                   WHERE i.is_folder = 1";
        let folders = Folders::read(run, &database, sql)?;
        let sql = "SELECT i.rowid AS pk, i.id, i.title AS name, i.quota_bytes AS size, i.created_date AS created,
                          i.modified_date AS modified, i.viewed_by_me_date AS opened,
                          i.shared_with_me_date IS NOT NULL AS shared, i.trashed AS deleted,
                          p.parent_stable_id AS parent
                   FROM items i LEFT JOIN stable_parents p ON p.item_stable_id = i.stable_id
                   WHERE i.is_folder IS NOT 1 ORDER BY i.rowid";
        database.records(run, "items", sql, |row| {
            Ok(Some(CloudFile {
                folder: folders.path(row.read("parent")),
                ..CloudFile::of(row)
            }))
        })?;
    }
    Ok(())
}

pub fn onedrive(run: &Run) -> Result<()> {
    for database in Database::open_all(run, &places("DatabaseQt/QTMetadata.db"))? {
        let sql = "SELECT resourceId AS id, parentRid AS parent, name FROM items";
        let folders = Folders::read(run, &database, sql)?;
        // Folders are type 32.
        let sql = "SELECT rowid AS pk, resourceId AS id, name || coalesce(extension, '') AS name, size,
                          creationDate AS created, modifiedDateOnClient AS modified, lastAccess AS opened,
                          ownerName AS owner, dateShared > 0 AS shared, deletedState > 0 AS deleted,
                          parentRid AS parent
                   FROM items WHERE itemType IS NOT 32 ORDER BY rowid";
        database.records(run, "items", sql, |row| {
            Ok(Some(CloudFile {
                folder: folders.path(row.read("parent")),
                ..CloudFile::of(row)
            }))
        })?;
    }
    Ok(())
}

pub fn box_files(run: &Run) -> Result<()> {
    let patterns = [format!("{GROUPS}/*/Documents/db/Item.db")];
    for database in Database::open_all(run, &patterns)? {
        let sql = "SELECT modelID AS id, parentID AS parent, name FROM items";
        let folders = Folders::read(run, &database, sql)?;
        let sql = "SELECT rowid AS pk, modelID AS id, name, parentID AS parent,
                          json_extract(jsonData, '$.size') AS size,
                          json_extract(jsonData, '$.content_created_at') AS created,
                          json_extract(jsonData, '$.content_modified_at') AS modified,
                          json_extract(jsonData, '$.owned_by.name') AS owner,
                          json_extract(jsonData, '$.shared_link.url') IS NOT NULL AS shared
                   FROM items WHERE type = 'file' ORDER BY rowid";
        database.records(run, "items", sql, |row| {
            Ok(Some(CloudFile {
                folder: folders.path(row.read("parent")),
                ..CloudFile::of(row)
            }))
        })?;
    }
    Ok(())
}

/// Baidu Netdisk and TeraBox, its sister abroad.
pub fn baidu(run: &Run) -> Result<()> {
    for database in Database::open_all(run, &places("netdisk.sqlite"))? {
        let sql =
            "SELECT rowid AS pk, fid AS id, file_name AS name, server_full_path, file_size AS size,
                          ctime AS created, mtime AS modified, is_shared AS shared
                   FROM cachefilelist WHERE isdir IS NOT 1 ORDER BY rowid";
        database.records(run, "cachefilelist", sql, |row| {
            let path: String = row.read("server_full_path").unwrap_or_default();
            let folder = path.rsplit_once('/').map(|(folder, _)| folder.to_owned());
            Ok(Some(CloudFile {
                folder: present(folder),
                ..CloudFile::of(row)
            }))
        })?;
    }
    Ok(())
}
