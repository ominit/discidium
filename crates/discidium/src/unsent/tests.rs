use super::*;

const CHANNEL: ChannelId = ChannelId::new(2101);

fn with_files(files: &[(&str, &FileSource)], folder: &Path) -> Saved {
    let files = files.iter().map(|(name, source)| SavedAttachment {
        original: (*name).to_owned(),
        spoiler: false,
        file: SavedFile::new(name, None, source, folder),
    });
    let unsent = SavedBox {
        text: SavedText::of(&TextEdit::new("")),
        files: files.collect(),
        draft: Draft::Message,
    };
    Saved {
        boxes: BTreeMap::from([(CHANNEL, unsent)]),
        ..Saved::default()
    }
}

fn names(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

#[test]
fn files_nobody_needs_any_more_are_deleted() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("1000");
    let first = FileSource::memory(vec![1]);
    let second = FileSource::memory(vec![2]);
    let both = with_files(&[("a.png", &first), ("b.png", &second)], &folder);
    let kept: Vec<Kept> = [&first, &second].into_iter().filter_map(Kept::of).collect();
    save(&folder, &both, &kept).unwrap();
    assert_eq!(names(&folder).len(), 3);

    let mut loaded = load(&folder);
    let mut files = loaded.boxes.remove(&CHANNEL).unwrap().files;
    let last = files.remove(1).file.open(&folder);
    assert!(matches!(&last.source, FileSource::Disk(path) if std::fs::read(path).unwrap() == [2]));
    assert_eq!(last.size, Some(1));
    save(
        &folder,
        &with_files(&[("b.png", &last.source)], &folder),
        &[],
    )
    .unwrap();
    assert_eq!(names(&folder).len(), 2);
    assert!(load(&folder).files().count() == 1);

    save(&folder, &Saved::default(), &[]).unwrap();
    assert!(!folder.exists());
}

#[test]
fn a_draft_of_only_missing_files_is_dropped() {
    let dir = tempfile::tempdir().unwrap();
    let gone = FileSource::Disk(dir.path().join("gone.txt"));
    let folder = dir.path().join("1000");
    save(&folder, &with_files(&[("gone.txt", &gone)], &folder), &[]).unwrap();
    assert!(load(&folder).is_empty());
}
