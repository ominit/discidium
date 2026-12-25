use std::fmt::Write as _;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::{env, fs, io};

fn files(folder: &Path, found: &mut Vec<PathBuf>) -> io::Result<()> {
    for item in fs::read_dir(folder)? {
        let path = item?.path();
        if path.is_dir() {
            files(&path, found)?;
        } else {
            found.push(path);
        }
    }
    found.sort();
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let root = PathBuf::from(env::var("CARGO_MANIFEST_DIR")?);
    let mut hasher = DefaultHasher::new();
    let mut list = String::from("&[\n");
    for folder in ["library", "src"] {
        println!("cargo:rerun-if-changed={folder}");
        let mut found = Vec::new();
        files(&root.join(folder), &mut found)?;
        for path in found {
            fs::read(&path)?.hash(&mut hasher);
            let Ok(name) = path.strip_prefix(root.join("library")) else {
                continue;
            };
            let name = name.to_string_lossy().replace('\\', "/");
            if let Some((package, file)) = name.split_once('/')
                && (file.ends_with(".gleam") || file.ends_with(".mjs"))
            {
                writeln!(
                    list,
                    "({package:?}, {file:?}, include_str!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/library/{name}\"))),"
                )?;
            }
        }
    }
    list.push(']');
    fs::write(PathBuf::from(env::var("OUT_DIR")?).join("library.rs"), list)?;
    println!("cargo:rustc-env=SOURCE_KEY={:016x}", hasher.finish());
    Ok(())
}
