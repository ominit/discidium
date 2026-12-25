use std::io::{self, stdin, stdout};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::io::AsyncWriteExt;

use crate::gleam;
use crate::launch::without_window;
use crate::manifest::Manifest;

pub const CHECK: &str = "--check-plugins";
const PATIENCE: Duration = Duration::from_secs(40);

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Warning {
    pub plugin: String,
    pub trouble: String,
}

pub fn answer() -> io::Result<()> {
    let folders: Vec<PathBuf> = serde_json::from_reader(stdin().lock())?;
    let warnings: Vec<_> = folders.iter().map(|folder| warning(folder)).collect();
    serde_json::to_writer(stdout().lock(), &warnings)?;
    Ok(())
}

fn warning(folder: &Path) -> Option<Warning> {
    let manifest = Manifest::open(folder);
    let works = manifest
        .as_ref()
        .is_ok_and(|_| gleam::prepare(folder, None, gleam::compile).is_ok());
    if works {
        return None;
    }
    let plugin = manifest.map_or_else(
        |_problem| {
            let name = folder.file_name().unwrap_or_default();
            name.to_string_lossy().into_owned()
        },
        |manifest| manifest.about.name,
    );
    Some(Warning {
        plugin,
        trouble: "Incompatible".to_owned(),
    })
}

pub async fn warnings(mut version: Command, folders: &[PathBuf]) -> io::Result<Vec<Warning>> {
    version
        .arg(CHECK)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    without_window(&mut version);
    let mut version = tokio::process::Command::from(version)
        .kill_on_drop(true)
        .spawn()?;
    let asked = serde_json::to_vec(folders)?;
    let answered = async {
        if let Some(mut input) = version.stdin.take() {
            input.write_all(&asked).await?;
        }
        version.wait_with_output().await
    };
    let answered = tokio::time::timeout(PATIENCE, answered).await??;
    let warnings: Vec<Option<Warning>> = serde_json::from_slice(&answered.stdout)?;
    Ok(warnings.into_iter().flatten().collect())
}
