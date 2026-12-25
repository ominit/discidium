use std::path::Path;

use discidium_plugin::{About, Reach};
use serde::Deserialize;

use crate::internet::Site;

const API: u32 = 1;
const MANIFEST: &str = "plugin.json";

#[derive(Deserialize)]
struct Needs {
    api: u32,
}

#[derive(Deserialize)]
struct Sites {
    #[serde(default)]
    sites: Vec<Site>,
}

pub struct Manifest {
    pub about: About,
    pub sites: Vec<Site>,
}

impl Manifest {
    pub fn open(folder: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(folder.join(MANIFEST))
            .map_err(|error| format!("Could not read {MANIFEST}: {error}"))?;
        let problem =
            |error: serde_json::Error| format!("There is a mistake in {MANIFEST}: {error}");
        let Needs { api } = serde_json::from_str(&text).map_err(problem)?;
        if api > API {
            return Err("This plugin needs a newer version of Discidium.".to_owned());
        }
        let mut about: About = serde_json::from_str(&text).map_err(problem)?;
        let Sites { sites } = serde_json::from_str(&text).map_err(problem)?;
        about
            .reach
            .extend(sites.iter().map(|site| Reach::Site(site.to_string())));
        Ok(Self { about, sites })
    }
}

#[cfg(test)]
mod tests;
