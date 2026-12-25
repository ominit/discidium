use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use discidium_core::net::client::header::{CONTENT_LENGTH, HOST, HeaderName, TRANSFER_ENCODING};
use discidium_core::net::client::redirect::Policy;
use discidium_core::net::client::{Client, Method, Response, Uri};
use http_body_util::{BodyExt, Limited};
use serde::Deserialize;
use tokio::runtime::Handle;
use tokio::sync::Semaphore;

use crate::protocol::{Fetch, Fetched};

const REDIRECTS: usize = 10;
const LONGEST_FETCH: Duration = Duration::from_secs(30);
const BIGGEST_ANSWER: usize = 2 * 1024 * 1024;
const AT_ONCE: usize = 8;
const DISCORD: [&str; 14] = [
    "dis.gd",
    "discord.co",
    "discord.com",
    "discord.design",
    "discord.dev",
    "discord.gg",
    "discord.gift",
    "discord.gifts",
    "discord.media",
    "discord.new",
    "discord.store",
    "discordapp.com",
    "discordapp.net",
    "discordsays.com",
];

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(try_from = "String")]
pub struct Site {
    https: bool,
    host: String,
    port: Option<u16>,
}

impl TryFrom<String> for Site {
    type Error = String;

    fn try_from(text: String) -> Result<Self, String> {
        let wrong = || format!("\"{text}\" is not a site. Write it like \"api.example.com\"");
        let full = if text.contains("://") {
            text.clone()
        } else {
            format!("https://{text}")
        };
        let uri = Uri::try_from(&full).map_err(|_unreadable| wrong())?;
        let site = Self::of(&uri).ok_or_else(wrong)?;
        if !uri.path().trim_matches('/').is_empty()
            || uri.query().is_some()
            || site.host.contains('*')
        {
            return Err(wrong());
        }
        if site.is_discord() {
            return Err(format!("plugins can't connect to Discord ({text})"));
        }
        Ok(site)
    }
}

impl fmt::Display for Site {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if !self.https {
            f.write_str("http://")?;
        }
        f.write_str(&self.host)?;
        self.port.map_or(Ok(()), |port| write!(f, ":{port}"))
    }
}

impl Site {
    fn of(uri: &Uri) -> Option<Self> {
        let https = match uri.scheme_str()? {
            "https" => true,
            "http" => false,
            _ => return None,
        };
        let host = uri.host()?.trim_end_matches('.').to_ascii_lowercase();
        let usual = if https { 443 } else { 80 };
        (!host.is_empty()).then(|| Self {
            https,
            host,
            port: uri.port_u16().filter(|port| *port != usual),
        })
    }

    fn is_discord(&self) -> bool {
        DISCORD.iter().any(|domain| {
            self.host
                .strip_suffix(domain)
                .is_some_and(|before| before.is_empty() || before.ends_with('.'))
        })
    }
}

fn check(uri: &Uri, sites: &[Site]) -> Result<(), String> {
    let site = Site::of(uri).ok_or_else(|| format!("{uri} is not a web address"))?;
    if site.is_discord() {
        return Err("plugins can't connect to Discord".to_owned());
    }
    if sites.contains(&site) {
        return Ok(());
    }
    Err(format!(
        "add \"{site}\" to \"sites\" in plugin.json to connect to it"
    ))
}

#[derive(Clone)]
pub struct Internet {
    client: Client,
    runtime: Handle,
}

pub(crate) struct Access {
    internet: Option<Internet>,
    sites: Arc<[Site]>,
    slots: Arc<Semaphore>,
}

impl Internet {
    pub const fn new(client: Client, runtime: Handle) -> Self {
        Self { client, runtime }
    }
}

impl Access {
    pub fn new(internet: Option<Internet>, sites: &[Site]) -> Self {
        Self {
            internet,
            sites: sites.into(),
            slots: Arc::new(Semaphore::new(AT_ONCE)),
        }
    }

    pub fn fetch(
        &self,
        fetch: Fetch,
        done: impl FnOnce(Fetched) + Send + 'static,
    ) -> Result<(), String> {
        let uri = Uri::try_from(&fetch.url)
            .map_err(|_unreadable| format!("\"{}\" is not a web address", fetch.url))?;
        check(&uri, &self.sites)?;
        let Some(Internet { client, runtime }) = self.internet.clone() else {
            return Err("there is no internet access".to_owned());
        };
        let (sites, slots) = (Arc::clone(&self.sites), Arc::clone(&self.slots));
        runtime.spawn(async move {
            let _slot = slots.acquire().await;
            let asked = tokio::time::timeout(LONGEST_FETCH, ask(&client, uri, fetch, sites));
            done(match asked.await {
                Ok(Ok(fetched)) => fetched,
                Ok(Err(why)) => Fetched::Failure(why),
                Err(_late) => Fetched::Failure("the site took too long to answer".to_owned()),
            });
        });
        Ok(())
    }
}

async fn ask(
    client: &Client,
    uri: Uri,
    fetch: Fetch,
    sites: Arc<[Site]>,
) -> Result<Fetched, String> {
    let method = Method::from_bytes(fetch.method.as_bytes())
        .map_err(|_unknown| format!("{} is not a method", fetch.method))?;
    let policy = Policy::custom(move |attempt| {
        if attempt.previous.len() > REDIRECTS {
            attempt.error("the site redirected too many times")
        } else if let Err(why) = check(&attempt.uri, &sites) {
            attempt.error(why)
        } else {
            attempt.follow()
        }
    });
    let mut request = client.request(method, uri).redirect(policy);
    for (name, value) in fetch.headers {
        let known = HeaderName::from_bytes(name.as_bytes())
            .map_err(|_unreadable| format!("\"{name}\" can't be a header"))?;
        if [HOST, CONTENT_LENGTH, TRANSFER_ENCODING].contains(&known) {
            return Err(format!("plugins can't set the {known} header"));
        }
        request = request.header(known, value);
    }
    if !fetch.body.is_empty() {
        request = request.body(fetch.body);
    }
    let response = request.send().await.map_err(|error| explain(&error))?;
    read(response).await
}

async fn read(response: Response) -> Result<Fetched, String> {
    let status = response.status().as_u16();
    let headers = response
        .headers()
        .iter()
        .filter_map(|(name, value)| {
            Some((name.as_str().to_owned(), value.to_str().ok()?.to_owned()))
        })
        .collect();
    let body = Limited::new(response, BIGGEST_ANSWER)
        .collect()
        .await
        .map_err(|error| explain(error.as_ref()))?
        .to_bytes();
    Ok(Fetched::Response {
        status,
        headers,
        body: String::from_utf8_lossy(&body).into_owned(),
    })
}

fn explain(error: &(dyn std::error::Error + 'static)) -> String {
    let mut deepest = error;
    while let Some(source) = deepest.source() {
        deepest = source;
    }
    deepest.to_string()
}

#[cfg(test)]
mod tests;
