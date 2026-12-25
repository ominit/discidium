use serde_json::{Value, json};

use super::*;

fn open(manifest: &Value) -> Result<Manifest, String> {
    let folder = tempfile::tempdir().unwrap();
    std::fs::write(folder.path().join(MANIFEST), manifest.to_string()).unwrap();
    Manifest::open(folder.path())
}

fn with_site(site: &str) -> Result<Manifest, String> {
    open(&json!({"api": 1, "name": "a", "description": "b", "sites": [site]}))
}

#[test]
fn manifests_that_do_not_fit_say_why() {
    let problem = |manifest: Value| open(&manifest).err().unwrap();
    assert!(problem(json!({"api": 9})).contains("newer version"));
    assert!(problem(json!({"api": 1, "name": "Test"})).contains("description"));
    let unknown = json!({"api": 1, "name": "a", "description": "b", "reach": ["files"]});
    assert!(problem(unknown).contains("files"));
}

#[test]
fn sites_are_shown_on_the_card() {
    for (written, shown) in [
        ("api.example.com", "api.example.com"),
        ("https://API.example.com/", "api.example.com"),
        ("http://127.0.0.1:8080", "http://127.0.0.1:8080"),
        ("example.com:8443", "example.com:8443"),
    ] {
        let manifest = with_site(written).unwrap();
        assert_eq!(manifest.about.reach, [Reach::Site(shown.to_owned())]);
    }
    for wrong in ["", "example.com/path", "*.example.com", "ftp://example.com"] {
        let why = with_site(wrong).err().unwrap();
        assert!(why.contains("is not a site"), "{wrong}: {why}");
    }
}

#[test]
fn no_plugin_can_list_discord() {
    for site in [
        "discord.com",
        "https://canary.discord.com",
        "DISCORD.com.",
        "gateway.discord.gg",
        "cdn.discordapp.com",
    ] {
        let why = with_site(site).err().unwrap();
        assert!(why.contains("can't connect to Discord"), "{site}: {why}");
    }
    assert!(with_site("notdiscord.com").is_ok());
}
