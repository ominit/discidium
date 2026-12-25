use std::sync::Mutex;

use axum::Router;
use axum::extract::Request;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Redirect, Response};

use super::*;

type Asked = Arc<Mutex<Vec<String>>>;

async fn site() -> (String, Asked) {
    let asked = Asked::default();
    let log = Arc::clone(&asked);
    let answer = move |request: Request| {
        let log = Arc::clone(&log);
        async move { answer(&log, &request) }
    };
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        axum::serve(listener, Router::new().fallback(answer))
            .await
            .unwrap();
    });
    (address, asked)
}

fn answer(log: &Asked, request: &Request) -> Response {
    let path = request.uri().path().to_owned();
    log.lock()
        .unwrap()
        .push(format!("{} {path}", request.method()));
    match path.as_str() {
        "/api/rest_v1/page/summary/Borrow_checker" => {
            r#"{"extract": "It checks borrows."}"#.into_response()
        }
        "/around" => Redirect::temporary("/home").into_response(),
        "/home" => "home".into_response(),
        "/elsewhere" => Redirect::temporary("http://localhost:9/").into_response(),
        "/discord" => Redirect::temporary("https://discord.com/api/v9/users/@me").into_response(),
        "/big" => vec![b'a'; 3 * 1024 * 1024].into_response(),
        "/loop" => Redirect::temporary("/loop").into_response(),
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}

fn internet() -> Internet {
    Internet::new(
        discidium_core::net::plain_client().unwrap(),
        tokio::runtime::Handle::current(),
    )
}

fn fetching(url: &str) -> String {
    format!(
        r#"
import discidium.{{Do, Fetch, ShowNotice}}
import discidium/internet
import gleam/int

pub fn main() {{
  discidium.remembering(start: fn(_) {{
    #(Nil, [Fetch(internet.get("{url}"), fn(answer) {{ answer }})])
  }}, update: fn(_, answer) {{
    let text = case answer {{
      Ok(response) -> int.to_string(response.status) <> " " <> response.body
      Error(failure) -> failure.reason
    }}
    #(Nil, [Do(ShowNotice(text))])
  }})
}}
"#
    )
}

fn result(url: &str, site: &str) -> String {
    let desk = Desk::with(&[], &[site], Some(internet()), &fetching(url));
    loop {
        let ask = desk.next();
        if let Ask::Notice(text) = ask {
            return text;
        }
        assert!(matches!(ask, Ask::Failed(_)), "{ask:?}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn plugins_reach_the_sites_they_list_and_no_others() {
    let (site, asked) = site().await;
    let at = |path: &str| result(&format!("{site}{path}"), &site);
    assert_eq!(at("/home"), "200 home");
    assert_eq!(at("/around"), "200 home");
    assert_eq!(at("/missing"), "404 ");
    let refused = "add \"http://localhost:9\" to \"sites\" in plugin.json to connect to it";
    assert_eq!(at("/elsewhere"), refused);
    assert_eq!(at("/discord"), "plugins can't connect to Discord");
    assert!(at("/loop").contains("too many times"));
    let big = at("/big");
    assert!(big.contains("limit"), "{big}");
    assert_eq!(
        asked
            .lock()
            .unwrap()
            .iter()
            .filter(|path| *path == "GET /home")
            .count(),
        2
    );

    let before = asked.lock().unwrap().len();
    assert!(result(&format!("{site}/home"), "a.example").contains("\"sites\""));
    assert_eq!(
        result("https://discord.com/api", &site),
        "plugins can't connect to Discord"
    );
    assert_eq!(
        result("file:///etc/passwd", &site),
        "\"file:///etc/passwd\" is not a web address"
    );
    assert_eq!(asked.lock().unwrap().len(), before);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_message_can_wait_for_an_answer_before_it_is_sent() {
    let (site, _) = site().await;
    let main = format!(
        r#"
import discidium.{{Ask, Send, Stop}}
import discidium/internet

pub fn main() {{
  discidium.plugin()
  |> discidium.on_send(fn(_, draft) {{
    Ask(internet.get("{site}/" <> draft.text), fn(answer) {{
      case answer {{
        Ok(response) if response.status == 200 -> Send(response.body)
        _ -> Stop("no such page")
      }}
    }})
  }})
}}
"#
    );
    let desk = Desk::with(&["outgoing"], &[&site], Some(internet()), &main);
    assert_eq!(
        desk.send("home").await,
        (Decision::Continue, "home".to_owned())
    );
    assert_eq!(desk.send("gone").await.0, stopped_because("no such page"));
}

#[tokio::test(flavor = "multi_thread")]
async fn the_look_up_sample_shows_what_it_found() {
    let (site, asked) = site().await;
    let sample = SAMPLES.join("look-up");
    let main = std::fs::read_to_string(sample.join("src/main.gleam")).unwrap();
    let main = main.replace("https://en.wikipedia.org", &site);
    let desk = Desk::with(&["messages"], &[&site], Some(internet()), &main);
    let words_of = |text: &str| {
        let about = message(text);
        let tools = desk.drawn(&Slot::MessageTools(&about), |piece| piece.is_some());
        desk.plugin.press(words(tools.as_ref())[0]);
        let below = Slot::MessageBelow(&about);
        let done =
            |piece: Option<&Piece>| piece.is_some() && !words(piece).contains(&"Looking it up");
        words(desk.drawn(&below, done).as_ref())[0].to_owned()
    };
    assert_eq!(words_of("Borrow checker"), "It checks borrows.");
    assert_eq!(
        *asked.lock().unwrap(),
        ["GET /api/rest_v1/page/summary/Borrow_checker"]
    );
}
