use super::*;

fn gif(width: u32, height: u32) -> Gif {
    Gif {
        id: None,
        title: String::new(),
        url: String::new(),
        image: String::new(),
        width,
        height,
    }
}

#[test]
fn searches_once_typing_stops() {
    let mut gifs = Gifs::default();
    gifs.open();
    let start = Instant::now();
    assert_eq!(gifs.typing("ca", start), None);
    assert_eq!(gifs.typing("cat", start + Duration::from_millis(200)), None);
    assert_eq!(gifs.typing("cat", start + Duration::from_millis(400)), None);
    let later = start + Duration::from_millis(460);
    assert_eq!(
        gifs.typing("cat", later),
        Some(GifQuery::Search("cat".to_owned()))
    );
    assert_eq!(gifs.typing("cat", later + PAUSE), None);
}

#[test]
fn ignores_results_for_an_older_search() {
    let mut gifs = Gifs::default();
    gifs.ask(GifQuery::Search("cat".to_owned()));
    gifs.receive(
        &GifQuery::Search("ca".to_owned()),
        &Ok(GifResults::Gifs(vec![gif(1, 1)])),
    );
    assert_eq!(gifs.shown, Shown::Loading);
    gifs.receive(
        &GifQuery::Search("cat".to_owned()),
        &Ok(GifResults::Gifs(vec![gif(2, 2)])),
    );
    assert_eq!(gifs.shown, Shown::Gifs(vec![gif(2, 2)]));
}

#[test]
fn clearing_the_search_goes_back_without_asking_again() {
    let mut gifs = Gifs::default();
    let overview = GifOverview {
        categories: vec![discidium_core::GifCategory {
            name: "cats".to_owned(),
            src: String::new(),
        }],
        trending: Vec::new(),
    };
    gifs.open();
    gifs.receive(
        &GifQuery::Categories,
        &Ok(GifResults::Categories(overview.clone())),
    );
    let now = Instant::now();
    gifs.typing("dog", now);
    assert_eq!(gifs.typing("", now), None);
    assert_eq!(gifs.typing("", now + PAUSE * 2), None);
    assert_eq!(gifs.shown, Shown::Categories);
    assert_eq!(gifs.overview, overview);
}

#[test]
fn fills_the_shorter_column_first() {
    let gifs = [gif(100, 200), gif(100, 50), gif(100, 50), gif(100, 100)];
    assert_eq!(columns(&gifs, 2), [vec![0], vec![1, 2, 3]]);
}

#[test]
fn saved_videos_get_a_picture_to_show() {
    let shown = |src: &str| {
        let mut gifs = Gifs::default();
        gifs.set_favorites(vec![FavoriteGif {
            url: "https://example.com/view".to_owned(),
            src: src.to_owned(),
            video: is_video(src),
            width: 320,
            height: 240,
        }]);
        gifs.show_favorites();
        gifs.gif(0).unwrap().image.clone()
    };
    assert_eq!(
        shown("https://media.tenor.com/x8v1oNUOmg4AAAPo/clap.mp4"),
        "https://media.tenor.com/x8v1oNUOmg4AAAAM/clap.gif"
    );
    assert_eq!(
        shown(
            "https://images-ext-1.discordapp.net/external/abc/https/media.tenor.co/x8v1oNUOmg4AAAPo/clap.mp4"
        ),
        "https://media.tenor.com/x8v1oNUOmg4AAAAM/clap.gif"
    );
    assert_eq!(
        shown("https://cdn.discordapp.com/attachments/1/2/clap.mp4?ex=1"),
        "https://media.discordapp.net/attachments/1/2/clap.mp4?ex=1&format=webp"
    );
    assert_eq!(
        shown("https://static.example.com/clap.webp"),
        "https://static.example.com/clap.webp"
    );
}
