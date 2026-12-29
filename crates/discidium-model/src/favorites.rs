use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use prost::Message as _;

const LARGEST: usize = 762_880;
const TOOLTIP_UNTIL: usize = 2;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct FavoriteGif {
    pub url: String,
    pub src: String,
    pub video: bool,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FavoriteGifs(proto::Gifs);

impl serde::Serialize for FavoriteGifs {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_proto())
    }
}

impl<'de> serde::Deserialize<'de> for FavoriteGifs {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let encoded = String::deserialize(deserializer)?;
        Self::from_proto(&encoded)
            .flatten()
            .ok_or_else(|| serde::de::Error::custom("invalid favorite GIFs"))
    }
}

impl FavoriteGifs {
    pub fn from_proto(encoded: &str) -> Option<Option<Self>> {
        let bytes = STANDARD.decode(encoded.trim()).ok()?;
        let settings = proto::Frecency::decode(bytes.as_slice()).ok()?;
        Some(settings.favorite_gifs.map(Self))
    }

    pub fn to_proto(&self) -> String {
        STANDARD.encode(
            proto::Frecency {
                favorite_gifs: Some(self.0.clone()),
            }
            .encode_to_vec(),
        )
    }

    pub fn newest_first(&self) -> Vec<FavoriteGif> {
        let mut entries: Vec<(String, proto::Gif)> = self.entries().collect();
        entries.sort_by_key(|(_, gif)| std::cmp::Reverse(gif.order));
        entries
            .into_iter()
            .map(|(url, gif)| FavoriteGif {
                url,
                src: gif.src,
                video: gif.format == proto::VIDEO,
                width: gif.width,
                height: gif.height,
            })
            .collect()
    }

    pub fn contains(&self, url: &str) -> bool {
        self.entries().any(|(known, _)| known == url)
    }

    #[must_use]
    pub fn with(&self, gif: FavoriteGif) -> Option<Self> {
        let order = self
            .entries()
            .map(|(_, gif)| gif.order)
            .max()
            .unwrap_or_default();
        let mut next = self.without(&gif.url);
        next.0.gifs.push(
            proto::Entry {
                url: gif.url,
                gif: Some(proto::Gif {
                    format: if gif.video {
                        proto::VIDEO
                    } else {
                        proto::IMAGE
                    },
                    src: gif.src,
                    width: gif.width,
                    height: gif.height,
                    order: order.saturating_add(1),
                }),
            }
            .encode_to_vec(),
        );
        next.0.hide_tooltip |= next.0.gifs.len() > TOOLTIP_UNTIL;
        (next.0.encoded_len() <= LARGEST).then_some(next)
    }

    #[must_use]
    pub fn without(&self, url: &str) -> Self {
        let mut next = self.clone();
        next.0
            .gifs
            .retain(|entry| !proto::Entry::decode(entry.as_slice()).is_ok_and(|e| e.url == url));
        next
    }

    fn entries(&self) -> impl Iterator<Item = (String, proto::Gif)> {
        self.0.gifs.iter().filter_map(|entry| {
            let entry = proto::Entry::decode(entry.as_slice()).ok()?;
            Some((entry.url, entry.gif?))
        })
    }
}

mod proto {
    pub const IMAGE: i32 = 1;
    pub const VIDEO: i32 = 2;

    #[derive(Clone, PartialEq, Eq, prost::Message)]
    pub struct Frecency {
        #[prost(message, optional, tag = "2")]
        pub favorite_gifs: Option<Gifs>,
    }

    #[derive(Clone, PartialEq, Eq, prost::Message)]
    pub struct Gifs {
        #[prost(bytes = "vec", repeated, tag = "1")]
        pub gifs: Vec<Vec<u8>>,
        #[prost(bool, tag = "2")]
        pub hide_tooltip: bool,
        #[prost(bytes = "vec", repeated, tag = "3")]
        pub categories: Vec<Vec<u8>>,
    }

    #[derive(Clone, PartialEq, Eq, prost::Message)]
    pub struct Entry {
        #[prost(string, tag = "1")]
        pub url: String,
        #[prost(message, optional, tag = "2")]
        pub gif: Option<Gif>,
    }

    #[derive(Clone, PartialEq, Eq, prost::Message)]
    pub struct Gif {
        #[prost(int32, tag = "1")]
        pub format: i32,
        #[prost(string, tag = "2")]
        pub src: String,
        #[prost(uint32, tag = "3")]
        pub width: u32,
        #[prost(uint32, tag = "4")]
        pub height: u32,
        #[prost(uint32, tag = "5")]
        pub order: u32,
    }
}

#[cfg(test)]
mod tests;
