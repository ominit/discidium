use std::path::Path;

use rune_update::win_install::resources::{Resources, embed};

fn main() -> Result<(), String> {
    println!("cargo:rerun-if-env-changed=DISCIDIUM_VERSION");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return Ok(());
    }
    let version =
        std::env::var("DISCIDIUM_VERSION").unwrap_or_else(|_| env!("CARGO_PKG_VERSION").to_owned());
    let assets = Path::new("../discidium/assets");
    let icon = assets.join("icon/icon.ico");
    let manifest = assets.join("windows/app.manifest");
    let resources = Resources::new(&icon, &manifest, "discidium-setup.exe", &version);
    embed(&resources.names("Install Discidium", "Discidium", "ominit"))
}
