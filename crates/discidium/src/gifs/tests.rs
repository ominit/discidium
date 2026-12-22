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
    gifs.open();
    gifs.receive(
        &GifQuery::Categories,
        &Ok(GifResults::Categories(vec!["cats".to_owned()])),
    );
    let now = Instant::now();
    gifs.typing("dog", now);
    assert_eq!(gifs.typing("", now), None);
    assert_eq!(gifs.typing("", now + PAUSE * 2), None);
    assert_eq!(gifs.shown, Shown::Categories);
    assert_eq!(gifs.categories, ["cats"]);
}

#[test]
fn fills_the_shorter_column_first() {
    let gifs = [gif(100, 200), gif(100, 50), gif(100, 50), gif(100, 100)];
    assert_eq!(columns(&gifs, 2), [vec![0], vec![1, 2, 3]]);
}
