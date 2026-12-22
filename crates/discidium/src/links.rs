use std::path::PathBuf;
use std::sync::mpsc::Sender;

use discidium_core::net::Transport;
use regex::{Regex, RegexBuilder};
use serde::Deserialize;
use tokio::runtime::Handle;
use tracing::{debug, warn};

use crate::state::{Inbox, Wake};

const RULES_URL: &str = "https://raw.githubusercontent.com/ClearURLs/Rules/master/data.min.json";
const TRAILING: &[char] = &[
    '.', ',', ':', ';', '"', '\'', '>', ')', '|', ']', '*', '_', '~', '!', '?',
];

#[derive(Deserialize)]
struct RuleFile {
    providers: serde_json::Map<String, serde_json::Value>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ProviderRules {
    url_pattern: String,
    #[serde(default)]
    rules: Vec<String>,
    #[serde(default)]
    raw_rules: Vec<String>,
    #[serde(default)]
    exceptions: Vec<String>,
}

pub struct Provider {
    site: Regex,
    params: Option<Regex>,
    raw: Vec<Regex>,
    exceptions: Option<Regex>,
}

#[derive(Default)]
pub struct Links {
    providers: Vec<Provider>,
    requested: bool,
}

fn compile(pattern: &str) -> Option<Regex> {
    RegexBuilder::new(pattern)
        .case_insensitive(true)
        .size_limit(1 << 24)
        .build()
        .inspect_err(|error| warn!(%error, "skipping a link rule"))
        .ok()
}

fn any_of(patterns: &[String], whole: bool) -> Option<Regex> {
    let usable: Vec<String> = patterns
        .iter()
        .filter(|pattern| compile(pattern).is_some())
        .map(|pattern| format!("(?:{pattern})"))
        .collect();
    if usable.is_empty() {
        return None;
    }
    let joined = usable.join("|");
    compile(&if whole {
        format!("^(?:{joined})$")
    } else {
        joined
    })
}

pub fn parse_rules(json: &str) -> serde_json::Result<Vec<Provider>> {
    let file: RuleFile = serde_json::from_str(json)?;
    Ok(file
        .providers
        .into_iter()
        .filter_map(|(name, provider)| {
            let provider: ProviderRules = serde_json::from_value(provider)
                .inspect_err(|error| warn!(%error, %name, "skipping a link rule"))
                .ok()?;
            Some(Provider {
                site: compile(&provider.url_pattern)?,
                params: any_of(&provider.rules, true),
                raw: provider
                    .raw_rules
                    .iter()
                    .filter_map(|rule| compile(rule))
                    .collect(),
                exceptions: any_of(&provider.exceptions, false),
            })
        })
        .collect())
}

impl Links {
    pub fn load(
        &mut self,
        transport: Transport,
        file: PathBuf,
        runtime: &Handle,
        inbox: Sender<Inbox>,
        wake: Wake,
    ) {
        if std::mem::replace(&mut self.requested, true) {
            return;
        }
        runtime.spawn(async move {
            if let Ok(saved) = tokio::fs::read_to_string(&file).await {
                publish(saved, &inbox, &wake).await;
            }
            let fresh = match download(&transport).await {
                Ok(fresh) => fresh,
                Err(error) => {
                    debug!(%error, "could not update the link rules");
                    return;
                }
            };
            if publish(fresh.clone(), &inbox, &wake).await
                && let Err(error) = tokio::fs::write(&file, fresh).await
            {
                warn!(%error, "could not save the link rules");
            }
        });
    }

    pub fn loaded(&mut self, providers: Vec<Provider>) {
        self.providers = providers;
    }

    pub fn clean(&self, text: &str) -> String {
        let mut out = String::with_capacity(text.len());
        let mut rest = text;
        while let Some(start) = next_link(rest) {
            let (before, link) = rest.split_at(start);
            out.push_str(before);
            let end = link
                .find(|c: char| c.is_whitespace() || c == '<' || c == '>')
                .unwrap_or(link.len());
            let (link, after) = link.split_at(end);
            let url = link.trim_end_matches(TRAILING);
            out.push_str(&self.clean_url(url));
            out.push_str(link.get(url.len()..).unwrap_or_default());
            rest = after;
        }
        out.push_str(rest);
        out
    }

    fn clean_url(&self, url: &str) -> String {
        let mut url = url.to_owned();
        for provider in &self.providers {
            if !provider.site.is_match(&url)
                || provider
                    .exceptions
                    .as_ref()
                    .is_some_and(|exceptions| exceptions.is_match(&url))
            {
                continue;
            }
            if let Some(params) = &provider.params {
                url = without_params(&url, params);
            }
            for rule in &provider.raw {
                url = rule.replace_all(&url, "").into_owned();
            }
        }
        url
    }
}

fn next_link(text: &str) -> Option<usize> {
    [text.find("https://"), text.find("http://")]
        .into_iter()
        .flatten()
        .min()
}

fn without_params(url: &str, tracking: &Regex) -> String {
    let (address, fragment) = match url.split_once('#') {
        Some((address, fragment)) => (address, Some(fragment)),
        None => (url, None),
    };
    let Some((page, query)) = address.split_once('?') else {
        return url.to_owned();
    };
    let kept: Vec<&str> = query
        .split('&')
        .filter(|pair| !tracking.is_match(pair.split('=').next().unwrap_or_default()))
        .collect();
    let mut cleaned = page.to_owned();
    if !kept.is_empty() {
        cleaned.push('?');
        cleaned.push_str(&kept.join("&"));
    }
    if let Some(fragment) = fragment {
        cleaned.push('#');
        cleaned.push_str(fragment);
    }
    cleaned
}

async fn download(
    transport: &Transport,
) -> Result<String, Box<dyn std::error::Error + Send + Sync>> {
    let response = transport.page(RULES_URL).send().await?.error_for_status()?;
    Ok(response.text().await?)
}

async fn publish(json: String, inbox: &Sender<Inbox>, wake: &Wake) -> bool {
    let parsed = tokio::task::spawn_blocking(move || parse_rules(&json)).await;
    let Ok(Ok(rules)) = parsed else {
        warn!("could not read the link rules");
        return false;
    };
    if inbox.send(Inbox::LinkRules(rules)).is_ok() {
        wake();
    }
    true
}

#[cfg(test)]
mod tests;
