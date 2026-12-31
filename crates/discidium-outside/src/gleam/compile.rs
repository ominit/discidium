use std::collections::{BTreeMap, HashSet};
use std::rc::Rc;

use camino::Utf8PathBuf;
use gleam_core::analyse::TargetSupport;
use gleam_core::build::{
    Mode, Module, NullTelemetry, PackageCompiler, StaleTracker, Target, TargetCodegenConfiguration,
};
use gleam_core::config::PackageConfig;
use gleam_core::io::{FileSystemReader, FileSystemWriter};
use gleam_core::requirement::Requirement;
use gleam_core::type_::ModuleInterface;
use gleam_core::uid::UniqueIdGenerator;
use gleam_core::warning::WarningEmitter;
use hexpm::version::Version;

use super::check::{check, check_main};
use super::memory::Memory;
use super::shake::shake;
use super::source::Source;

const LIBRARY: &[(&str, &str, &str)] = include!(concat!(env!("OUT_DIR"), "/library.rs"));
const PACKAGES: [&str; 3] = ["gleam_stdlib", "gleam_json", "discidium"];
const PLUGIN: &str = "plugin";
pub const PRELUDE: &str = "prelude.mjs";
pub const ENTRY: &str = "discidium/discidium_runtime.mjs";

pub type Modules = BTreeMap<String, String>;

pub fn compile(sources: &[Source]) -> Result<Modules, String> {
    check(sources)?;
    let mut compiler = Compiler::default();
    compiler.output.insert(
        PRELUDE.to_owned(),
        gleam_core::javascript::PRELUDE.to_owned(),
    );
    for package in PACKAGES {
        let files = LIBRARY
            .iter()
            .filter(|(owner, ..)| *owner == package)
            .map(|(_, name, code)| (*name, *code));
        compiler.add(package, files)?;
    }
    let files = sources
        .iter()
        .map(|source| (source.name.as_str(), source.code.as_str()));
    let modules = compiler.add(PLUGIN, files)?;
    check_main(&modules)?;
    shake(&compiler.output, ENTRY, &format!("{PLUGIN}/"))
}

fn with_plain_paths(problem: String, modules: &[String]) -> String {
    let on_windows = |module: &String| module.replace('/', "\\");
    modules
        .iter()
        .fold(problem.replace("/src/", "src/"), |problem, module| {
            problem.replace(
                &format!("/src\\{}.gleam", on_windows(module)),
                &format!("src/{module}.gleam"),
            )
        })
}

#[derive(Default)]
struct Compiler {
    ids: UniqueIdGenerator,
    known: imbl::HashMap<ecow::EcoString, ModuleInterface>,
    output: Modules,
}

impl Compiler {
    fn add<'a>(
        &mut self,
        package: &str,
        files: impl Iterator<Item = (&'a str, &'a str)>,
    ) -> Result<Vec<Module>, String> {
        let memory = Memory::default();
        let mut names = Vec::new();
        for (name, code) in files {
            memory
                .write(&Utf8PathBuf::from(format!("/src/{name}")), code)
                .map_err(|error| error.pretty_string())?;
            match name.strip_suffix(".gleam") {
                Some(module) => names.push(module.to_owned()),
                None => {
                    self.output
                        .insert(format!("{package}/{name}"), code.to_owned());
                }
            }
        }
        let any = Requirement::hex(">= 0.0.0").map_err(|error| error.summarise().to_string())?;
        let config = PackageConfig {
            name: package.into(),
            version: Version::new(1, 0, 0),
            target: Target::JavaScript,
            dependencies: PACKAGES
                .iter()
                .take_while(|earlier| **earlier != package)
                .map(|earlier| ((*earlier).into(), any.clone()))
                .collect(),
            ..PackageConfig::default()
        };
        let target = TargetCodegenConfiguration::JavaScript {
            emit_typescript_definitions: false,
            emit_source_maps: false,
            prelude_location: Utf8PathBuf::from(format!("../{PRELUDE}")),
        };
        let (root, build, library) = (
            Utf8PathBuf::from("/"),
            Utf8PathBuf::from("/build"),
            Utf8PathBuf::from("/lib"),
        );
        let mut compiler = PackageCompiler::new(
            &config,
            Mode::Dev,
            &root,
            &build,
            &library,
            &target,
            self.ids.clone(),
            memory.clone(),
        );
        compiler.write_entrypoint = false;
        compiler.write_metadata = false;
        compiler.target_support = TargetSupport::Enforced;
        let compiled = compiler
            .compile(
                &WarningEmitter::new(Rc::new(gleam_core::warning::NullWarningEmitterIO)),
                &mut self.known,
                &mut imbl::HashMap::new(),
                &mut StaleTracker::default(),
                &mut HashSet::new(),
                &NullTelemetry,
            )
            .into_result()
            .map_err(|error| with_plain_paths(error.pretty_string(), &names))?;
        for module in names {
            let code = memory
                .read(&Utf8PathBuf::from(format!("{build}/{module}.mjs")))
                .map_err(|error| error.pretty_string())?;
            self.output.insert(format!("{package}/{module}.mjs"), code);
        }
        Ok(compiled.modules)
    }
}

#[cfg(test)]
mod tests;
