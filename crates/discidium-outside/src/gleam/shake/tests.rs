use super::*;

fn shaken(files: &[(&str, &str)]) -> Modules {
    let modules = files
        .iter()
        .map(|(name, code)| ((*name).to_owned(), (*code).to_owned()))
        .collect();
    shake(&modules, "lib/start.mjs", "own/").unwrap()
}

#[test]
fn keeps_what_is_used_and_drops_the_rest() {
    let shaken = shaken(&[
        (
            "lib/start.mjs",
            "import { main } from \"../own/main.mjs\";\nexport const run = () => main();\n",
        ),
        (
            "own/main.mjs",
            "import * as $list from \"../lib/list.mjs\";\nimport { Ok as $Ok } from \"./gleam.mjs\";\nexport function main() {\n  return $list.map(new $Ok(1));\n}\n",
        ),
        (
            "lib/list.mjs",
            "import { a, b } from \"./more.mjs\";\n/**\n * unused\n */\nfunction loop(x) {\n  return a(x, { ...table });\n}\nconst table = {\n  one: 1,\n};\nexport function map(x) {\n  return loop(x.unused);\n}\nexport function unused() {\n  return b();\n}\n",
        ),
        (
            "lib/more.mjs",
            "import { c } from \"./last.mjs\";\nexport { c as a };\nexport function b() {}\n",
        ),
        (
            "lib/last.mjs",
            "export default class C {}\nexport function c() {}\n",
        ),
        ("prelude.mjs", "export class Ok {}\nexport class Error {}\n"),
    ]);
    let list = &shaken["lib/list.mjs"];
    assert!(
        list.contains("function loop") && list.contains("one: 1"),
        "{list}"
    );
    assert!(
        !list.contains("unused()") && !list.contains(" b "),
        "{list}"
    );
    assert_eq!(
        shaken["lib/more.mjs"],
        "import { c as c } from \"lib/last.mjs\";\nexport { c as a };\n"
    );
    assert_eq!(shaken["lib/last.mjs"], "export function c() {}\n");
    assert_eq!(shaken["prelude.mjs"], "export class Ok {}\n");
    assert!(shaken["own/main.mjs"].contains("import { Ok as $Ok } from \"prelude.mjs\";"));
}

#[test]
fn a_module_passed_around_whole_is_kept_whole() {
    let shaken = shaken(&[
        (
            "lib/start.mjs",
            "import * as all from \"./all.mjs\";\nexport const names = Object.keys(all);\n",
        ),
        ("lib/all.mjs", "export const a = 1;\nexport const b = 2;\n"),
    ]);
    assert_eq!(
        shaken["lib/all.mjs"],
        "export const a = 1;\nexport const b = 2;\n"
    );
}
