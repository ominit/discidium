use std::error::Error;
use std::path::PathBuf;
use std::{env, fs};

use serde_json::Value;
use sha2::{Digest, Sha256};

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = env::args_os().skip(1).map(PathBuf::from);
    let launcher = args.next().ok_or("Missing launcher")?;
    let setup = args.next().ok_or("Missing setup executable")?;
    let manifest = setup.with_file_name("discidium.bundle.json");
    let mut bundle: Value = serde_json::from_slice(&fs::read(&manifest)?)?;
    let artifact = bundle
        .get_mut("artifacts")
        .and_then(Value::as_array_mut)
        .and_then(|files| files.iter_mut().find(|file| file["format"] == "win-setup"))
        .ok_or("Missing win-setup artifact")?;
    let exe = discidium_setup::Archive::read(&fs::read(&setup)?)?.with_launcher(&launcher)?;
    let hash: String = Sha256::digest(&exe)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    artifact["bytes"] = exe.len().into();
    artifact["sha256"] = hash.into();
    artifact["blake3"] = Value::Null;
    fs::write(setup, exe)?;
    fs::write(manifest, serde_json::to_vec_pretty(&bundle)?)?;
    Ok(())
}
