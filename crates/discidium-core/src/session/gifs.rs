use std::sync::Arc;

use discidium_http::Endpoint;
use serde::Deserialize;
use tracing::debug;

use super::{ClientEvent, Error, Session, Shared};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GifQuery {
    Categories,
    Trending,
    Search(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GifResults {
    Categories(Vec<String>),
    Gifs(Vec<Gif>),
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Gif {
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub title: String,
    pub url: String,
    #[serde(rename = "gif_src")]
    pub image: String,
    pub width: u32,
    pub height: u32,
}

#[derive(Deserialize)]
struct Category {
    name: String,
}

#[derive(Deserialize)]
struct Overview {
    categories: Vec<Category>,
}

impl Session {
    pub fn load_gifs(&self, query: GifQuery) {
        let shared = Arc::clone(&self.shared);
        self.runtime.spawn(async move {
            let results = load(&shared, &query)
                .await
                .map_err(|error| error.to_string());
            shared.publish(&ClientEvent::GifsLoaded { query, results });
        });
    }

    pub fn note_gif_picked(&self, id: String, query: String) {
        let shared = Arc::clone(&self.shared);
        self.runtime.spawn(async move {
            if let Err(error) = shared.request(Endpoint::SelectGif { id, query }).await {
                debug!(%error, "picked GIF not reported");
            }
        });
    }
}

async fn load(shared: &Shared, query: &GifQuery) -> Result<GifResults, Error> {
    let locale = shared.locale;
    let endpoint = match query {
        GifQuery::Categories => {
            let overview: Overview = shared
                .request(Endpoint::GifCategories { locale })
                .await?
                .json()?;
            let names = overview.categories.into_iter().map(|entry| entry.name);
            return Ok(GifResults::Categories(names.collect()));
        }
        GifQuery::Trending => Endpoint::TrendingGifs { locale },
        GifQuery::Search(query) => Endpoint::SearchGifs {
            query: query.clone(),
            locale,
        },
    };
    let found: Vec<serde_json::Value> = shared.request(endpoint).await?.json()?;
    Ok(GifResults::Gifs(
        found
            .into_iter()
            .filter_map(|gif| serde_json::from_value(gif).ok())
            .collect(),
    ))
}
