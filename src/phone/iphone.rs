//! iPhone backups made by Finder (macOS) or iTunes / Apple Devices (Windows).
//!
//! A backup is one folder per device. Its files are stored under their
//! SHA-1 names (`ab/ab12…`); `Manifest.db`, an SQLite database, maps each
//! one back to its domain ("CameraRollDomain") and path on the phone
//! ("Media/DCIM/100APPLE/IMG_0001.HEIC"). The Photos library database in
//! the backup says which photos are in Recently Deleted.
//!
//! In an encrypted backup every file, Manifest.db included, has its own key
//! (see `keybag`).

use std::collections::HashSet;
use std::fmt;
use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};

use plist::{Dictionary, Value as Plist};

use crate::fs::Modified;
use crate::phone::keybag::{self, Key, Keys};
use crate::phone::messages::{self, Message};
use crate::phone::whatsapp;
use crate::sqlite::{Database, Table};

#[derive(Clone, Debug, PartialEq)]
pub struct Backup {
    pub path: PathBuf,
    pub device: String,
    pub model: String,
    pub date: Option<Modified>,
    pub encrypted: bool,
    /// What the user typed to open an encrypted backup.
    pub password: Password,
}

/// A backup's password. Its debug text leaves it out, so it can't end up in a
/// log by accident.
#[derive(Clone, Default, PartialEq)]
pub struct Password(pub String);

impl fmt::Debug for Password {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("Password(\u{2026})")
    }
}

/// A file in a backup worth recovering.
#[derive(Clone, Debug, PartialEq)]
pub struct BackupFile {
    /// Where the backup keeps it.
    pub stored: PathBuf,
    pub name: String,
    /// Where it lives conceptually: "/Camera Roll/100APPLE", "/Messages", ...
    pub folder: String,
    pub size: u64,
    pub modified: Option<Modified>,
    pub recently_deleted: bool,
    /// What it's encrypted with, in an encrypted backup.
    key: Option<Key>,
}

impl BackupFile {
    /// Saves a readable copy at `path`. False if the backup's copy was cut
    /// short. No half-written file is left behind after an error.
    pub fn save(&self, path: &Path) -> io::Result<bool> {
        self.write(path).inspect_err(|_| {
            let _ = std::fs::remove_file(path);
        })
    }

    fn write(&self, path: &Path) -> io::Result<bool> {
        let Some(key) = &self.key else {
            std::fs::copy(&self.stored, path)?;
            return Ok(true);
        };
        let mut from = File::open(&self.stored)?;
        let written = keybag::decrypt(key, &mut from, &mut File::create(path)?, self.size)?;
        Ok(written == self.size)
    }
}

/// Where each platform's backup software keeps backups.
pub fn backup_folders() -> Vec<PathBuf> {
    let Some(home) = std::env::home_dir() else {
        return Vec::new();
    };
    if cfg!(target_os = "macos") {
        vec![home.join("Library/Application Support/MobileSync/Backup")]
    } else if cfg!(windows) {
        // Where the Microsoft Store version keeps them.
        let mut folders = vec![home.join("Apple").join("MobileSync").join("Backup")];
        if let Some(appdata) = std::env::var_os("APPDATA") {
            folders.push(
                PathBuf::from(appdata)
                    .join("Apple Computer")
                    .join("MobileSync")
                    .join("Backup"),
            );
        }
        folders
    } else {
        Vec::new()
    }
}

/// All backups in `folders`, newest first. macOS protects its backup folder:
/// without Full Disk Access this fails with `PermissionDenied`.
pub fn find_backups(folders: &[PathBuf]) -> io::Result<Vec<Backup>> {
    let mut backups = Vec::new();
    for folder in folders {
        let entries = match std::fs::read_dir(folder) {
            Ok(entries) => entries,
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e),
        };
        backups.extend(entries.flatten().filter_map(|e| read_backup(&e.path())));
    }
    backups.sort_by_key(|b| std::cmp::Reverse(b.date.map(|d| d.local().to_unix())));
    Ok(backups)
}

fn read_backup(dir: &Path) -> Option<Backup> {
    let info = Plist::from_file(dir.join("Info.plist"))
        .ok()?
        .into_dictionary()?;
    let manifest = Plist::from_file(dir.join("Manifest.plist"))
        .ok()
        .and_then(Plist::into_dictionary);
    let text =
        |d: &Dictionary, key: &str| d.get(key).and_then(Plist::as_string).map(str::to_string);
    let date = info
        .get("Last Backup Date")
        .and_then(Plist::as_date)
        .and_then(|d| {
            let since = std::time::SystemTime::from(d)
                .duration_since(std::time::UNIX_EPOCH)
                .ok()?;
            Some(Modified::Utc(since.as_secs() as i64))
        });
    Some(Backup {
        path: dir.to_path_buf(),
        device: text(&info, "Device Name")
            .or_else(|| text(&info, "Display Name"))
            .unwrap_or_else(|| "iPhone".into()),
        model: text(&info, "Product Name").unwrap_or_default(),
        date,
        encrypted: manifest
            .as_ref()
            .and_then(|m| m.get("IsEncrypted"))
            .and_then(Plist::as_boolean)
            .unwrap_or(false),
        password: Password::default(),
    })
}

/// What we recover, by domain and path prefix, and the folder it goes in.
const WHATSAPP_DOMAIN: &str = "AppDomainGroup-group.net.whatsapp.WhatsApp.shared";
const KINDS: &[(&str, &str, &str)] = &[
    ("CameraRollDomain", "Media/DCIM/", "/Camera Roll"),
    ("MediaDomain", "Library/SMS/Attachments/", "/Messages"),
    (WHATSAPP_DOMAIN, "Message/Media/", "/WhatsApp"),
];
const PHOTOS_LIBRARY: &str = "Media/PhotoData/Photos.sqlite";
const MESSAGES_DB: &str = "Library/SMS/sms.db";
const WHATSAPP_DB: &str = "ChatStorage.sqlite";

/// An open backup: its file list, from Manifest.db's Files table.
pub struct Manifest {
    folder: PathBuf,
    /// Only in an encrypted backup.
    keys: Option<Keys>,
    table: Table,
    id: usize,
    domain: usize,
    path: usize,
    flags: usize,
    meta: usize,
}

impl Manifest {
    /// Opens a backup, with its password if it's encrypted. That takes a few
    /// seconds.
    pub fn open(backup: &Backup) -> io::Result<Self> {
        let mut database = std::fs::read(backup.path.join("Manifest.db"))?;
        let mut keys = None;
        if backup.encrypted {
            let (unlocked, database_key) = unlock(backup)?;
            // Before iOS 10.2, Manifest.db itself wasn't encrypted.
            if let Some(key) = database_key {
                database = decrypt_all(&key, &database, database.len() as u64)?;
            }
            keys = Some(unlocked);
        }
        let table = Database::open(database)?.table("Files")?;
        let [id, domain, path, flags, meta] = ["fileID", "domain", "relativePath", "flags", "file"]
            .map(|c| {
                table.column(c).ok_or_else(|| {
                    io::Error::new(
                        io::ErrorKind::InvalidData,
                        format!("Manifest.db has no {c} column"),
                    )
                })
            });
        Ok(Self {
            folder: backup.path.clone(),
            keys,
            table,
            id: id?,
            domain: domain?,
            path: path?,
            flags: flags?,
            meta: meta?,
        })
    }

    /// Where the backup stores a file, by its SHA-1 name.
    fn stored(&self, file_id: &str) -> PathBuf {
        self.folder
            .join(file_id.get(..2).unwrap_or(""))
            .join(file_id)
    }

    /// The contents of the file at `path` in `domain`, if the backup has it.
    fn read(&self, domain: &str, path: &str) -> Option<Vec<u8>> {
        let row = self.table.rows.iter().find(|r| {
            r[self.domain].as_text() == Some(domain) && r[self.path].as_text() == Some(path)
        })?;
        let bytes = std::fs::read(self.stored(row[self.id].as_text()?)).ok()?;
        let Some(keys) = &self.keys else {
            return Some(bytes);
        };
        let metadata = file_metadata(row[self.meta].as_blob()?);
        let key = keys.file_key(&metadata.key?)?;
        decrypt_all(&key, &bytes, metadata.size?).ok()
    }

    /// The database at `path` in `domain`, and its write-ahead log.
    fn read_database(&self, domain: &str, path: &str) -> Option<(Vec<u8>, Option<Vec<u8>>)> {
        let wal = self.read(domain, &format!("{path}-wal"));
        Some((self.read(domain, path)?, wal))
    }

    /// The photos, videos and attachments in the backup.
    pub fn files(&self) -> Vec<BackupFile> {
        // Which Camera Roll files are in Recently Deleted.
        let trashed = self
            .read_database("CameraRollDomain", PHOTOS_LIBRARY)
            .map(|(db, wal)| recently_deleted_in(db, wal.as_deref()))
            .unwrap_or_default();

        let mut files = Vec::new();
        for row in &self.table.rows {
            let (Some(file_id), Some(row_domain), Some(row_path)) = (
                row[self.id].as_text(),
                row[self.domain].as_text(),
                row[self.path].as_text(),
            ) else {
                continue;
            };
            if row[self.flags].as_int() != Some(1) {
                continue; // folders and links
            }
            let Some(&(_, prefix, folder)) = KINDS
                .iter()
                .find(|(d, p, _)| *d == row_domain && row_path.starts_with(p))
            else {
                continue;
            };
            let name = row_path.rsplit('/').next().unwrap_or(row_path).to_string();
            if name.starts_with('.') {
                continue;
            }
            // Camera Roll keeps its subfolders (100APPLE, ...); attachments are flattened.
            let folder = match row_domain {
                "CameraRollDomain" => {
                    let inside = row_path[prefix.len()..]
                        .rsplit_once('/')
                        .map_or("", |(dir, _)| dir);
                    if inside.is_empty() {
                        folder.to_string()
                    } else {
                        format!("{folder}/{inside}")
                    }
                }
                _ => folder.to_string(),
            };
            let stored = self.stored(file_id);
            let metadata = row[self.meta]
                .as_blob()
                .map(file_metadata)
                .unwrap_or_default();
            let key = match &self.keys {
                None => None,
                Some(keys) => match metadata.key.and_then(|key| keys.file_key(&key)) {
                    Some(key) => Some(key),
                    None => continue, // locked to the phone itself
                },
            };
            let size = metadata
                .size
                .or_else(|| std::fs::metadata(&stored).ok().map(|m| m.len()))
                .unwrap_or(0);
            files.push(BackupFile {
                recently_deleted: row_domain == "CameraRollDomain"
                    && trashed.contains(row_path.trim_start_matches("Media/")),
                stored,
                name,
                folder,
                size,
                modified: metadata.modified,
                key,
            });
        }
        files
    }

    /// Deleted messages from the backup's Messages database, oldest first.
    /// A backup without one has none.
    pub fn deleted_messages(&self) -> io::Result<Vec<Message>> {
        match self.read_database("HomeDomain", MESSAGES_DB) {
            Some((db, wal)) => messages::deleted_messages(db, wal.as_deref()),
            None => Ok(Vec::new()),
        }
    }

    /// The same from WhatsApp's database.
    pub fn deleted_whatsapp_messages(&self) -> io::Result<Vec<Message>> {
        match self.read_database(WHATSAPP_DOMAIN, WHATSAPP_DB) {
            Some((db, wal)) => whatsapp::deleted_messages(db, wal.as_deref()),
            None => Ok(Vec::new()),
        }
    }
}

/// An encrypted backup's keys, and the one for Manifest.db if it has one.
fn unlock(backup: &Backup) -> io::Result<(Keys, Option<Key>)> {
    let invalid = |what: &str| io::Error::new(io::ErrorKind::InvalidData, what.to_string());
    let manifest = Plist::from_file(backup.path.join("Manifest.plist"))
        .ok()
        .and_then(Plist::into_dictionary)
        .ok_or_else(|| invalid("Manifest.plist can\u{2019}t be read."))?;
    let data = |key: &str| manifest.get(key).and_then(Plist::as_data);
    let keybag = data("BackupKeyBag").ok_or_else(|| invalid("This backup has no keys."))?;
    let keys = Keys::unlock(keybag, &backup.password.0)?;
    let database_key =
        match data("ManifestKey") {
            Some(stored) => Some(keys.file_key(stored).ok_or_else(|| {
                invalid("This backup\u{2019}s file list can\u{2019}t be unlocked.")
            })?),
            None => None,
        };
    Ok((keys, database_key))
}

fn decrypt_all(key: &Key, mut bytes: &[u8], size: u64) -> io::Result<Vec<u8>> {
    let mut out = Vec::new();
    keybag::decrypt(key, &mut bytes, &mut out, size)?;
    Ok(out)
}

/// What a backup records about a file.
#[derive(Default)]
struct Metadata {
    size: Option<u64>,
    modified: Option<Modified>,
    /// Its wrapped key, in an encrypted backup.
    key: Option<Vec<u8>>,
}

/// Reads a file's archived metadata: an NSKeyedArchiver property list whose
/// second object is the file record.
fn file_metadata(blob: &[u8]) -> Metadata {
    let objects = Plist::from_reader(io::Cursor::new(blob))
        .ok()
        .and_then(Plist::into_dictionary)
        .and_then(|mut archive| archive.remove("$objects"))
        .and_then(Plist::into_array)
        .unwrap_or_default();
    let Some(record) = objects.get(1).and_then(Plist::as_dictionary) else {
        return Metadata::default();
    };
    let number = |key: &str| {
        record.get(key).and_then(|v| {
            v.as_unsigned_integer()
                .or_else(|| v.as_signed_integer().map(|n| n as u64))
        })
    };
    // The key is an object of its own, which the record points to.
    let key = record
        .get("EncryptionKey")
        .and_then(Plist::as_uid)
        .and_then(|uid| objects.get(usize::try_from(uid.get()).ok()?))
        .and_then(Plist::as_dictionary)
        .and_then(|object| object.get("NS.data"))
        .and_then(Plist::as_data);
    Metadata {
        size: number("Size"),
        modified: number("LastModified").map(|t| Modified::Utc(t as i64)),
        key: key.map(<[u8]>::to_vec),
    }
}

/// Paths ("DCIM/100APPLE/IMG_0002.JPG") of photos in Recently Deleted,
/// from the Photos library database and its write-ahead log.
pub(crate) fn recently_deleted_in(photos_library: Vec<u8>, wal: Option<&[u8]>) -> HashSet<String> {
    let table = Database::open_with_wal(photos_library, wal)
        .ok()
        // The table was called ZGENERICASSET before iOS 14.
        .and_then(|db| {
            db.table("ZASSET")
                .or_else(|_| db.table("ZGENERICASSET"))
                .ok()
        });
    let Some(table) = table else {
        return HashSet::new();
    };
    trashed_paths(&table)
}

fn trashed_paths(table: &Table) -> HashSet<String> {
    let (Some(state), Some(dir), Some(name)) = (
        table.column("ZTRASHEDSTATE"),
        table.column("ZDIRECTORY"),
        table.column("ZFILENAME"),
    ) else {
        return HashSet::new();
    };
    table
        .rows
        .iter()
        .filter(|r| r[state].as_int() == Some(1))
        .filter_map(|r| Some(format!("{}/{}", r[dir].as_text()?, r[name].as_text()?)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixtures() -> PathBuf {
        PathBuf::from(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/testdata/iphone-backups"
        ))
    }

    #[test]
    fn finds_backups_and_notes_encrypted_ones() {
        let backups = find_backups(&[fixtures(), fixtures().join("missing")]).unwrap();
        assert_eq!(backups.len(), 2);
        assert!(
            backups
                .iter()
                .all(|b| b.device == "Test iPhone" && b.model == "iPhone 15")
        );
        assert_eq!(backups.iter().filter(|b| b.encrypted).count(), 1);
        let date = backups[0].date.unwrap();
        assert_eq!(date, Modified::Utc(1_793_736_900)); // 3 Nov 2026 20:15 UTC
    }

    #[test]
    fn lists_photos_attachments_and_recently_deleted() {
        let backup = read_backup(&fixtures().join("00008110-000A1B2C3D4E5F6A")).unwrap();
        let mut files = Manifest::open(&backup).unwrap().files();
        files.sort_by(|a, b| (&a.folder, &a.name).cmp(&(&b.folder, &b.name)));
        let summary: Vec<_> = files
            .iter()
            .map(|f| {
                (
                    f.folder.as_str(),
                    f.name.as_str(),
                    f.size,
                    f.recently_deleted,
                )
            })
            .collect();
        assert_eq!(
            summary,
            [
                ("/Camera Roll/100APPLE", "IMG_0001.JPG", 94_978, false),
                ("/Camera Roll/100APPLE", "IMG_0002.JPG", 42_355, true),
                ("/Messages", "Menu.pdf", 48, false),
                ("/WhatsApp", "9f8e2d1c.jpg", 42_355, false),
            ]
        );
        assert!(
            files
                .iter()
                .all(|f| f.stored.exists() && f.modified == Some(Modified::Utc(1_793_990_100)))
        );
    }

    #[test]
    fn deleted_messages_from_free_space_and_recently_deleted() {
        let backup = read_backup(&fixtures().join("00008110-000A1B2C3D4E5F6A")).unwrap();
        let found = Manifest::open(&backup).unwrap().deleted_messages().unwrap();
        let summary: Vec<_> = found
            .iter()
            .map(|m| {
                (
                    m.text.as_str(),
                    m.contact.as_deref().unwrap(),
                    m.from_me,
                    m.recently_deleted,
                )
            })
            .collect();
        assert_eq!(
            summary,
            [
                ("The door code is 4512", "+447700900123", false, false),
                ("Happy birthday! 🎂", "friend@example.com", false, false), // from attributedBody
                ("Running late, sorry", "+447700900123", true, false),
                ("Call me when you can", "friend@example.com", false, true),
            ]
        );
        assert_eq!(found[0].sent, Some(Modified::Utc(1_793_900_120)));

        let text = messages::document("Test iPhone", "Messages", &found);
        assert!(text.contains("── +447700900123 ──"));
        assert!(text.contains("Me\n    Running late, sorry"));
        assert!(text.contains("friend@example.com (Recently Deleted)\n    Call me when you can"));
        assert!(
            !text.contains("dinner"),
            "messages still in the conversation are not listed"
        );
    }

    #[test]
    fn deleted_whatsapp_messages_from_free_space() {
        let backup = read_backup(&fixtures().join("00008110-000A1B2C3D4E5F6A")).unwrap();
        let found = Manifest::open(&backup)
            .unwrap()
            .deleted_whatsapp_messages()
            .unwrap();
        let summary: Vec<_> = found
            .iter()
            .map(|m| {
                (
                    m.contact.as_deref().unwrap(),
                    m.sender.as_deref(),
                    m.from_me,
                    m.text.as_str(),
                )
            })
            .collect();
        assert_eq!(
            summary,
            [
                ("Ayşe", None, false, "The parcel is with the neighbour"),
                (
                    "Hiking club",
                    Some("Tom"),
                    false,
                    "Meet at the north gate 🥾"
                ),
                ("Ayşe", None, true, "Thanks, I'll pick it up"),
                // Its whole chat was deleted, and had no name.
                ("+447700900456", None, false, "Is the bike still for sale?"),
            ]
        );
        assert_eq!(found[0].sent, Some(Modified::Utc(1_793_901_120)));

        let text = messages::document("Test iPhone", "WhatsApp", &found);
        assert!(text.contains("from the WhatsApp database"));
        assert!(text.contains("── Hiking club ──"));
        assert!(text.contains("Tom\n    Meet at the north gate"));
        assert!(
            !text.contains("Still here"),
            "an old copy of a message that still exists is not a deleted one"
        );
    }

    #[test]
    fn encrypted_backups_open_with_their_password() {
        let mut backup = read_backup(&fixtures().join("00008110-000F00DFEEDBEEF01")).unwrap();
        for wrong in ["", "Test", "test "] {
            backup.password = Password(wrong.into());
            let error = Manifest::open(&backup).err().unwrap();
            assert_eq!(error.kind(), io::ErrorKind::InvalidInput, "{wrong:?}");
        }

        backup.password = Password("test".into());
        let manifest = Manifest::open(&backup).unwrap();
        let files = manifest.files();
        let summary: Vec<_> = files
            .iter()
            .map(|f| (f.name.as_str(), f.size, f.recently_deleted))
            .collect();
        // Locked.jpg's key is tied to the phone, so it can't be read.
        assert_eq!(
            summary,
            [("IMG_0002.JPG", 42_355, true), ("Menu.pdf", 48, false)]
        );

        let path = std::env::temp_dir().join(format!("reclaimer-decrypt-{}", std::process::id()));
        assert!(files[0].save(&path).unwrap());
        let photo = std::fs::read(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        let image =
            std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/testdata/photos.img")).unwrap();
        assert!(photo == image[102_400..102_400 + 42_355]);

        assert_eq!(manifest.deleted_messages().unwrap().len(), 4);
        assert_eq!(manifest.deleted_whatsapp_messages().unwrap().len(), 4);
    }

    #[test]
    fn passwords_stay_out_of_debug_text() {
        let password = Password("secret".into());
        assert!(!format!("{password:?}").contains("secret"));
    }
}
