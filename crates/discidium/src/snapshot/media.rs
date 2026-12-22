use super::*;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Preview {
    pub url: String,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct AttachmentItem {
    pub name: String,
    pub url: String,
    pub size: String,
    pub preview: Option<Preview>,
    pub full: Option<Preview>,
    pub spoiler: bool,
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
    pub media_only: bool,
}

const PREVIEW_WIDTH: u32 = 400;

const PREVIEW_HEIGHT: u32 = 300;

const FULL_WIDTH: u32 = 960;

const FULL_HEIGHT: u32 = 560;

pub(super) fn fit_preview(width: u32, height: u32) -> (u32, u32) {
    fit(width, height, PREVIEW_WIDTH, PREVIEW_HEIGHT)
}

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

fn sized(base: &str, (width, height): (u32, u32)) -> Preview {
    let joiner = if base.contains('?') { '&' } else { '?' };
    Preview {
        url: format!("{base}{joiner}width={}&height={}", width * 2, height * 2),
        width,
        height,
    }
}

pub(super) fn attachment_item(attachment: &discidium_core::model::Attachment) -> AttachmentItem {
    let is_image = attachment
        .content_type
        .as_deref()
        .is_some_and(|kind| kind.starts_with("image/"));
    let base = attachment.proxy_url.as_deref().unwrap_or(&attachment.url);
    let (preview, full) = match (is_image, attachment.width, attachment.height) {
        (true, Some(width), Some(height)) if width > 0 && height > 0 => (
            Some(sized(base, fit_preview(width, height))),
            Some(sized(base, fit(width, height, FULL_WIDTH, FULL_HEIGHT))),
        ),
        _ => (None, None),
    };
    AttachmentItem {
        name: attachment.filename.clone(),
        url: attachment.url.clone(),
        spoiler: attachment.filename.starts_with("SPOILER_"),
        size: crate::format::file_size(attachment.size),

        preview,
        full,
    }
}

pub(super) fn media_preview(media: &serde_json::Value) -> Option<Preview> {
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
    Some(sized(base, fit_preview(size("width")?, size("height")?)))
}

pub(super) fn embed_item(embed: &serde_json::Value) -> Option<EmbedItem> {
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
                    Some((name, markdown::render(value)))
                })
                .collect()
        })
        .unwrap_or_default();
    let item = EmbedItem {
        color: embed
            .get("color")
            .and_then(serde_json::Value::as_u64)
            .and_then(|color| u32::try_from(color).ok()),
        provider: text("/provider/name"),
        author: text("/author/name"),
        title: text("/title"),
        description: text("/description").map(|description| markdown::render(&description)),
        fields,
        footer: text("/footer/text"),
        url: text("/url").filter(|url| url.starts_with("https://") || url.starts_with("http://")),
        image: embed.get("image").and_then(media_preview),
        thumbnail: embed.get("thumbnail").and_then(media_preview),
        media_only: matches!(
            embed.get("type").and_then(serde_json::Value::as_str),
            Some("image" | "gifv")
        ),
    };
    let empty = item.title.is_none()
        && item.description.is_none()
        && item.author.is_none()
        && item.fields.is_empty()
        && item.image.is_none()
        && item.thumbnail.is_none();
    (!empty).then_some(item)
}
