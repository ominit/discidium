use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use axum::Router;
use axum::http::header::{CACHE_CONTROL, CONTENT_TYPE};
use axum::routing::get;
use discidium_core::LoginError;
use discidium_core::http::Captcha;
use serde_json::json;
use tokio::net::TcpListener;
use tokio::sync::oneshot;
use tokio::time::timeout;
use tracing::warn;

const PATIENCE: Duration = Duration::from_mins(10);
const PAGE: &str = include_str!("captcha/page.html");
const PATH_LETTERS: usize = 32;

pub async fn solve(captcha: Captcha, show: impl FnOnce(String)) -> Result<String, LoginError> {
    let page = page(&captcha)?;
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(unavailable)?;
    let address = listener.local_addr().map_err(unavailable)?;
    let path: String = std::iter::repeat_with(fastrand::alphanumeric)
        .take(PATH_LETTERS)
        .collect();
    let (answer, answered) = oneshot::channel();
    let answer = Arc::new(Mutex::new(Some(answer)));
    let router = Router::new().route(
        &format!("/{path}"),
        get(|| async {
            (
                [
                    (CONTENT_TYPE, "text/html; charset=utf-8"),
                    (CACHE_CONTROL, "no-store"),
                ],
                page,
            )
        })
        .post(|key: String| async move {
            let waiting = answer.lock().unwrap_or_else(PoisonError::into_inner).take();
            if let Some(waiting) = waiting {
                let _ = waiting.send(key);
            }
        }),
    );
    let (_open, closed) = oneshot::channel::<()>();
    tokio::spawn(async move {
        let served = axum::serve(listener, router)
            .with_graceful_shutdown(async {
                let _ = closed.await;
            })
            .await;
        if let Err(error) = served {
            warn!(%error, "the CAPTCHA page stopped");
        }
    });
    show(format!("http://{address}/{path}"));
    match timeout(PATIENCE, answered).await {
        Ok(Ok(key)) => Ok(key),
        Ok(Err(_)) | Err(_) => Err(LoginError::CaptchaTimedOut),
    }
}

fn page(captcha: &Captcha) -> Result<String, LoginError> {
    let site_key = match (captcha.service.as_deref(), &captcha.site_key) {
        (Some("hcaptcha") | None, Some(site_key)) => site_key,
        (service, _) => {
            return Err(unavailable(format!(
                "Discidium doesn't support {}",
                service.unwrap_or("this kind")
            )));
        }
    };
    let settings = json!({
        "siteKey": site_key,
        "requestData": captcha.request_data,
        "invisible": captcha.invisible,
    });
    Ok(PAGE.replace(
        "{{settings}}",
        &settings.to_string().replace('<', "\\u003c"),
    ))
}

fn unavailable(error: impl std::fmt::Display) -> LoginError {
    LoginError::CaptchaUnavailable(error.to_string())
}

#[cfg(test)]
mod tests;
