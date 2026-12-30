use discidium_core::model::FavoriteGif;

use super::*;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Preview {
    pub url: String,
    pub width: u32,
    pub height: u32,
    pub source: [u32; 2],
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Lightbox {
    pub image: Preview,
    pub preview: Option<String>,
    pub original: Option<String>,
    pub name: String,
}

impl Preview {
    pub fn longest(&self) -> f32 {
        f32::from(u16::try_from(self.width.max(self.height)).unwrap_or(u16::MAX))
    }
}

impl Lightbox {
    pub fn of_file(url: String, name: String) -> Self {
        Self {
            image: Preview {
                url,
                width: FULL_WIDTH,
                height: FULL_HEIGHT,
                source: [FULL_WIDTH, FULL_HEIGHT],
            },
            preview: None,
            original: None,
            name,
        }
    }

    pub fn size(&self, loaded: Option<[u32; 2]>) -> (u32, u32) {
        if self.original.is_none() {
            let [w, h] = loaded.unwrap_or(self.image.source);
            return fit(w.max(1), h.max(1), FULL_WIDTH, FULL_HEIGHT);
        }
        let [width, height] = self.image.source;
        fit(width, height, FULL_WIDTH * 2, FULL_HEIGHT * 2)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct AttachmentItem {
    pub name: String,
    pub url: String,
    pub size: String,
    pub preview: Option<Preview>,
    pub full: Option<Preview>,
    pub spoiler: bool,
    pub video: bool,
    pub sound: Option<SoundItem>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SoundItem {
    pub voice: bool,
    pub length_ms: Option<u64>,
    pub levels: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct EmbedItem {
    pub color: Option<u32>,
    pub provider: Option<String>,
    pub author: Option<String>,
    pub title: Option<String>,
    pub description: Option<Rendered>,
    pub fields: Vec<(String, Rendered)>,
    pub footer: Option<String>,
    pub url: Option<String>,
    pub image: Option<Preview>,
    pub thumbnail: Option<Preview>,
    pub picture: Option<Lightbox>,
    pub video: bool,
    pub media_only: bool,
    pub gif: Option<FavoriteGif>,
    pub favorite: bool,
}

const PREVIEW_WIDTH: u32 = 400;

const PREVIEW_HEIGHT: u32 = 300;

const FULL_WIDTH: u32 = 960;

const FULL_HEIGHT: u32 = 560;

fn fit(width: u32, height: u32, max_width: u32, max_height: u32) -> (u32, u32) {
    if width <= max_width && height <= max_height {
        return (width, height);
    }
    let (width, height) = (u64::from(width), u64::from(height));
    let (fitted_width, fitted_height) =
        if width * u64::from(max_height) >= height * u64::from(max_width) {
            (u64::from(max_width), height * u64::from(max_width) / width)
        } else {
            (
                width * u64::from(max_height) / height,
                u64::from(max_height),
            )
        };
    let clamp = |side: u64| u32::try_from(side.max(1)).unwrap_or(max_width);
    (clamp(fitted_width), clamp(fitted_height))
}

fn may_move(url: &str) -> bool {
    let path = url.split('?').next().unwrap_or_default();
    [".gif", ".webp", ".avif"]
        .iter()
        .any(|ending| path.to_ascii_lowercase().ends_with(ending))
}

fn sized(base: &str, source: [u32; 2], max_width: u32, max_height: u32) -> Preview {
    let [w, h] = source;
    let (width, height) = fit(w, h, max_width, max_height);
    let base = if may_move(base) {
        &animated_picture(base)
    } else {
        base
    };
    let joiner = if base.contains('?') { '&' } else { '?' };
    Preview {
        url: format!("{base}{joiner}width={}&height={}", width * 2, height * 2),
        width,
        height,
        source,
    }
}

pub(super) fn attachment_item(
    attachment: &discidium_core::model::Attachment,
    voice: bool,
) -> AttachmentItem {
    let is = |kind: &str| {
        attachment
            .content_type
            .as_deref()
            .is_some_and(|found| found.starts_with(kind))
    };
    let video = is("video/");
    let base = attachment.proxy_url.as_deref().unwrap_or(&attachment.url);
    let (preview, full) = match (attachment.width, attachment.height) {
        (Some(width), Some(height)) if width > 0 && height > 0 && video => {
            let mut poster = sized(base, [width, height], PREVIEW_WIDTH, PREVIEW_HEIGHT);
            poster.url.push_str("&format=webp");
            (Some(poster), None)
        }
        (Some(width), Some(height)) if width > 0 && height > 0 && is("image/") => (
            Some(sized(base, [width, height], PREVIEW_WIDTH, PREVIEW_HEIGHT)),
            Some(sized(base, [width, height], FULL_WIDTH, FULL_HEIGHT)),
        ),
        _ => (None, None),
    };
    AttachmentItem {
        name: attachment.filename.clone(),
        url: attachment.url.clone(),
        spoiler: attachment.filename.starts_with("SPOILER_"),
        size: crate::format::file_size(attachment.size),
        video,
        sound: is("audio/").then(|| SoundItem {
            voice,
            length_ms: attachment
                .duration_secs
                .and_then(|seconds| std::time::Duration::try_from_secs_f64(seconds).ok())
                .and_then(|length| u64::try_from(length.as_millis()).ok()),
            levels: attachment.levels(),
        }),
        preview,
        full,
    }
}

pub(super) fn media_preview(media: &serde_json::Value) -> Option<Preview> {
    scaled(media, PREVIEW_WIDTH, PREVIEW_HEIGHT)
}

pub(super) fn lightbox(
    media: &serde_json::Value,
    link: Option<&str>,
    name: &str,
) -> Option<Lightbox> {
    let original = link.or_else(|| media.get("url")?.as_str())?;
    Some(Lightbox {
        image: scaled(media, FULL_WIDTH, FULL_HEIGHT)?,
        preview: media_preview(media).map(|preview| preview.url),
        original: Some(original.to_owned()),
        name: name.to_owned(),
    })
}

fn scaled(media: &serde_json::Value, max_width: u32, max_height: u32) -> Option<Preview> {
    let size = |name: &str| {
        media
            .get(name)
            .and_then(serde_json::Value::as_u64)
            .and_then(|value| u32::try_from(value).ok())
            .filter(|value| *value > 0)
    };
    let base = media
        .get("proxy_url")
        .or_else(|| media.get("url"))
        .and_then(serde_json::Value::as_str)
        .filter(|url| url.starts_with("https://"))?;
    Some(sized(
        base,
        [size("width")?, size("height")?],
        max_width,
        max_height,
    ))
}

fn gif(embed: &serde_json::Value) -> Option<FavoriteGif> {
    let text = |value: Option<&serde_json::Value>| value?.as_str().map(str::to_owned);
    let link = |media: &serde_json::Value| {
        text(media.get("proxy_url").or_else(|| media.get("url")))
            .filter(|url| url.starts_with("https://"))
    };
    let side =
        |media: &serde_json::Value, name: &str| u32::try_from(media.get(name)?.as_u64()?).ok();
    if embed.get("type")?.as_str()? != "gifv" {
        return None;
    }
    let video = embed.get("video")?;
    let animated = embed
        .get("thumbnail")
        .filter(|_| text(embed.pointer("/provider/name")).as_deref() == Some("Klipy"))
        .and_then(link)
        .map(|url| animated_picture(&url));
    Some(FavoriteGif {
        url: text(embed.get("url"))?,
        video: animated.is_none(),
        src: animated.or_else(|| link(video))?,
        width: side(video, "width")?,
        height: side(video, "height")?,
    })
}

fn animated_picture(url: &str) -> String {
    let path = url.split('?').next().unwrap_or_default();
    let is_webp = path.ends_with(".webp");
    let mut out = url.to_owned();
    for (name, value) in [("format", "webp"), ("animated", "true")] {
        if (name == "format" && is_webp) || url.contains(&format!("{name}=")) {
            continue;
        }
        out.push(if out.contains('?') { '&' } else { '?' });
        out.push_str(&format!("{name}={value}"));
    }
    out
}

pub(super) fn embed_item(embed: &serde_json::Value, names: &Names<'_>) -> Option<EmbedItem> {
    let text = |pointer: &str| {
        embed
            .pointer(pointer)
            .and_then(serde_json::Value::as_str)
            .filter(|text| !text.is_empty())
            .map(str::to_owned)
    };
    let fields: Vec<(String, Rendered)> = embed
        .get("fields")
        .and_then(serde_json::Value::as_array)
        .map(|fields| {
            fields
                .iter()
                .filter_map(|field| {
                    let name = field.get("name")?.as_str()?.to_owned();
                    let value = field.get("value")?.as_str()?;
                    Some((name, markdown::render_with(value, names)))
                })
                .collect()
        })
        .unwrap_or_default();
    let kind = embed.get("type").and_then(serde_json::Value::as_str);
    let media_only = matches!(kind, Some("image" | "gifv"));
    let (image, thumbnail) = (embed.get("image"), embed.get("thumbnail"));
    let shown = if media_only {
        thumbnail.or(image)
    } else {
        image.or(thumbnail)
    };
    let link = text("/url").filter(|_| media_only);
    let opened = shown.and_then(|media| {
        let name = text("/title").unwrap_or_else(|| "Picture".to_owned());
        lightbox(media, link.as_deref(), &name)
    });
    let item = EmbedItem {
        color: embed
            .get("color")
            .and_then(serde_json::Value::as_u64)
            .and_then(|color| u32::try_from(color).ok()),
        provider: text("/provider/name"),
        author: text("/author/name"),
        title: text("/title"),
        description: text("/description")
            .map(|description| markdown::render_with(&description, names)),
        fields,
        footer: text("/footer/text"),
        url: text("/url").filter(|url| url.starts_with("https://") || url.starts_with("http://")),
        image: image.and_then(media_preview),
        thumbnail: thumbnail.and_then(media_preview),
        picture: opened,
        video: kind == Some("video"),
        media_only,
        gif: gif(embed),
        favorite: false,
    };
    let empty = item.title.is_none()
        && item.description.is_none()
        && item.author.is_none()
        && item.fields.is_empty()
        && item.image.is_none()
        && item.thumbnail.is_none();
    (!empty).then_some(item)
}
