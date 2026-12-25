use std::path::Path;

pub const MAIN: &str = "main.gleam";
const DEEPEST: usize = 8;
const MOST_CODE: usize = 4 * 1024 * 1024;
const OTHER_CODE: [&str; 8] = ["cjs", "erl", "ex", "hrl", "js", "jsx", "mjs", "ts"];

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Source {
    pub name: String,
    pub code: String,
}

impl Source {
    pub fn module(&self) -> &str {
        self.name.strip_suffix(".gleam").unwrap_or(&self.name)
    }
}

pub fn read(folder: &Path) -> Result<Vec<Source>, String> {
    let mut found = Vec::new();
    look(&folder.join("src"), "", DEEPEST, &mut found)?;
    if !found.iter().any(|source| source.name == MAIN) {
        return Err(format!("there is no src/{MAIN}"));
    }
    if found.iter().map(|source| source.code.len()).sum::<usize>() > MOST_CODE {
        return Err(format!(
            "it has more than {} MB of code",
            MOST_CODE / 1024 / 1024
        ));
    }
    found.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(found)
}

fn look(folder: &Path, under: &str, deeper: usize, found: &mut Vec<Source>) -> Result<(), String> {
    let Ok(inside) = std::fs::read_dir(folder) else {
        return Ok(());
    };
    for path in inside.filter_map(|item| Some(item.ok()?.path())) {
        let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        let name = format!("{under}{name}");
        let kind = path.extension().and_then(|kind| kind.to_str());
        if path.is_dir() {
            if deeper > 0 {
                look(&path, &format!("{name}/"), deeper - 1, found)?;
            }
        } else if kind == Some("gleam") {
            let code = std::fs::read_to_string(&path)
                .map_err(|error| format!("src/{name} could not be read: {error}"))?;
            found.push(Source { name, code });
        } else if kind.is_some_and(|kind| OTHER_CODE.contains(&kind)) {
            return Err(format!(
                "plugins can only be written in Gleam, and it has src/{name}"
            ));
        }
    }
    Ok(())
}
