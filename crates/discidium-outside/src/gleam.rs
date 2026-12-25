mod check;
mod compile;
mod memory;
mod run;
mod shake;
mod source;
mod store;

use std::path::Path;

pub use compile::{Modules, compile};
pub use run::Gleam;
pub use source::Source;

pub fn is_here(folder: &Path) -> bool {
    folder.join("src").join(source::MAIN).is_file()
}

pub fn prepare(
    folder: &Path,
    cache: Option<&Path>,
    compile: impl FnOnce(&[Source]) -> Result<Modules, String>,
) -> Result<Modules, String> {
    let sources = source::read(folder)?;
    let store = cache.map(|cache| store::Store::new(cache, folder, &sources));
    if let Some(modules) = store.as_ref().and_then(store::Store::load) {
        return Ok(modules);
    }
    let modules = compile(&sources)?;
    if let Some(store) = store {
        store.save(&modules);
    }
    Ok(modules)
}
