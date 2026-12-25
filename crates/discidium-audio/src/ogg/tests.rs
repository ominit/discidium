use super::*;

#[test]
fn the_checksum_matches_the_ogg_specification() {
    assert_eq!(checksum(b"123456789"), 0x89a1_897f);
}

#[test]
fn long_streams_are_split_into_pages() {
    let mut writer = OggOpus::new(7, 312, 48_000);
    for _ in 0..300 {
        writer.push(&[1; 80], 960);
    }
    let file = writer.finish(300 * 960);
    let pages: Vec<usize> = (0..file.len())
        .filter(|at| file.get(*at..*at + 4) == Some(b"OggS"))
        .collect();
    assert_eq!(pages.len(), 4);
    let played = |page: usize| {
        let at = pages[page] + 6;
        u64::from_le_bytes(file[at..at + 8].try_into().unwrap())
    };
    assert_eq!([0, 1, 2, 3].map(played), [0, 0, 255 * 960, 300 * 960]);
}
