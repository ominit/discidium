use std::sync::Arc;

use futures_util::{SinkExt, StreamExt};
use tokio::net::TcpListener;
use tokio_tungstenite::tungstenite::Message;

use super::*;

#[tokio::test]
async fn exchanges_messages() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}/?v=9", listener.local_addr().unwrap());
    tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        let mut socket = tokio_tungstenite::accept_async(stream).await.unwrap();
        socket.send(Message::text("early")).await.unwrap();
        let heard = socket.next().await.unwrap().unwrap();
        socket.send(heard).await.unwrap();
    });
    let transport = Transport::browser(&Arc::default(), "en-US").unwrap();
    let mut socket = transport.websocket(&url).await.unwrap();
    assert_eq!(
        socket.next().await.unwrap().unwrap(),
        Message::text("early")
    );
    socket.send(Message::text("echo")).await.unwrap();
    assert_eq!(socket.next().await.unwrap().unwrap(), Message::text("echo"));
}

#[tokio::test]
async fn reports_a_server_that_refuses() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}/", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, axum::Router::new()).await.unwrap() });
    let error = Transport::bot().unwrap().websocket(&url).await.unwrap_err();
    assert!(
        matches!(error, Error::Refused(StatusCode::NOT_FOUND)),
        "{error}"
    );
}

#[tokio::test]
async fn rejects_other_addresses() {
    let transport = Transport::bot().unwrap();
    for url in ["https://discord.com", "wsx://discord.com", ""] {
        let error = transport.websocket(url).await.unwrap_err();
        assert!(matches!(error, Error::Address(_)), "{url}: {error}");
    }
}
