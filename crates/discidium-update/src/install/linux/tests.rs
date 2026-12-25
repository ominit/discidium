use rune_update::linux::receipt::{StagedLinux, write_staged_receipt};
use rune_update::store::MemoryUpdateStore;

use super::*;

#[test]
fn only_the_version_that_was_downloaded_is_found() {
    let folder = std::env::temp_dir().join(format!("discidium-next-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let sha256 = "a".repeat(64);
    let dir = format!("ready-{sha256}-1-1");
    let ready = StagedLinux {
        kind: StagedKind::AppImage,
        version: "0.1.8".to_owned(),
        sha256,
        dir: dir.clone(),
        payload: "app.AppImage".to_owned(),
        root: None,
        channel: None,
        dev: 1,
        ino: 1,
        size: 1,
        ctime_nsec: 1,
        needs_extract_and_run: true,
    };
    write_staged_receipt(&folder, &ready).unwrap();
    let store = MemoryUpdateStore::default();
    let found = next_version(&folder, &store, "0.1.8");
    let other = next_version(&folder, &store, "0.1.9");
    std::fs::remove_dir_all(&folder).unwrap();
    let found = found.unwrap();
    assert_eq!(found.get_program(), folder.join(dir).join("app.AppImage"));
    let extracts = |(key, value): (&std::ffi::OsStr, Option<&std::ffi::OsStr>)| {
        key == "APPIMAGE_EXTRACT_AND_RUN" && value == Some("1".as_ref())
    };
    assert!(found.get_envs().any(extracts));
    assert!(other.is_none());
}
