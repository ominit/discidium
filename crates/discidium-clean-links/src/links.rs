use regex::{Regex, RegexBuilder};
use serde::Deserialize;
use tracing::warn;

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

struct Provider {
    site: Regex,
    params: Option<Regex>,
    raw: Vec<Regex>,
    exceptions: Option<Regex>,
}

#[derive(Default)]
pub struct Links {
    providers: Vec<Provider>,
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

impl Links {
    pub fn parse(json: &str) -> serde_json::Result<Self> {
        let file: RuleFile = serde_json::from_str(json)?;
        let providers = file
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
            .collect();
        Ok(Self { providers })
    }

    pub fn clean(&self, text: &str, keep: &[String]) -> String {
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
            if keep.iter().any(|site| is_on(url, site)) {
                out.push_str(url);
            } else {
                out.push_str(&self.clean_url(url));
            }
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

pub fn host(url: &str) -> String {
    url.split_once("://")
        .map_or(url, |(_, rest)| rest)
        .split(['/', '?', '#', ':'])
        .next()
        .unwrap_or_default()
        .to_lowercase()
}

fn is_on(url: &str, site: &str) -> bool {
    host(url)
        .strip_suffix(site)
        .is_some_and(|before| before.is_empty() || before.ends_with('.'))
}

#[cfg(test)]
mod tests;
