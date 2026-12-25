use camino::Utf8PathBuf;
use gleam_core::Error;
use gleam_core::ast::Definition;
use gleam_core::build::Module;
use gleam_core::parse::parse_module;
use gleam_core::warning::WarningEmitter;

use super::source::{MAIN, Source};

const OURS: [&str; 3] = ["discidium", "gleam", "gleam_stdlib"];

pub fn check(sources: &[Source]) -> Result<(), String> {
    for source in sources {
        let module = source.module();
        let first = module.split('/').next().unwrap_or_default();
        if OURS.contains(&first) {
            return Err(format!(
                "src/{} has a name that belongs to Discidium's library",
                source.name
            ));
        }
        check_externals(source)?;
    }
    Ok(())
}

fn check_externals(source: &Source) -> Result<(), String> {
    let path = Utf8PathBuf::from(format!("src/{}", source.name));
    let parsed =
        parse_module(path.clone(), &source.code, &WarningEmitter::null()).map_err(|error| {
            Error::Parse {
                path,
                src: source.code.as_str().into(),
                error: Box::new(error),
            }
            .pretty_string()
        })?;
    for definition in &parsed.module.definitions {
        let externals = match &definition.definition {
            Definition::Function(function) => {
                [&function.external_erlang, &function.external_javascript]
            }
            Definition::CustomType(custom) => {
                [&custom.external_erlang, &custom.external_javascript]
            }
            Definition::TypeAlias(_) | Definition::Import(_) | Definition::ModuleConstant(_) => {
                continue;
            }
        };
        if let Some((.., place)) = externals.into_iter().flatten().next() {
            return Err(format!(
                "plugins can only be written in Gleam, and src/{}:{} uses \"@external\"",
                source.name,
                line_of(&source.code, place.start)
            ));
        }
    }
    Ok(())
}

fn line_of(code: &str, start: u32) -> usize {
    let start = usize::try_from(start).unwrap_or_default();
    1 + code
        .bytes()
        .take(start)
        .filter(|byte| *byte == b'\n')
        .count()
}

pub fn check_main(modules: &[Module]) -> Result<(), String> {
    let returned = modules
        .iter()
        .find(|module| module.name == "main")
        .and_then(|module| module.ast.type_info.values.get("main"))
        .filter(|main| main.publicity.is_public())
        .and_then(|main| main.type_.fn_types())
        .filter(|(arguments, _)| arguments.is_empty())
        .and_then(|(_, returned)| returned.named_type_name());
    match returned {
        Some((module, name)) if module == "discidium" && name == "Plugin" => Ok(()),
        _ => Err(format!(
            "src/{MAIN} has no \"pub fn main()\" that returns a plugin, such as \"discidium.plugin()\""
        )),
    }
}
