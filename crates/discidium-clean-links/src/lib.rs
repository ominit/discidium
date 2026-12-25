mod links;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, PoisonError, RwLock};

use discidium_core::Middleware;
use discidium_core::net::Transport;
use discidium_plugin::{About, Host, Kind, Plugin, Reach, Setting, Values};
use tokio::runtime::Handle;
use tracing::{debug, warn};

use crate::links::{Links, host};

const RULES_SITE: &str = "raw.githubusercontent.com";
const RULES_PATH: &str = "ClearURLs/Rules/master/data.min.json";
const KEEP: &str = "keep";

pub struct Source {
    pub transport: Transport,
    pub file: PathBuf,
    pub runtime: Handle,
}

pub struct CleanLinks {
    about: About,
    source: Option<Source>,
    asked: AtomicBool,
    links: Arc<RwLock<Links>>,
    keep: RwLock<Vec<String>>,
}

impl CleanLinks {
    pub fn new(source: Option<Source>) -> Self {
        Self {
            about: About {
                name: "Remove tracking from links".to_owned(),
                description: "Cleans links when you send or edit a message. The rules come from the ClearURLs project on GitHub.".to_owned(),
                author: None,
                version: None,
                reach: vec![Reach::Outgoing, Reach::Site(RULES_SITE.to_owned())],
                settings: vec![Setting {
                    key: KEEP.to_owned(),
                    label: "Leave these sites alone".to_owned(),
                    kind: Kind::Text {
                        default: String::new(),
                        placeholder: "example.com, example.org".to_owned(),
                    },
                }],
            },
            source,
            asked: AtomicBool::new(false),
            links: Arc::default(),
            keep: RwLock::default(),
        }
    }

    pub fn with_rules(json: &str) -> serde_json::Result<Self> {
        let plugin = Self::new(None);
        set(&plugin.links, Links::parse(json)?);
        Ok(plugin)
    }

    fn load_rules(&self) {
        let Some(source) = &self.source else {
            return;
        };
        if self.asked.swap(true, Ordering::Relaxed) {
            return;
        }
        source.runtime.spawn(load(
            source.transport.clone(),
            source.file.clone(),
            Arc::clone(&self.links),
        ));
    }
}

fn set<T>(slot: &RwLock<T>, value: T) {
    *slot.write().unwrap_or_else(PoisonError::into_inner) = value;
}

async fn load(transport: Transport, file: PathBuf, links: Arc<RwLock<Links>>) {
    if let Ok(saved) = tokio::fs::read_to_string(&file).await {
        read(saved, &links).await;
    }
    let fresh = match download(&transport).await {
        Ok(fresh) => fresh,
        Err(error) => {
            debug!(%error, "could not update the link rules");
            return;
        }
    };
    if read(fresh.clone(), &links).await
        && let Err(error) = tokio::fs::write(&file, fresh).await
    {
        warn!(%error, "could not save the link rules");
    }
}

async fn read(json: String, links: &RwLock<Links>) -> bool {
    let parsed = tokio::task::spawn_blocking(move || Links::parse(&json)).await;
    let Ok(Ok(rules)) = parsed else {
        warn!("could not read the link rules");
        return false;
    };
    set(links, rules);
    true
}

async fn download(
    transport: &Transport,
) -> Result<String, Box<dyn std::error::Error + Send + Sync>> {
    let url = format!("https://{RULES_SITE}/{RULES_PATH}");
    let response = transport.page(&url).send().await?.error_for_status()?;
    Ok(response.text().await?)
}

impl Plugin for CleanLinks {
    fn about(&self) -> &About {
        &self.about
    }

    fn start(&self, _host: Host, values: &Values) {
        self.configure(values);
        self.load_rules();
    }

    fn stop(&self) {}

    fn configure(&self, values: &Values) {
        let keep = values
            .text(KEEP)
            .split([',', ' '])
            .filter(|site| !site.is_empty())
            .map(host)
            .collect();
        set(&self.keep, keep);
    }

    fn compose(&self, text: &mut String) {
        let keep = self.keep.read().unwrap_or_else(PoisonError::into_inner);
        let links = self.links.read().unwrap_or_else(PoisonError::into_inner);
        *text = links.clean(text, &keep);
    }
}

impl Middleware for CleanLinks {
    fn name(&self) -> &str {
        &self.about.name
    }
}
