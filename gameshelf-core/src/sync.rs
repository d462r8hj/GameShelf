//! Save sync rules: like Audiobookshelf's progress sync, but for battery saves.
//!
//! Before a game starts the app asks what to do with the server's saves; after
//! it ends, again. The decision depends on what changed since the last sync,
//! which the library remembers in a [`SyncRecord`].

use crate::model::{RemoteSave, SyncRecord};

#[derive(Debug, Clone, PartialEq, uniffi::Enum)]
pub enum SaveSyncAction {
    /// Nothing to do.
    UpToDate,
    /// The local save is newer: upload it, replacing `replace` when set.
    Upload { replace: Option<String> },
    /// The server's save is newer (or there is no local one): download it.
    Download { remote: RemoteSave },
    /// Both changed since the last sync, or they were never synced: ask the user.
    Conflict { remote: RemoteSave },
}

/// Decides how to sync a game's battery save.
///
/// `local_hash` is the hash of the local save file (`None`: no file).
/// `remote` are the server's saves for the game; the newest one written by
/// `emulator` counts, or the newest of all when none matches.
#[uniffi::export]
pub fn plan_save_sync(
    local_hash: Option<String>,
    remote: Vec<RemoteSave>,
    emulator: String,
    record: Option<SyncRecord>,
) -> SaveSyncAction {
    let newest = |list: &mut Vec<RemoteSave>| {
        list.sort_by_key(|s| std::cmp::Reverse(s.updated_at));
        list.first().cloned()
    };
    let mut matching: Vec<RemoteSave> = remote
        .iter()
        .filter(|s| s.emulator.as_deref() == Some(emulator.as_str()))
        .cloned()
        .collect();
    let mut all = remote;
    let server = newest(&mut matching).or_else(|| newest(&mut all));

    match (local_hash, server) {
        (None, None) => SaveSyncAction::UpToDate,
        (None, Some(remote)) => SaveSyncAction::Download { remote },
        (Some(_), None) => SaveSyncAction::Upload { replace: None },
        (Some(hash), Some(remote)) => match record {
            None => SaveSyncAction::Conflict { remote },
            Some(record) => {
                let local_changed = record.local_hash != hash;
                let remote_changed =
                    record.remote_id != remote.id || record.remote_updated_at != remote.updated_at;
                match (local_changed, remote_changed) {
                    (false, false) => SaveSyncAction::UpToDate,
                    (true, false) => SaveSyncAction::Upload {
                        replace: Some(remote.id),
                    },
                    (false, true) => SaveSyncAction::Download { remote },
                    (true, true) => SaveSyncAction::Conflict { remote },
                }
            }
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::SaveKind;

    fn remote(id: &str, at: i64, emulator: Option<&str>) -> RemoteSave {
        RemoteSave {
            id: id.into(),
            kind: SaveKind::Save,
            file_name: "a.srm".into(),
            size_bytes: 8,
            updated_at: at,
            emulator: emulator.map(str::to_string),
            download_url: String::new(),
        }
    }

    fn record(id: &str, at: i64, hash: &str) -> Option<SyncRecord> {
        Some(SyncRecord {
            remote_id: id.into(),
            remote_updated_at: at,
            local_hash: hash.into(),
        })
    }

    fn plan(hash: Option<&str>, saves: Vec<RemoteSave>, rec: Option<SyncRecord>) -> SaveSyncAction {
        plan_save_sync(hash.map(str::to_string), saves, "gambatte".into(), rec)
    }

    #[test]
    fn first_device_and_new_device() {
        assert_eq!(plan(None, vec![], None), SaveSyncAction::UpToDate);
        assert_eq!(
            plan(Some("h"), vec![], None),
            SaveSyncAction::Upload { replace: None }
        );
        assert!(matches!(
            plan(None, vec![remote("1", 5, None)], None),
            SaveSyncAction::Download { .. }
        ));
        assert!(matches!(
            plan(Some("h"), vec![remote("1", 5, None)], None),
            SaveSyncAction::Conflict { .. }
        ));
    }

    #[test]
    fn changes_since_last_sync() {
        let saves = vec![remote("1", 5, Some("gambatte"))];
        assert_eq!(
            plan(Some("h"), saves.clone(), record("1", 5, "h")),
            SaveSyncAction::UpToDate
        );
        assert_eq!(
            plan(Some("h2"), saves.clone(), record("1", 5, "h")),
            SaveSyncAction::Upload {
                replace: Some("1".into())
            }
        );
        assert!(matches!(
            plan(
                Some("h"),
                vec![remote("1", 9, Some("gambatte"))],
                record("1", 5, "h")
            ),
            SaveSyncAction::Download { .. }
        ));
        assert!(matches!(
            plan(
                Some("h2"),
                vec![remote("1", 9, Some("gambatte"))],
                record("1", 5, "h")
            ),
            SaveSyncAction::Conflict { .. }
        ));
    }

    #[test]
    fn prefers_own_emulator() {
        let saves = vec![
            remote("1", 9, Some("mgba")),
            remote("2", 5, Some("gambatte")),
        ];
        match plan(None, saves, None) {
            SaveSyncAction::Download { remote } => assert_eq!(remote.id, "2"),
            other => panic!("{other:?}"),
        }
    }
}
