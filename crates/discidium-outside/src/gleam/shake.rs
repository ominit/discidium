use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use super::compile::{Modules, PRELUDE};

const STARTS: [&str; 7] = [
    "async ",
    "class ",
    "const ",
    "export ",
    "function ",
    "import ",
    "let ",
];

#[derive(Default)]
struct Script {
    imports: BTreeMap<String, Import>,
    exports: BTreeMap<String, String>,
    items: Vec<Item>,
    declared: BTreeMap<String, usize>,
}

struct Import {
    from: String,
    name: Option<String>,
}

struct Item {
    text: String,
    words: Vec<Word>,
}

struct Word {
    name: String,
    member: Option<String>,
}

#[derive(Default)]
struct Kept {
    items: BTreeSet<usize>,
    imports: BTreeSet<String>,
    exports: BTreeSet<String>,
}

pub fn shake(modules: &Modules, entry: &str, whole: &str) -> Result<Modules, String> {
    let mut shaker = Shaker {
        modules,
        whole,
        scripts: BTreeMap::new(),
        kept: BTreeMap::new(),
        waiting: Vec::new(),
    };
    shaker.keep_all(entry)?;
    while let Some((module, name)) = shaker.waiting.pop() {
        shaker.keep(&module, &name)?;
    }
    Ok(shaker
        .kept
        .iter()
        .filter_map(|(name, kept)| Some((name.clone(), shaker.scripts.get(name)?.write(kept))))
        .collect())
}

struct Shaker<'a> {
    modules: &'a Modules,
    whole: &'a str,
    scripts: BTreeMap<String, Script>,
    kept: BTreeMap<String, Kept>,
    waiting: Vec<(String, String)>,
}

impl Shaker<'_> {
    fn load(&mut self, module: &str) -> Result<(), String> {
        if self.scripts.contains_key(module) {
            return Ok(());
        }
        let code = self
            .modules
            .get(module)
            .ok_or_else(|| format!("Discidium's library has no {module}"))?;
        let script = Script::read(module, code, module.starts_with(self.whole));
        self.scripts.insert(module.to_owned(), script);
        self.kept.insert(module.to_owned(), Kept::default());
        Ok(())
    }

    fn keep_all(&mut self, module: &str) -> Result<(), String> {
        self.load(module)?;
        let Some(script) = self.scripts.get(module) else {
            return Ok(());
        };
        let names: Vec<String> = script.exports.keys().cloned().collect();
        for index in 0..script.items.len() {
            self.keep_item(module, index);
        }
        self.wait_for(module, names);
        Ok(())
    }

    fn wait_for(&mut self, module: &str, names: impl IntoIterator<Item = String>) {
        self.waiting
            .extend(names.into_iter().map(|name| (module.to_owned(), name)));
    }

    fn keep(&mut self, module: &str, name: &str) -> Result<(), String> {
        self.load(module)?;
        if name == "*" {
            return self.keep_all(module);
        }
        let (Some(script), Some(kept)) = (self.scripts.get(module), self.kept.get_mut(module))
        else {
            return Ok(());
        };
        let Some(local) = script.exports.get(name) else {
            return Err(format!("Discidium's library has no {name} in {module}"));
        };
        if kept.exports.insert(name.to_owned()) {
            let local = local.clone();
            self.keep_local(module, &local, None);
        }
        Ok(())
    }

    fn keep_local(&mut self, module: &str, name: &str, member: Option<&str>) {
        let (Some(script), Some(kept)) = (self.scripts.get(module), self.kept.get_mut(module))
        else {
            return;
        };
        if let Some(index) = script.declared.get(name) {
            let index = *index;
            self.keep_item(module, index);
        } else if let Some(import) = script.imports.get(name) {
            kept.imports.insert(name.to_owned());
            let wanted = import.name.as_deref().or(member).unwrap_or("*");
            self.waiting.push((import.from.clone(), wanted.to_owned()));
        }
    }

    fn keep_item(&mut self, module: &str, index: usize) {
        let mut stack = vec![index];
        while let Some(index) = stack.pop() {
            let (Some(script), Some(kept)) = (self.scripts.get(module), self.kept.get_mut(module))
            else {
                return;
            };
            if !kept.items.insert(index) {
                continue;
            }
            for word in script.items.get(index).iter().flat_map(|item| &item.words) {
                if let Some(index) = script.declared.get(&word.name) {
                    stack.push(*index);
                } else if let Some(import) = script.imports.get(&word.name) {
                    kept.imports.insert(word.name.clone());
                    let member = word.member.as_deref();
                    let wanted = import.name.as_deref().or(member).unwrap_or("*");
                    self.waiting.push((import.from.clone(), wanted.to_owned()));
                }
            }
        }
    }
}

impl Script {
    fn read(module: &str, code: &str, whole: bool) -> Self {
        let mut script = Self::default();
        let mut own = String::new();
        for statement in statements(code) {
            if let Some(import) = statement.strip_prefix("import ") {
                if own.is_empty() {
                    script.import(module, import);
                    continue;
                }
            } else if let Some(list) = statement.strip_prefix("export {") {
                script.export_list(list);
                continue;
            }
            if whole {
                own.push_str(&statement);
            } else {
                script.declare(statement);
            }
        }
        if whole {
            script.declare(own);
        }
        script
    }

    fn import(&mut self, module: &str, statement: &str) {
        let Some((what, from)) = statement.rsplit_once(" from ") else {
            return;
        };
        let from = from.trim().trim_end_matches(';').trim_matches('"');
        let from = if from.ends_with("/gleam.mjs") {
            PRELUDE.to_owned()
        } else {
            beside(module, from)
        };
        let (first, list) = what.split_once('{').map_or((what, ""), |(first, list)| {
            (first, list.trim_end().trim_end_matches('}'))
        });
        let first = first.trim().trim_end_matches(',');
        if let Some(name) = first.strip_prefix("* as ") {
            let from = from.clone();
            self.imports
                .insert(name.trim().to_owned(), Import { from, name: None });
        } else if !first.is_empty() {
            let (from, name) = (from.clone(), Some("default".to_owned()));
            self.imports.insert(first.to_owned(), Import { from, name });
        }
        for (name, known_as) in renames(list) {
            let (from, name) = (from.clone(), Some(name));
            self.imports.insert(known_as, Import { from, name });
        }
    }

    fn export_list(&mut self, list: &str) {
        let list = list.split('}').next().unwrap_or_default();
        for (local, name) in renames(list) {
            self.exports.insert(name, local);
        }
    }

    fn declare(&mut self, statement: String) {
        let index = self.items.len();
        for (name, kind) in declarations(&statement) {
            match kind {
                Kind::Private => {}
                Kind::Export => {
                    self.exports.insert(name.clone(), name.clone());
                }
                Kind::Default => {
                    self.exports.insert("default".to_owned(), name.clone());
                }
            }
            self.declared.insert(name, index);
        }
        self.items.push(Item::new(statement));
    }

    fn write(&self, kept: &Kept) -> String {
        let mut out = String::new();
        for local in &kept.imports {
            let Some(import) = self.imports.get(local) else {
                continue;
            };
            let _ = match &import.name {
                Some(name) => writeln!(
                    out,
                    "import {{ {name} as {local} }} from \"{}\";",
                    import.from
                ),
                None => writeln!(out, "import * as {local} from \"{}\";", import.from),
            };
        }
        for index in &kept.items {
            if let Some(item) = self.items.get(*index) {
                out.push_str(&item.text);
            }
        }
        for name in &kept.exports {
            if let Some(local) = self.exports.get(name)
                && !(self.declared.contains_key(local) && (name == local || name == "default"))
            {
                let _ = writeln!(out, "export {{ {local} as {name} }};");
            }
        }
        out
    }
}

impl Item {
    fn new(text: String) -> Self {
        Self {
            words: words(&text),
            text,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Private,
    Export,
    Default,
}

fn statements(code: &str) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    let mut in_comment = false;
    for line in code.split_inclusive('\n') {
        if in_comment || line.starts_with("/*") {
            in_comment = !line.contains("*/");
            continue;
        }
        if line.starts_with("//") || line.trim().is_empty() {
            continue;
        }
        let starts = STARTS.iter().any(|start| line.starts_with(start));
        match found.last_mut() {
            Some(last) if !starts => last.push_str(line),
            Some(_) | None => found.push(line.to_owned()),
        }
    }
    for statement in &mut found {
        if !statement.ends_with('\n') {
            statement.push('\n');
        }
    }
    found
}

fn declarations(code: &str) -> Vec<(String, Kind)> {
    code.lines()
        .filter_map(|line| {
            let (rest, kind) = match line.strip_prefix("export ") {
                Some(rest) => match rest.strip_prefix("default ") {
                    Some(rest) => (rest, Kind::Default),
                    None => (rest, Kind::Export),
                },
                None => (line, Kind::Private),
            };
            let rest = rest.strip_prefix("async ").unwrap_or(rest);
            let rest = ["class ", "const ", "function ", "let "]
                .iter()
                .find_map(|start| rest.strip_prefix(start))?;
            let end = rest.find(|c| !is_word(c)).unwrap_or(rest.len());
            Some((rest.get(..end)?.to_owned(), kind))
        })
        .collect()
}

fn renames(list: &str) -> impl Iterator<Item = (String, String)> {
    list.split(',').filter_map(|part| {
        let part = part.trim();
        let (name, known_as) = part.split_once(" as ").unwrap_or((part, part));
        (!part.is_empty()).then(|| (name.trim().to_owned(), known_as.trim().to_owned()))
    })
}

const fn is_word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || c == '$' || !c.is_ascii()
}

fn words(code: &str) -> Vec<Word> {
    let mut found = Vec::new();
    let mut rest = code;
    let mut before = "";
    while let Some(start) = rest.find(is_word) {
        let (gap, from) = rest.split_at(start);
        let end = from.find(|c| !is_word(c)).unwrap_or(from.len());
        let (word, after) = from.split_at(end);
        let gap = if gap.is_empty() { before } else { gap };
        let belongs = (gap.ends_with('.') && !gap.ends_with("...")) || gap.ends_with('#');
        if !belongs && !word.starts_with(|c: char| c.is_ascii_digit()) {
            let member = after.strip_prefix('.').and_then(|member| {
                let end = member.find(|c| !is_word(c)).unwrap_or(member.len());
                member.get(..end).filter(|member| !member.is_empty())
            });
            found.push(Word {
                name: word.to_owned(),
                member: member.map(str::to_owned),
            });
        }
        before = "";
        rest = after;
    }
    found
}

fn beside(base: &str, name: &str) -> String {
    let mut parts: Vec<&str> = base.split('/').collect();
    parts.pop();
    for part in name.split('/') {
        match part {
            "." | "" => {}
            ".." => {
                parts.pop();
            }
            part => parts.push(part),
        }
    }
    parts.join("/")
}

#[cfg(test)]
mod tests;
