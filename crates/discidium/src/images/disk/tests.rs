use super::*;

#[test]
fn a_slow_decode_does_not_hold_up_reads_other_writes_or_quit() {
    const SVG: &[u8] = b"<svg xmlns='http://www.w3.org/2000/svg' width='8' height='8'/>";
    let dir = tempfile::tempdir().unwrap();
    let first = dir.path().join("one");
    let forgotten = dir.path().join("forgotten");
    let mut disk = Disk::default();
    disk.select(Some(first.clone()));
    let cache = rune::image::ImageCache::new(disk.waker(Arc::new(|| {})));
    let ready = cache.load(SVG);
    ready.wait().unwrap();
    let (release, gate) = mpsc::channel();
    let delayed = cache.fetch_keyed([1; 32], move |_| {
        let _ = gate.recv_timeout(Duration::from_secs(30));
        Ok(SVG.into())
    });
    disk.write("slow", SVG.into(), Decode::Picture(delayed.clone()));
    disk.write("ready", SVG.into(), Decode::Picture(ready));
    let read = |disk: &Disk, name| disk.read(name).unwrap().blocking_recv().unwrap();
    assert_eq!(read(&disk, "ready").as_deref(), Some(SVG));
    assert!(!disk.finish_within(Duration::from_millis(20)));
    assert!(!delayed.is_ready());

    disk.select(Some(forgotten.clone()));
    disk.write("slow", SVG.into(), Decode::Picture(delayed));
    disk.select(Some(dir.path().join("two")));
    disk.forget(&forgotten);
    assert!(read(&disk, "slow").is_none());
    release.send(()).unwrap();
    assert!(disk.finish_within(Duration::from_secs(30)));
    assert!(!forgotten.exists());
    assert!(read(&disk, "slow").is_none());
    disk.select(Some(first));
    assert_eq!(read(&disk, "slow").as_deref(), Some(SVG));
}

#[test]
fn signed_attachment_urls_reuse_only_the_same_variant() {
    let path = "https://media.discordapp.net/attachments/1/2/a.png";
    assert_eq!(
        key(&format!("{path}?ex=one&is=two&hm=three&width=8&height=6")),
        key(&format!("{path}?ex=four&width=8&height=6&hm=five"))
    );
    assert_ne!(
        key(&format!("{path}?ex=one&width=8")),
        key(&format!("{path}?ex=one&width=16"))
    );
    let other = "https://example.org/attachments/1/2/a.png?ex=one";
    assert_eq!(key(other), other);
}

#[test]
fn files_are_private_and_bound_to_both_key_and_contents() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = Store::new(dir.path().to_owned());
    let key = "https://example.org/../avatar?secret";
    store.write(key, b"picture").unwrap();
    assert_eq!(store.read(key).unwrap(), b"picture");
    let path = store.path(key);
    assert_eq!(path.parent().unwrap(), dir.path());
    assert!(!path.to_string_lossy().contains("secret"));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(path.metadata().unwrap().permissions().mode() & 0o777, 0o600);
    }
    fs::copy(&path, store.path("another")).unwrap();
    assert!(store.read("another").is_none());
    let mut bytes = fs::read(&path).unwrap();
    bytes[0] ^= 1;
    fs::write(&path, bytes).unwrap();
    assert!(store.read(key).is_none());
    store.write(key, b"new").unwrap();
    assert_eq!(store.read(key).unwrap(), b"new");
    fs::File::create(path)
        .unwrap()
        .set_len(MAX_FILE + 9)
        .unwrap();
    assert!(store.read(key).is_none());
}

#[test]
fn oldest_files_make_room_by_count_and_size_after_restart() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path();
    for i in 1..=3 {
        fs::write(folder.join(format!("{i}.image")), b"12345").unwrap();
    }
    let partial = folder.join("unused.partial");
    fs::write(&partial, b"unfinished").unwrap();
    let mut index = Index::scan(folder).unwrap();
    assert!(!partial.exists());
    let other = folder.join("new.image");
    index.make_room(&other, 1, 100, 3).unwrap();
    assert_eq!(index.bytes, 10);
    index.make_room(&other, 7, 12, 3).unwrap();
    assert_eq!(index.bytes, 5);
    assert_eq!(fs::read_dir(folder).unwrap().count(), 1);
}
