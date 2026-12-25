use std::sync::{Arc, LazyLock, OnceLock};

use tracing::warn;
use wreq::header::{
    ACCEPT, ACCEPT_ENCODING, ACCEPT_LANGUAGE, HeaderMap, HeaderName, HeaderValue, ORIGIN,
    OrigHeaderMap, REFERER, USER_AGENT,
};
use wreq::redirect::Policy;
use wreq::tls::trust::CertStore;
use wreq::{Client, ClientBuilder, Emulation, IntoEmulation, Method, RequestBuilder};
use wreq_util::{Platform, Profile};

use crate::Cookies;

pub const ORIGIN_URL: &str = "https://discord.com";
const APP_URL: &str = "https://discord.com/channels/@me";
const LOGIN_URL: &str = "https://discord.com/login";
const REDIRECTS: usize = 10;

const REQUEST_ORDER: &[&str] = &[
    "content-length",
    "sec-ch-ua-platform",
    "authorization",
    "x-debug-options",
    "sec-ch-ua",
    "sec-ch-ua-mobile",
    "x-discord-timezone",
    "x-super-properties",
    "x-discord-locale",
    "upgrade-insecure-requests",
    "user-agent",
    "content-type",
    "accept",
    "origin",
    "sec-fetch-site",
    "sec-fetch-mode",
    "sec-fetch-user",
    "sec-fetch-dest",
    "referer",
    "accept-encoding",
    "accept-language",
    "cookie",
    "priority",
];

const WEBSOCKET_ORDER: &[&str] = &[
    "Host",
    "Connection",
    "Pragma",
    "Cache-Control",
    "User-Agent",
    "Upgrade",
    "Origin",
    "Sec-WebSocket-Version",
    "Accept-Encoding",
    "Accept-Language",
    "Cookie",
    "Sec-WebSocket-Key",
];

static BROWSER: LazyLock<Emulation> = LazyLock::new(|| {
    let platform = match std::env::consts::OS {
        "macos" => Platform::MacOS,
        "windows" => Platform::Windows,
        _ => Platform::Linux,
    };
    wreq_util::Emulation::builder()
        .profile(Profile::Chrome157)
        .platform(platform)
        .build()
        .into_emulation()
});

pub fn browser_user_agent() -> &'static str {
    BROWSER
        .headers
        .get(USER_AGENT)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
}

pub fn browser_version() -> &'static str {
    browser_user_agent()
        .split_once("Chrome/")
        .and_then(|(_, rest)| rest.split(' ').next())
        .unwrap_or_default()
}

#[derive(Clone)]
pub struct Transport {
    http: Client,
    websocket: Client,
    browser: bool,
}

impl Transport {
    pub fn browser(cookies: &Arc<Cookies>, accept_language: &str) -> wreq::Result<Self> {
        let language = HeaderValue::from_str(accept_language)
            .unwrap_or_else(|_invalid| HeaderValue::from_static("en-US,en;q=0.9"));
        let client = |names: &[&'static str], order: &[&'static str]| {
            let mut profile = BROWSER.clone();
            profile.headers = names
                .iter()
                .filter_map(|name| {
                    let value = BROWSER.headers.get(*name)?;
                    Some((HeaderName::from_static(name), value.clone()))
                })
                .collect::<HeaderMap>();
            profile.headers.insert(
                ACCEPT_ENCODING,
                HeaderValue::from_static("gzip, deflate, br, zstd"),
            );
            profile.headers.insert(ACCEPT_LANGUAGE, language.clone());
            profile.orig_headers = OrigHeaderMap::new();
            for name in order {
                profile.orig_headers.insert(*name);
            }
            trusted()
                .emulation(profile)
                .cookie_provider(Arc::clone(cookies))
        };
        Ok(Self {
            http: client(
                &[
                    "sec-ch-ua",
                    "sec-ch-ua-mobile",
                    "sec-ch-ua-platform",
                    "user-agent",
                ],
                REQUEST_ORDER,
            )
            .redirect(Policy::limited(REDIRECTS))
            .build()?,
            websocket: client(&["user-agent"], WEBSOCKET_ORDER)
                .http1_only()
                .build()?,
            browser: true,
        })
    }

    pub fn bot() -> wreq::Result<Self> {
        Ok(Self {
            http: trusted().redirect(Policy::limited(REDIRECTS)).build()?,
            websocket: trusted().http1_only().build()?,
            browser: false,
        })
    }

    pub fn api(&self, method: Method, url: &str) -> RequestBuilder {
        self.api_from(APP_URL, method, url)
    }

    pub fn logged_out_api(&self, method: Method, url: &str) -> RequestBuilder {
        self.api_from(LOGIN_URL, method, url)
    }

    fn api_from(&self, page: &'static str, method: Method, url: &str) -> RequestBuilder {
        let sends_origin = method != Method::GET;
        let request = self.http.request(method, url);
        if !self.browser {
            return request;
        }
        let request = request
            .header(ACCEPT, "*/*")
            .header("sec-fetch-site", "same-origin")
            .header("sec-fetch-mode", "cors")
            .header("sec-fetch-dest", "empty")
            .header(REFERER, page)
            .header("priority", "u=1, i");
        if sends_origin {
            request.header(ORIGIN, ORIGIN_URL)
        } else {
            request
        }
    }

    pub fn page(&self, url: &str) -> RequestBuilder {
        let mut request = self.http.get(url);
        if self.browser {
            for name in [
                "upgrade-insecure-requests",
                "accept",
                "sec-fetch-site",
                "sec-fetch-mode",
                "sec-fetch-user",
                "sec-fetch-dest",
                "priority",
            ] {
                if let Some(value) = BROWSER.headers.get(name) {
                    request = request.header(name, value.clone());
                }
            }
        }
        request
    }

    pub fn upload(&self, url: &str) -> RequestBuilder {
        self.cross_site(self.http.put(url))
    }

    pub fn data(&self, url: &str) -> RequestBuilder {
        self.cross_site(self.http.get(url))
    }

    fn cross_site(&self, request: RequestBuilder) -> RequestBuilder {
        if !self.browser {
            return request;
        }
        request
            .header(ACCEPT, "*/*")
            .header(ORIGIN, ORIGIN_URL)
            .header("sec-fetch-site", "cross-site")
            .header("sec-fetch-mode", "cors")
            .header("sec-fetch-dest", "empty")
            .header(REFERER, "https://discord.com/")
            .header("priority", "u=1, i")
    }

    pub fn image(&self, url: &str) -> RequestBuilder {
        let request = self.http.get(url);
        if !self.browser {
            return request;
        }
        request
            .header(ACCEPT, "image/webp,image/apng,image/*,*/*;q=0.8")
            .header("sec-fetch-site", "cross-site")
            .header("sec-fetch-mode", "no-cors")
            .header("sec-fetch-dest", "image")
            .header(REFERER, "https://discord.com/")
            .header("priority", "i")
    }

    pub(crate) const fn websocket_client(&self) -> &Client {
        &self.websocket
    }

    pub(crate) const fn is_browser(&self) -> bool {
        self.browser
    }
}

pub fn plain_client() -> wreq::Result<Client> {
    trusted()
        .user_agent("Discidium")
        .redirect(Policy::none())
        .build()
}

fn trusted() -> ClientBuilder {
    static ROOTS: OnceLock<Option<CertStore>> = OnceLock::new();
    let roots = ROOTS.get_or_init(|| {
        let loaded = rustls_native_certs::load_native_certs();
        for error in &loaded.errors {
            warn!(%error, "could not read a system certificate");
        }
        CertStore::from_der_certs(loaded.certs.iter().map(AsRef::<[u8]>::as_ref))
            .inspect_err(|error| warn!(%error, "could not use the system certificates"))
            .ok()
    });
    let client = Client::builder();
    match roots {
        Some(roots) => client.tls_cert_store(roots.clone()),
        None => client,
    }
}

#[cfg(test)]
mod tests;
