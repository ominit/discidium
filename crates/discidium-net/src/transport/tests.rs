use axum::Router;
use axum::http::HeaderMap as Headers;
use axum::routing::any;
use tokio::net::TcpListener;

use super::*;

async fn echo() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/", listener.local_addr().unwrap());
    let router = Router::new().fallback(any(|headers: Headers| async move {
        headers
            .iter()
            .map(|(name, value)| format!("{name}: {}\n", value.to_str().unwrap()))
            .collect::<String>()
    }));
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    url
}

async fn seen(request: RequestBuilder) -> Vec<(String, String)> {
    let text = request.send().await.unwrap().text().await.unwrap();
    text.lines()
        .filter_map(|line| line.split_once(": "))
        .map(|(name, value)| (name.to_owned(), value.to_owned()))
        .collect()
}

fn value<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.as_str())
}

#[tokio::test]
async fn api_requests_carry_what_a_browser_adds() {
    let url = echo().await;
    let transport = Transport::browser(&Arc::default(), "de-DE,de;q=0.9").unwrap();
    let get = seen(transport.api(Method::GET, &url)).await;
    assert_eq!(value(&get, "user-agent"), Some(browser_user_agent()));
    assert_eq!(value(&get, "accept-language"), Some("de-DE,de;q=0.9"));
    assert_eq!(value(&get, "sec-fetch-mode"), Some("cors"));
    assert_eq!(value(&get, "origin"), None);
    assert_eq!(value(&get, "upgrade-insecure-requests"), None);
    let post = seen(transport.api(Method::POST, &url)).await;
    assert_eq!(value(&post, "origin"), Some(ORIGIN_URL));
}

#[tokio::test]
async fn every_header_names_the_same_browser_version() {
    let url = echo().await;
    let transport = Transport::browser(&Arc::default(), "en-US,en;q=0.9").unwrap();
    let major = browser_version().split('.').next().unwrap();
    assert!(!major.is_empty());
    let page = seen(transport.page(&url)).await;
    assert_eq!(value(&page, "sec-fetch-mode"), Some("navigate"));
    assert!(
        value(&page, "sec-ch-ua")
            .unwrap()
            .contains(&format!("\"Google Chrome\";v=\"{major}\""))
    );
}

#[tokio::test]
async fn bots_do_not_pretend_to_be_a_browser() {
    let url = echo().await;
    let headers = seen(Transport::bot().unwrap().api(Method::POST, &url)).await;
    for name in [
        "user-agent",
        "sec-ch-ua",
        "sec-fetch-mode",
        "origin",
        "referer",
    ] {
        assert_eq!(value(&headers, name), None, "{name}");
    }
}

#[tokio::test]
async fn cookies_come_back_on_later_requests() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/", listener.local_addr().unwrap());
    let router = Router::new().fallback(any(|headers: Headers| async move {
        let sent = headers
            .get("cookie")
            .map_or("none", |value| value.to_str().unwrap())
            .to_owned();
        ([("set-cookie", "device=a; Path=/")], sent)
    }));
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let transport = Transport::browser(&Arc::default(), "en-US").unwrap();
    for expected in ["none", "device=a"] {
        let response = transport.api(Method::GET, &url).send().await.unwrap();
        assert_eq!(response.text().await.unwrap(), expected);
    }
}
