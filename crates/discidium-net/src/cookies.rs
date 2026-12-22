use std::sync::{Mutex, PoisonError};

use serde::{Deserialize, Serialize};
use tracing::warn;
use wreq::Uri;
use wreq::Version;
use wreq::cookie::{CookieStore, Cookies as Selected, Jar};
use wreq::header::HeaderValue;

type OnChange = Box<dyn Fn(String) + Send>;

#[derive(Serialize, Deserialize)]
struct Saved {
    host: String,
    cookie: String,
}

#[derive(Default)]
pub struct Cookies {
    jar: Jar,
    persist: Option<Mutex<Persist>>,
}

struct Persist {
    last: String,
    on_change: OnChange,
}

impl Cookies {
    pub fn restore(saved: &str, on_change: impl Fn(String) + Send + 'static) -> Self {
        let jar = Jar::default();
        if !saved.is_empty() {
            match serde_json::from_str::<Vec<Saved>>(saved) {
                Ok(cookies) => {
                    for Saved { host, cookie } in cookies {
                        jar.add(cookie, format!("https://{host}/"));
                    }
                }
                Err(error) => warn!(%error, "ignoring unreadable cookies"),
            }
        }
        let last = encode(&jar);
        Self {
            jar,
            persist: Some(Mutex::new(Persist {
                last,
                on_change: Box::new(on_change),
            })),
        }
    }
}

fn encode(jar: &Jar) -> String {
    let cookies: Vec<Saved> = jar
        .get_all()
        .filter(|cookie| cookie.expires().is_some())
        .filter_map(|cookie| {
            Some(Saved {
                host: cookie.host()?.to_string(),
                cookie: cookie.to_string(),
            })
        })
        .collect();
    serde_json::to_string(&cookies).unwrap_or_default()
}

impl CookieStore for Cookies {
    fn set_cookies(&self, headers: &mut dyn Iterator<Item = &HeaderValue>, uri: &Uri) {
        self.jar.set_cookies(headers, uri);
        let Some(persist) = &self.persist else {
            return;
        };
        let mut persist = persist.lock().unwrap_or_else(PoisonError::into_inner);
        let now = encode(&self.jar);
        if persist.last != now {
            persist.last.clone_from(&now);
            (persist.on_change)(now);
        }
    }

    fn cookies(&self, uri: &Uri, version: Version) -> Selected {
        self.jar.cookies(uri, version)
    }
}

#[cfg(test)]
mod tests;
