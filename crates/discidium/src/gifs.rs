use std::time::{Duration, Instant};

use discidium_core::{Gif, GifQuery, GifResults};

const PAUSE: Duration = Duration::from_millis(250);

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Shown {
    #[default]
    Loading,
    Categories,
    Gifs(Vec<Gif>),
    Failed(String),
}

#[derive(Debug, Default)]
pub struct Gifs {
    pub shown: Shown,
    pub categories: Vec<String>,
    asked: Option<GifQuery>,
    typed: String,
    due: Option<Instant>,
}

impl Gifs {
    pub fn is_trending(&self) -> bool {
        self.asked == Some(GifQuery::Trending)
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
        if let Ok(GifResults::Categories(names)) = results {
            self.categories.clone_from(names);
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
