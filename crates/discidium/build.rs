use std::path::Path;

use rune_update::win_install::resources::{Resources, embed};

fn main() -> Result<(), String> {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=DISCIDIUM_VERSION");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return Ok(());
    }
    let version = std::env::var("DISCIDIUM_VERSION")
        .unwrap_or_else(|_unset| env!("CARGO_PKG_VERSION").to_owned());
    let resources = Resources::new(
        Path::new("assets/icon/icon.ico"),
        Path::new("assets/windows/app.manifest"),
        "discidium.exe",
        &version,
    );
    embed(&resources.names("Discidium", "Discidium", "ominit"))
}
