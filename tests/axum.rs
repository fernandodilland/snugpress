//! Inside a real axum server, alone and together with the layer of tower-http.
use axum::{
    Json, Router,
    body::{Body, Bytes},
    routing::get,
};
use http_body_util::StreamBody;
use snugpress::SnugPress;
use std::convert::Infallible;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
};
use tower_http::compression::CompressionLayer;

fn numbers() -> Vec<u32> {
    (0..2000).collect()
}

fn router() -> Router {
    let stream = || async {
        let frame = http_body::Frame::data(Bytes::from(serde_json(&numbers())));
        let body = StreamBody::new(Once(Some(frame)));
        ([("content-type", "application/json")], Body::new(body))
    };
    Router::new()
        .route("/json", get(|| async { Json(numbers()) }))
        .route("/stream", get(stream))
}

/// A stream of one item, whose length nobody knows.
struct Once(Option<http_body::Frame<Bytes>>);

impl futures_core::Stream for Once {
    type Item = Result<http_body::Frame<Bytes>, Infallible>;

    fn poll_next(
        mut self: std::pin::Pin<&mut Self>,
        _: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Option<Self::Item>> {
        std::task::Poll::Ready(self.0.take().map(Ok))
    }
}

fn serde_json(numbers: &[u32]) -> String {
    let numbers: Vec<_> = numbers.iter().map(u32::to_string).collect();
    format!("[{}]", numbers.join(","))
}

/// Returns the head in lower case, and the body as it travels.
async fn fetch(app: Router, path: &str) -> (String, Vec<u8>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, app).await });
    let mut client = TcpStream::connect(address).await.unwrap();
    let request = format!(
        "GET {path} HTTP/1.1\r\nhost: test\r\naccept-encoding: zstd\r\nconnection: close\r\n\r\n"
    );
    client.write_all(request.as_bytes()).await.unwrap();
    let mut answer = Vec::new();
    client.read_to_end(&mut answer).await.unwrap();
    server.abort();
    let end = answer.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
    let head = String::from_utf8(answer[..end].to_vec()).unwrap();
    (head.to_lowercase(), answer[end + 4..].to_vec())
}

#[tokio::test]
async fn a_server_sends_the_exact_length() {
    let (head, body) = fetch(router().layer(SnugPress::new()), "/json").await;
    assert!(head.starts_with("http/1.1 200"), "{head}");
    assert!(head.contains("content-encoding: zstd"), "{head}");
    assert!(
        head.contains(&format!("content-length: {}", body.len())),
        "{head}"
    );
    assert!(!head.contains("transfer-encoding"), "{head}");
    let plain = zstd::decode_all(&body[..]).unwrap();
    assert_eq!(plain, serde_json(&numbers()).as_bytes());
}

#[tokio::test]
async fn tower_http_takes_care_of_the_streams() {
    let app = router()
        .layer(SnugPress::new())
        .layer(CompressionLayer::new());
    let (head, body) = fetch(app.clone(), "/json").await;
    assert_eq!(head.matches("content-encoding").count(), 1, "{head}");
    assert_eq!(head.matches("accept-encoding").count(), 1, "{head}");
    let plain = zstd::decode_all(&body[..]).unwrap();
    assert_eq!(plain, serde_json(&numbers()).as_bytes());

    let (head, _) = fetch(app, "/stream").await;
    assert!(head.contains("content-encoding: zstd"), "{head}");
    assert!(head.contains("transfer-encoding: chunked"), "{head}");
}

#[tokio::test]
async fn the_same_bytes_as_tower_http() {
    let (_, ours) = fetch(router().layer(SnugPress::new()), "/json").await;
    let app = router().layer(CompressionLayer::new());
    let theirs = fetch(app, "/json").await.1.len();
    // Theirs also counts what delimits each chunk.
    assert!(ours.len() <= theirs, "{} against {theirs}", ours.len());
}
