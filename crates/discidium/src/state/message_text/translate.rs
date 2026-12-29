use std::time::Duration;

use discidium_core::net::plain_client;
use http_body_util::{BodyExt, Limited};
use serde_json::Value;
use tokio::sync::oneshot;

use crate::state::Backend;

pub type Language = (&'static str, &'static str);

pub const LANGUAGES: &[Language] = &[
    ("ar", "Arabic"),
    ("bg", "Bulgarian"),
    ("ca", "Catalan"),
    ("zh-CN", "Chinese (Simplified)"),
    ("zh-TW", "Chinese (Traditional)"),
    ("hr", "Croatian"),
    ("cs", "Czech"),
    ("da", "Danish"),
    ("nl", "Dutch"),
    ("en", "English"),
    ("fi", "Finnish"),
    ("fr", "French"),
    ("de", "German"),
    ("el", "Greek"),
    ("he", "Hebrew"),
    ("hi", "Hindi"),
    ("hu", "Hungarian"),
    ("id", "Indonesian"),
    ("it", "Italian"),
    ("ja", "Japanese"),
    ("ko", "Korean"),
    ("lt", "Lithuanian"),
    ("ms", "Malay"),
    ("no", "Norwegian"),
    ("fa", "Persian"),
    ("pl", "Polish"),
    ("pt", "Portuguese"),
    ("ro", "Romanian"),
    ("ru", "Russian"),
    ("es", "Spanish"),
    ("sv", "Swedish"),
    ("th", "Thai"),
    ("tr", "Turkish"),
    ("uk", "Ukrainian"),
    ("vi", "Vietnamese"),
];

fn lookup(locale: &str) -> Option<Language> {
    let locale = match locale {
        "zh" | "zh-Hans" => "zh-CN",
        "zh-Hant" | "zh-HK" => "zh-TW",
        "nb" | "nb-NO" | "nn" | "nn-NO" => "no",
        other => other,
    };
    let base = locale.split('-').next()?;
    LANGUAGES
        .iter()
        .copied()
        .find(|(code, _)| *code == locale || *code == base)
}

pub fn language(locale: &str) -> Language {
    lookup(locale).unwrap_or(("en", "English"))
}

#[derive(Hash)]
pub struct Translation {
    pub text: String,
    pub from: Option<&'static str>,
}

pub type Answer = Result<Translation, &'static str>;

const SERVICE: &str = "https://translate.googleapis.com";
const UNREACHABLE: &str = "Couldn't reach Google Translate. Check your connection.";
const FAILED: &str = "Google Translate couldn't translate this message.";

pub(super) fn start(backend: &Backend, text: &str, target: Language) -> oneshot::Receiver<Answer> {
    let (mut send, receive) = oneshot::channel();
    let wake = std::sync::Arc::clone(&backend.wake);
    let base = backend
        .replay
        .as_ref()
        .map_or_else(|| SERVICE.to_owned(), |fake| fake.api_url());
    let url = format!(
        "{base}/translate_a/single?client=gtx&sl=auto&tl={}&dt=t",
        target.0
    );
    let body = payload(text);
    backend.runtime.spawn(async move {
        let answer = tokio::select! {
            () = send.closed() => return,
            answer = request(url, body) => answer,
        };
        if send.send(answer).is_ok() {
            wake();
        }
    });
    receive
}

fn payload(text: &str) -> String {
    form_urlencoded::Serializer::new(String::new())
        .append_pair("q", text)
        .finish()
}

async fn request(url: String, body: String) -> Answer {
    let response = plain_client()
        .map_err(|_transport| UNREACHABLE)?
        .post(url)
        .timeout(Duration::from_secs(12))
        .header("content-type", "application/x-www-form-urlencoded")
        .body(body)
        .send()
        .await
        .map_err(|_transport| UNREACHABLE)?;
    if response.status().as_u16() == 429 {
        return Err("Too many translation requests. Try again later.");
    }
    if !response.status().is_success() {
        return Err(FAILED);
    }
    let bytes = Limited::new(response, 512 * 1024)
        .collect()
        .await
        .map_err(|_response| FAILED)?
        .to_bytes();
    let value: Value = serde_json::from_slice(&bytes).map_err(|_response| FAILED)?;
    parse(&value).ok_or(FAILED)
}

fn parse(value: &Value) -> Option<Translation> {
    let parts = value.get(0)?.as_array()?;
    let mut text = String::new();
    for part in parts {
        text.push_str(part.get(0)?.as_str()?);
    }
    let from = value
        .get(2)
        .and_then(Value::as_str)
        .and_then(lookup)
        .map(|(_, name)| name);
    (!text.trim().is_empty()).then_some(Translation { text, from })
}

#[cfg(test)]
mod tests;
