use std::sync::Arc;

use super::*;

fn receive(cookies: &Cookies, host: &str, values: &[&str]) {
    let values: Vec<HeaderValue> = values
        .iter()
        .map(|value| HeaderValue::from_str(value).unwrap())
        .collect();
    cookies.set_cookies(
        &mut values.iter(),
        &format!("https://{host}/login").parse().unwrap(),
    );
}

fn sent(cookies: &Cookies, url: &str) -> Vec<String> {
    match cookies.cookies(&url.parse().unwrap(), Version::HTTP_11) {
        Selected::Compressed(value) => {
            let mut pairs: Vec<String> = value
                .to_str()
                .unwrap()
                .split("; ")
                .map(str::to_owned)
                .collect();
            pairs.sort();
            pairs
        }
        Selected::Uncompressed(_) | Selected::Empty | _ => Vec::new(),
    }
}

fn recorded() -> (Cookies, Arc<Mutex<Vec<String>>>) {
    let saves = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&saves);
    let cookies = Cookies::restore("", move |text| sink.lock().unwrap().push(text));
    (cookies, saves)
}

#[test]
fn lasting_cookies_survive_a_restart() {
    let (cookies, saves) = recorded();
    receive(
        &cookies,
        "discord.com",
        &[
            "device=a; Max-Age=1000; Path=/; Secure; HttpOnly; SameSite=Lax",
            "shared=b; Max-Age=1000; Path=/; Domain=.discord.com; Secure",
            "session=c; Path=/; Secure",
        ],
    );
    assert_eq!(
        sent(&cookies, "https://discord.com/api"),
        ["device=a", "session=c", "shared=b"]
    );
    let saved = saves.lock().unwrap().last().cloned().unwrap();
    let restored = Cookies::restore(&saved, |_| {});
    assert_eq!(
        sent(&restored, "https://discord.com/api"),
        ["device=a", "shared=b"]
    );
    assert_eq!(
        sent(&restored, "https://gateway.discord.com/"),
        ["shared=b"]
    );
    assert!(sent(&restored, "https://example.com/").is_empty());
    assert!(sent(&restored, "http://discord.com/").is_empty());
}

#[test]
fn saves_only_when_a_lasting_cookie_changes() {
    let (cookies, saves) = recorded();
    let expires = "device=a; Expires=Wed, 01 Jan 2200 00:00:00 GMT; Path=/; Secure";
    receive(&cookies, "discord.com", &[expires]);
    receive(&cookies, "discord.com", &[expires, "session=c; Secure"]);
    assert_eq!(saves.lock().unwrap().len(), 1);
    receive(
        &cookies,
        "discord.com",
        &["device=; Max-Age=0; Path=/; Secure"],
    );
    assert_eq!(saves.lock().unwrap().last().unwrap(), "[]");
}

#[test]
fn unreadable_cookies_start_an_empty_jar() {
    let cookies = Cookies::restore("not json", |_| {});
    assert!(sent(&cookies, "https://discord.com/").is_empty());
}
