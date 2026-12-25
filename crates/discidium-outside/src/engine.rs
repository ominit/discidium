use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use crate::gleam::{self, Gleam, Modules, Source};

pub const LONGEST_RUN: Duration = Duration::from_secs(2);
pub const MEMORY: usize = 64 * 1024 * 1024;

pub type Compile = Arc<dyn Fn(&[Source]) -> Result<Modules, String> + Send + Sync>;

pub trait Engine {
    fn give(&mut self, job: &str) -> Result<String, String>;
}

pub fn open(
    folder: &Path,
    cache: Option<&Path>,
    compile: &Compile,
    stopped: Arc<AtomicBool>,
) -> Result<Box<dyn Engine>, String> {
    if gleam::is_here(folder) {
        let modules = gleam::prepare(folder, cache, |sources| compile(sources))?;
        return Ok(Box::new(Gleam::new(modules, stopped)?));
    }
    Err("there is no src/main.gleam".to_owned())
}
