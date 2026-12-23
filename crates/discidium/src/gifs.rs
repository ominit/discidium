use std::time::{Duration, Instant};

use discidium_core::model::FavoriteGif;
use discidium_core::{Gif, GifOverview, GifQuery, GifResults};

const PAUSE: Duration = Duration::from_millis(250);
const TENOR_FORMAT: usize = 5;
const TENOR_SMALL_GIF: &str = "AAAAM";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Shown {
    #[default]
    Loading,
    Categories,
    Favorites,
    Gifs(Vec<Gif>),
    Failed(String),
}

#[derive(Debug, Default)]
pub struct Gifs {
    pub shown: Shown,
    pub overview: GifOverview,
    favorites: Option<Vec<Gif>>,
    asked: Option<GifQuery>,
    typed: String,
    due: Option<Instant>,
}

impl Gifs {
    pub fn heading(&self) -> Option<&'static str> {
        if self.shown == Shown::Favorites {
            Some("Favorites")
        } else {
            (self.asked == Some(GifQuery::Trending)).then_some("Trending")
        }
    }

    pub fn favorites(&self) -> Option<&[Gif]> {
        self.favorites.as_deref()
    }

    pub fn set_favorites(&mut self, favorites: Vec<FavoriteGif>) {
        self.favorites = Some(favorites.into_iter().map(from_favorite).collect());
    }

    pub fn show_favorites(&mut self) {
        self.back();
        self.shown = Shown::Favorites;
    }

    pub fn is_favorite(&self, url: &str) -> bool {
        self.favorites()
            .is_some_and(|gifs| gifs.iter().any(|gif| gif.url == url))
    }

    pub fn gif(&self, index: usize) -> Option<&Gif> {
        match &self.shown {
            Shown::Gifs(gifs) => gifs.get(index),
            Shown::Favorites => self.favorites()?.get(index),
            Shown::Loading | Shown::Categories | Shown::Failed(_) => None,
        }
    }

    pub fn query(&self) -> &str {
        match &self.asked {
            Some(GifQuery::Search(query)) => query,
            Some(GifQuery::Trending | GifQuery::Categories) | None => "",
        }
    }

    pub const fn due(&self) -> Option<Instant> {
        self.due
    }

    pub fn open(&mut self) -> GifQuery {
        self.ask(GifQuery::Categories)
    }

    pub fn ask(&mut self, query: GifQuery) -> GifQuery {
        self.shown = Shown::Loading;
        self.due = None;
        self.typed = match &query {
            GifQuery::Search(text) => text.clone(),
            GifQuery::Trending | GifQuery::Categories => String::new(),
        };
        self.asked = Some(query.clone());
        query
    }

    pub fn back(&mut self) {
        self.asked = Some(GifQuery::Categories);
        self.typed.clear();
        self.due = None;
        self.shown = Shown::Categories;
    }

    pub fn typing(&mut self, text: &str, now: Instant) -> Option<GifQuery> {
        let text = text.trim();
        if text != self.typed {
            self.typed = text.to_owned();
            self.due = Some(now + PAUSE);
            if text.is_empty() {
                self.back();
            }
            return None;
        }
        self.due.take_if(|due| *due <= now)?;
        Some(self.ask(GifQuery::Search(text.to_owned())))
    }

    pub fn receive(&mut self, query: &GifQuery, results: &Result<GifResults, String>) {
        if let Ok(GifResults::Categories(overview)) = results {
            self.overview.clone_from(overview);
        }
        if self.asked.as_ref() != Some(query) {
            return;
        }
        self.shown = match results {
            Ok(GifResults::Categories(_)) => Shown::Categories,
            Ok(GifResults::Gifs(gifs)) => Shown::Gifs(gifs.clone()),
            Err(error) => Shown::Failed(error.clone()),
        };
    }
}

pub fn to_favorite(gif: &Gif) -> FavoriteGif {
    FavoriteGif {
        url: gif.url.clone(),
        src: gif.image.clone(),
        video: is_video(&gif.image),
        width: gif.width,
        height: gif.height,
    }
}

fn from_favorite(gif: FavoriteGif) -> Gif {
    Gif {
        id: None,
        title: String::new(),
        image: if gif.video {
            picture_of(&gif.src)
        } else {
            gif.src
        },
        url: gif.url,
        width: gif.width,
        height: gif.height,
    }
}

fn is_video(url: &str) -> bool {
    let path = url.split('?').next().unwrap_or_default();
    path.ends_with(".mp4") || path.ends_with(".webm")
}

fn picture_of(video: &str) -> String {
    if let Some(gif) = tenor_gif(video) {
        return gif;
    }
    let proxied = [
        "https://images-ext-",
        "https://media.discordapp.net/",
        "https://cdn.discordapp.com/",
    ];
    if proxied.iter().any(|host| video.starts_with(host)) {
        let joiner = if video.contains('?') { '&' } else { '?' };
        return format!("{video}{joiner}format=webp").replace(
            "https://cdn.discordapp.com/",
            "https://media.discordapp.net/",
        );
    }
    video.to_owned()
}

fn tenor_gif(video: &str) -> Option<String> {
    let (_, path) = video.split_once("media.tenor.co")?;
    let mut parts = path.split('/').skip(1);
    let (id, name) = (parts.next()?, parts.next()?);
    let id = id.get(..id.len().checked_sub(TENOR_FORMAT)?)?;
    let (name, _) = name.rsplit_once('.')?;
    Some(format!(
        "https://media.tenor.com/{id}{TENOR_SMALL_GIF}/{name}.gif"
    ))
}

pub fn columns(gifs: &[Gif], count: usize) -> Vec<Vec<usize>> {
    let mut columns = vec![(0.0_f32, Vec::new()); count];
    for (index, gif) in gifs.iter().enumerate() {
        let shortest = columns
            .iter_mut()
            .min_by(|(left, _), (right, _)| left.total_cmp(right));
        if let Some((height, column)) = shortest {
            *height += shape(gif);
            column.push(index);
        }
    }
    columns.into_iter().map(|(_, column)| column).collect()
}

pub fn shape(gif: &Gif) -> f32 {
    let side = |value: u32| f32::from(u16::try_from(value).unwrap_or(u16::MAX)).max(1.0);
    (side(gif.height) / side(gif.width)).clamp(0.3, 2.5)
}

#[cfg(test)]
mod tests;
