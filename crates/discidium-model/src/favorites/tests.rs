use super::*;

fn gif(name: &str) -> FavoriteGif {
    FavoriteGif {
        url: format!("https://example.com/{name}"),
        src: format!("https://example.com/{name}.webp"),
        video: false,
        width: 320,
        height: 240,
    }
}

fn urls(gifs: &FavoriteGifs) -> Vec<String> {
    gifs.newest_first().into_iter().map(|gif| gif.url).collect()
}

#[test]
fn the_newest_favorite_comes_first() {
    let gifs = FavoriteGifs::default()
        .with(gif("a"))
        .and_then(|gifs| gifs.with(gif("b")))
        .unwrap();
    let read = FavoriteGifs::from_proto(&gifs.to_proto()).unwrap().unwrap();
    assert_eq!(read, gifs);
    assert_eq!(
        read.newest_first(),
        [gif("b"), gif("a")],
        "saved and read back unchanged"
    );
    assert_eq!(
        urls(&read.with(gif("a")).unwrap()),
        ["https://example.com/a", "https://example.com/b"]
    );
    assert_eq!(
        urls(&read.without("https://example.com/b")),
        ["https://example.com/a"]
    );
}

#[test]
fn other_entries_and_folders_survive_a_change() {
    let entry = {
        let mut bytes = proto::Entry {
            url: "https://example.com/old".to_owned(),
            gif: Some(proto::Gif::default()),
        }
        .encode_to_vec();
        prost::encoding::string::encode(9, &"from a newer version".to_owned(), &mut bytes);
        bytes
    };
    let gifs = FavoriteGifs(proto::Gifs {
        gifs: vec![entry.clone()],
        hide_tooltip: false,
        categories: vec![vec![1, 2, 3]],
    });
    let changed = gifs
        .with(gif("a"))
        .unwrap()
        .without("https://example.com/a");
    assert_eq!(changed.0.gifs, [entry]);
    assert_eq!(changed.0.categories, [[1, 2, 3]]);
}

#[test]
fn settings_without_gifs_are_told_apart_from_broken_ones() {
    assert_eq!(FavoriteGifs::from_proto(""), Some(None));
    assert_eq!(FavoriteGifs::from_proto("not base64!"), None);
}

#[test]
fn refuses_to_grow_past_what_discord_stores() {
    let mut huge = gif("huge");
    huge.src = "x".repeat(LARGEST);
    assert_eq!(FavoriteGifs::default().with(huge), None);
}
