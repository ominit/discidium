use std::sync::Arc;
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use discidium_model::traffic::{Tap, Traffic};
use discidium_net::Transport;
use discidium_net::client as wreq;
use serde::Deserialize;
use serde::de::{DeserializeOwned, IgnoredAny};
use serde_json::Value;
use tokio::time::{Instant, sleep};
use tracing::debug;
use wreq::header::{AUTHORIZATION, CONTENT_TYPE, HeaderMap};
use wreq::multipart::{Form, Part};

use crate::endpoint::{Caller, Method, route_key};
use crate::ratelimit::{Limiter, seconds};
use crate::{Captcha, Check, Endpoint};

const SLOWMODE_CODES: [u64; 2] = [20_016, 20_022];
const PATIENCE: Duration = Duration::from_secs(30);

#[derive(Clone)]
pub enum Auth {
    User(String),
    Bot(String),
}

impl Auth {
    const fn caller(&self) -> Caller {
        match self {
            Self::User(_) => Caller::User,
            Self::Bot(_) => Caller::Bot,
        }
    }

    fn header(&self) -> String {
        match self {
            Self::User(token) => token.clone(),
            Self::Bot(token) => format!("Bot {token}"),
        }
    }
}

pub type Headers = Arc<dyn Fn() -> serde_json::Result<Vec<(&'static str, String)>> + Send + Sync>;

#[derive(Clone)]
pub struct Config {
    pub base_url: String,
    pub auth: Auth,
    pub transport: Transport,
    pub headers: Headers,
    pub tap: Option<Arc<dyn Tap>>,
    pub max_retries: u32,
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("request failed: {0}")]
    Transport(#[from] wreq::Error),
    #[error("Discord returned {status}: {message}")]
    Api {
        status: u16,
        code: Option<u64>,
        message: String,
    },
    #[error(
        "Discord wants you to solve a CAPTCHA first. Do this once in the official Discord app, then try again here"
    )]
    Captcha(Box<Captcha>),
    #[error("Discord wants a two-factor code for this")]
    CheckNeeded(Box<Check>),
    #[error("Discord suspended this account. Log in on discord.com to see why")]
    Suspended,
    #[error("slow mode is on here. You can try again in {}", spoken(*.retry_after))]
    Slowmode { retry_after: Duration },
    #[error("Discord asked us to slow down. Try again in {}", spoken(*.retry_after))]
    RateLimited { retry_after: Duration },
    #[error("could not decode the response: {0}")]
    Decode(#[from] serde_json::Error),
    #[error("Discord's web app page has no build number")]
    NoBuildNumber,
}

#[derive(Clone, Debug)]
pub struct Response {
    pub status: u16,
    pub body: String,
}

impl Response {
    pub fn json<T: DeserializeOwned>(&self) -> Result<T, Error> {
        Ok(serde_json::from_str(&self.body)?)
    }
}

#[derive(Deserialize)]
struct ApiError {
    #[serde(default)]
    captcha_key: Option<IgnoredAny>,
    #[serde(default)]
    code: Option<u64>,
    #[serde(default)]
    message: Option<String>,
    #[serde(default)]
    errors: Option<Value>,
    #[serde(default)]
    suspended_user_token: Option<IgnoredAny>,
}

#[derive(Deserialize)]
struct RateLimitBody {
    #[serde(default)]
    code: Option<u64>,
    retry_after: f64,
    #[serde(default)]
    global: bool,
}

pub struct Client {
    config: Config,
    limiter: Limiter,
}

impl Client {
    pub fn new(config: Config) -> Self {
        Self {
            config,
            limiter: Limiter::default(),
        }
    }

    pub const fn auth(&self) -> &Auth {
        &self.config.auth
    }

    pub async fn execute(&self, endpoint: &Endpoint) -> Result<Response, Error> {
        self.execute_with(endpoint, &[]).await
    }

    #[expect(
        clippy::significant_drop_tightening,
        reason = "the bucket stays locked for the whole request so requests on one route go out one at a time"
    )]
    pub async fn execute_with(
        &self,
        endpoint: &Endpoint,
        answers: &[(&'static str, String)],
    ) -> Result<Response, Error> {
        let caller = self.config.auth.caller();
        let method = endpoint.method(caller);
        let path = endpoint.path(caller);
        let body = endpoint.body(caller)?;
        let context = match caller {
            Caller::User => endpoint.context(),
            Caller::Bot => None,
        };
        let mut extra = answers.to_vec();
        if let Some(reason) = endpoint.reason() {
            extra.push(("x-audit-log-reason", reason));
        }
        if let Some(context) = context {
            extra.push((
                "x-context-properties",
                STANDARD.encode(serde_json::to_string(&context)?),
            ));
        }
        let bucket = self.limiter.bucket(route_key(method, &path));
        let mut bucket = bucket.lock().await;
        let mut attempt = 0;
        loop {
            let global = self.limiter.global_wait(Instant::now());
            let wait = global.max(bucket.wait_time(Instant::now()));
            if let Some(retry_after) = wait.filter(|wait| *wait > PATIENCE) {
                return Err(Error::RateLimited { retry_after });
            }
            if let Some(wait) = global {
                sleep(wait).await;
            }
            if let Some(wait) = bucket.wait_time(Instant::now()) {
                debug!(?wait, %path, "waiting for the rate limit bucket");
                sleep(wait).await;
            }
            let response = self
                .send(
                    endpoint,
                    &path,
                    body.as_deref(),
                    multipart(endpoint)?,
                    &extra,
                )
                .await?;
            let status = response.status().as_u16();
            let headers = response.headers().clone();
            bucket.update(
                header_u64(&headers, "x-ratelimit-remaining"),
                header_f64(&headers, "x-ratelimit-reset-after").and_then(seconds),
                Instant::now(),
            );
            let text = response.text().await?;
            if let Some(tap) = &self.config.tap {
                tap.record(Traffic::Http {
                    method: method.as_str(),
                    path: &path,
                    request_body: body.as_deref(),
                    status,
                    response_body: &text,
                });
            }
            if status == 429 {
                let limit: Option<RateLimitBody> = serde_json::from_str(&text).ok();
                let retry_after = limit
                    .as_ref()
                    .and_then(|limit| seconds(limit.retry_after))
                    .or_else(|| header_f64(&headers, "retry-after").and_then(seconds))
                    .unwrap_or(Duration::from_secs(1));
                if limit
                    .as_ref()
                    .and_then(|limit| limit.code)
                    .is_some_and(|code| SLOWMODE_CODES.contains(&code))
                {
                    return Err(Error::Slowmode { retry_after });
                }
                let global = limit.is_some_and(|limit| limit.global)
                    || headers.contains_key("x-ratelimit-global");
                if global {
                    self.limiter.block_globally(Instant::now() + retry_after);
                }
                if attempt >= self.config.max_retries || retry_after > PATIENCE {
                    return Err(Error::RateLimited { retry_after });
                }
                attempt += 1;
                sleep(retry_after).await;
                continue;
            }
            if (200..300).contains(&status) {
                return Ok(Response { status, body: text });
            }
            return Err(failure(status, &text));
        }
    }

    pub async fn upload(&self, url: &str, bytes: Vec<u8>) -> Result<(), Error> {
        self.config
            .transport
            .upload(url)
            .header(CONTENT_TYPE, "application/octet-stream")
            .body(bytes)
            .send()
            .await?
            .error_for_status()?;
        Ok(())
    }

    async fn send(
        &self,
        endpoint: &Endpoint,
        path: &str,
        body: Option<&str>,
        form: Option<Form>,
        extra: &[(&'static str, String)],
    ) -> Result<wreq::Response, Error> {
        let method = match endpoint.method(self.config.auth.caller()) {
            Method::Get => wreq::Method::GET,
            Method::Post => wreq::Method::POST,
            Method::Patch => wreq::Method::PATCH,
            Method::Put => wreq::Method::PUT,
            Method::Delete => wreq::Method::DELETE,
        };
        let url = format!("{}{path}", self.config.base_url.trim_end_matches('/'));
        let mut request = self.config.transport.api(method, &url);
        if !matches!(endpoint, Endpoint::GetApplicationRpc { .. }) {
            request = request.header(AUTHORIZATION, self.config.auth.header());
            for (name, value) in (self.config.headers)()?
                .into_iter()
                .chain(extra.iter().cloned())
            {
                request = request.header(name, value);
            }
        }
        if let Some(body) = body {
            request = request
                .header(CONTENT_TYPE, "application/json")
                .body(body.to_owned());
        }
        if let Some(form) = form {
            request = request.multipart(form);
        }
        Ok(request.send().await?)
    }
}

pub fn failure(status: u16, text: &str) -> Error {
    let api: Option<ApiError> = serde_json::from_str(text).ok();
    if status == 400 && api.as_ref().is_some_and(|api| api.captcha_key.is_some()) {
        return Error::Captcha(serde_json::from_str(text).unwrap_or_default());
    }
    if status == 401
        && let Some(check) = Check::required(text)
    {
        return Error::CheckNeeded(Box::new(check));
    }
    let Some(api) = api else {
        return Error::Api {
            status,
            code: None,
            message: text.chars().take(200).collect(),
        };
    };
    if api.suspended_user_token.is_some() {
        return Error::Suspended;
    }
    let mut problems = Vec::new();
    if let Some(errors) = &api.errors {
        field_problems(errors, &mut problems);
    }
    Error::Api {
        status,
        code: api.code,
        message: if problems.is_empty() {
            api.message
                .unwrap_or_else(|| text.chars().take(200).collect())
        } else {
            problems.join(" ")
        },
    }
}

fn field_problems(errors: &Value, problems: &mut Vec<String>) {
    match errors {
        Value::Object(fields) => {
            if let Some(message) = fields.get("message").and_then(Value::as_str) {
                if !problems.iter().any(|known| known == message) {
                    problems.push(message.to_owned());
                }
                return;
            }
            for field in fields.values() {
                field_problems(field, problems);
            }
        }
        Value::Array(items) => {
            for item in items {
                field_problems(item, problems);
            }
        }
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => {}
    }
}

fn spoken(wait: Duration) -> String {
    let seconds = wait.as_secs_f64().ceil();
    let (amount, unit) = if seconds < 90.0 {
        (seconds, "second")
    } else if seconds < 90.0 * 60.0 {
        ((seconds / 60.0).ceil(), "minute")
    } else {
        ((seconds / 3600.0).ceil(), "hour")
    };
    let plural = if amount > 1.0 { "s" } else { "" };
    format!("{amount} {unit}{plural}")
}

fn multipart(endpoint: &Endpoint) -> Result<Option<Form>, Error> {
    let Some((payload, files)) = endpoint.form()? else {
        return Ok(None);
    };
    let mut form = Form::new().text("payload_json", payload.to_string());
    for (index, file) in files.iter().enumerate() {
        let mut part = Part::bytes(file.bytes.clone()).file_name(file.name.clone());
        if payload
            .pointer(&format!("/attachments/{index}/waveform"))
            .is_some()
        {
            part = part.mime_str("audio/ogg")?;
        }
        form = form.part(format!("files[{index}]"), part);
    }
    Ok(Some(form))
}

fn header_str<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers.get(name)?.to_str().ok()
}

fn header_u64(headers: &HeaderMap, name: &str) -> Option<u64> {
    header_str(headers, name)?.parse().ok()
}

fn header_f64(headers: &HeaderMap, name: &str) -> Option<f64> {
    header_str(headers, name)?.parse().ok()
}

#[cfg(test)]
mod tests;
