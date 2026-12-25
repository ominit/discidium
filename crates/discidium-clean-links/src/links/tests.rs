use super::*;

const RULES: &str = r#"{"providers": {
  "globalRules": {"urlPattern": ".*", "rules": ["utm(?:_[a-z_]*)?", "fbclid"], "exceptions": ["^https?:\\/\\/keep\\.example"]},
  "shop": {"urlPattern": "^https?:\\/\\/(?:[a-z0-9-]+\\.)*?shop\\.example", "rules": ["ref"], "rawRules": ["\\/ref=[^/?]*"]},
  "broken": {"urlPattern": "("}
}}"#;

fn links() -> Links {
    Links::parse(RULES).unwrap()
}

#[test]
fn removes_tracking_and_leaves_the_rest_alone() {
    let links = links();
    for (given, wanted) in [
        (
            "look: https://a.example/x?utm_source=mail&id=5&fbclid=9#part, nice",
            "look: https://a.example/x?id=5#part, nice",
        ),
        ("https://a.example/?UTM_Source=1", "https://a.example/"),
        (
            "(https://a.example/?q=a%20b+c&utm_id=1)",
            "(https://a.example/?q=a%20b+c)",
        ),
        (
            "[here](https://a.example/?fbclid=1) <https://a.example/?fbclid=2>",
            "[here](https://a.example/) <https://a.example/>",
        ),
        (
            "https://www.shop.example/item/ref=abc?ref=1&refresh=2",
            "https://www.shop.example/item?refresh=2",
        ),
        (
            "https://keep.example/?utm_source=1",
            "https://keep.example/?utm_source=1",
        ),
        ("no links, utm_source=1", "no links, utm_source=1"),
        ("https://", "https://"),
    ] {
        assert_eq!(links.clean(given, &[]), wanted);
    }
}

#[test]
fn changes_nothing_without_rules() {
    let text = "https://a.example/?utm_source=1 ünïcode https://b.example/?é=1";
    assert_eq!(Links::default().clean(text, &[]), text);
    assert_eq!(
        links().clean(text, &[]),
        "https://a.example/ ünïcode https://b.example/?é=1"
    );
}

#[test]
fn leaves_the_chosen_sites_alone() {
    let keep = [host("https://a.example/")];
    for (given, wanted) in [
        ("https://a.example/?fbclid=1", "https://a.example/?fbclid=1"),
        (
            "https://www.A.example:80?fbclid=1",
            "https://www.A.example:80?fbclid=1",
        ),
        ("https://nota.example/?fbclid=1", "https://nota.example/"),
    ] {
        assert_eq!(links().clean(given, &keep), wanted);
    }
}
