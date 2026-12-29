//! What is compressed, what is not, and that the content never changes.
use bytes::Bytes;
use http::{HeaderMap, HeaderValue, Method, Request, Response, StatusCode};
use http_body::{Body, Frame, SizeHint};
use http_body_util::{BodyExt, Full};
use proptest::prelude::*;
use snugpress::{ResponseBody, SnugPress};
use std::{
    collections::VecDeque,
    convert::Infallible,
    io::{self, Read},
    pin::Pin,
    task::{Context, Poll},
};
use tower::{Layer, ServiceExt, service_fn};

fn json(items: usize) -> String {
    let items: Vec<_> = (0..items)
        .map(|n| format!(r#"{{"id":{n},"name":"item {}","stock":{}}}"#, n * 7, n % 13))
        .collect();
    format!("[{}]", items.join(","))
}

fn response<B>(body: B) -> Response<B> {
    let response = Response::builder().header("content-type", "application/json");
    response.body(body).unwrap()
}

fn complete(body: impl Into<Bytes>) -> Response<Full<Bytes>> {
    response(Full::new(body.into()))
}

async fn send<B: Body + Unpin>(
    layer: SnugPress,
    request: http::request::Builder,
    response: Response<B>,
) -> Response<ResponseBody<B>> {
    let mut response = Some(response);
    let service = service_fn(move |_: Request<()>| {
        let response = response.take().unwrap();
        async { Ok::<_, Infallible>(response) }
    });
    let request = request.body(()).unwrap();
    layer.layer(service).oneshot(request).await.unwrap()
}

fn accepting(encodings: &str) -> http::request::Builder {
    Request::get("/").header("accept-encoding", encodings)
}

fn decode(headers: &HeaderMap, body: &[u8]) -> Vec<u8> {
    match headers.get("content-encoding").map(HeaderValue::as_bytes) {
        None => body.to_vec(),
        Some(b"zstd") => zstd::decode_all(body).unwrap(),
        Some(b"gzip") => {
            let mut plain = Vec::new();
            flate2::read::GzDecoder::new(body)
                .read_to_end(&mut plain)
                .unwrap();
            plain
        }
        Some(other) => panic!("{other:?}"),
    }
}

/// A body made of whatever each poll should return. `None` is waiting.
struct Script {
    polls: VecDeque<Option<Result<Frame<Bytes>, io::Error>>>,
    length: Option<u64>,
}

impl Script {
    fn new(polls: Vec<Option<Result<Frame<Bytes>, io::Error>>>) -> Self {
        let data = polls.iter().flatten().flatten().filter_map(Frame::data_ref);
        let length = data.map(|data| data.len() as u64).sum();
        Self {
            polls: polls.into(),
            length: Some(length),
        }
    }
}

impl Body for Script {
    type Data = Bytes;
    type Error = io::Error;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, io::Error>>> {
        match self.polls.pop_front() {
            None => Poll::Ready(None),
            Some(Some(frame)) => {
                if let (Some(length), Ok(frame)) = (&mut self.length, &frame) {
                    let read = frame.data_ref().map_or(0, |data| data.len() as u64);
                    *length = length.saturating_sub(read);
                }
                Poll::Ready(Some(frame))
            }
            Some(None) => {
                cx.waker().wake_by_ref();
                Poll::Pending
            }
        }
    }

    fn size_hint(&self) -> SizeHint {
        self.length
            .map_or_else(SizeHint::default, SizeHint::with_exact)
    }
}

#[allow(
    clippy::unnecessary_wraps,
    reason = "it is one of the polls of a script"
)]
fn data(text: &str) -> Option<Result<Frame<Bytes>, io::Error>> {
    Some(Ok(Frame::data(Bytes::copy_from_slice(text.as_bytes()))))
}

#[tokio::test]
async fn compresses_a_complete_body() {
    let text = json(200);
    for (accepts, encoding) in [("gzip, zstd", "zstd"), ("gzip, br", "gzip")] {
        let full = complete(text.clone());
        let sent = send(SnugPress::new(), accepting(accepts), full).await;
        let (parts, body) = sent.into_parts();
        assert_eq!(parts.headers["content-encoding"], encoding);
        assert_eq!(parts.headers["vary"], "accept-encoding");
        let exact = body.size_hint().exact().unwrap();
        assert_eq!(parts.headers["content-length"], exact.to_string());
        let body = body.collect().await.unwrap().to_bytes();
        assert_eq!(body.len() as u64, exact);
        assert!(body.len() * 3 < text.len());
        assert_eq!(decode(&parts.headers, &body), text.as_bytes());
    }
}

#[tokio::test]
async fn replaces_the_headers_that_no_longer_apply() {
    let text = json(200);
    let mut full = complete(text.clone());
    full.headers_mut()
        .insert("content-length", text.len().into());
    full.headers_mut()
        .insert("accept-ranges", HeaderValue::from_static("bytes"));
    full.headers_mut()
        .insert("vary", HeaderValue::from_static("origin, Accept-Encoding"));
    let sent = send(SnugPress::new(), accepting("zstd"), full).await;
    let lengths: Vec<_> = sent.headers().get_all("content-length").iter().collect();
    assert_eq!(lengths.len(), 1);
    assert_ne!(lengths[0], &text.len().to_string());
    assert!(!sent.headers().contains_key("accept-ranges"));
    assert_eq!(sent.headers().get_all("vary").iter().count(), 1);
}

#[tokio::test]
async fn leaves_the_rest_alone() {
    let with = |name: &'static str, value: &'static str| {
        let mut full = complete(json(200));
        full.headers_mut()
            .insert(name, HeaderValue::from_static(value));
        full
    };
    let mut partial = with("content-range", "bytes 0-9999/20000");
    *partial.status_mut() = StatusCode::PARTIAL_CONTENT;
    let mut unlabelled = complete(json(200));
    unlabelled.headers_mut().remove("content-type");
    for full in [
        with("content-encoding", "br"),
        with("content-type", "image/png"),
        with("content-type", "text/event-stream"),
        with("cache-control", "private, No-Transform"),
        with("content-digest", "sha-256=:AAAA:"),
        with("repr-digest", "sha-256=:AAAA:"),
        partial,
        unlabelled,
        complete("{}"),
        complete("7".repeat(1024 * 1024 + 1)),
        complete(""),
    ] {
        let (status, before) = (full.status(), full.headers().clone());
        let plain = full.body().clone().collect().await.unwrap().to_bytes();
        let sent = send(SnugPress::new(), accepting("zstd, gzip"), full).await;
        assert_eq!((sent.status(), sent.headers()), (status, &before));
        assert_eq!(sent.into_body().collect().await.unwrap().to_bytes(), plain);
    }
}

#[tokio::test]
async fn caches_learn_that_the_response_varies_even_if_this_one_is_plain() {
    for request in [
        Request::get("/"),
        accepting("br"),
        accepting("zstd").method(Method::HEAD),
    ] {
        let full = complete(json(200));
        let sent = send(SnugPress::new(), request, full).await;
        assert!(!sent.headers().contains_key("content-encoding"));
        assert_eq!(sent.headers()["vary"], "accept-encoding");
    }
}

#[tokio::test]
async fn keeps_the_original_if_compressing_does_not_help() {
    let mut state = 1_u64;
    let noise: Vec<u8> = std::iter::repeat_with(|| {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        state.to_be_bytes()[0]
    })
    .take(5000)
    .collect();
    for accepts in ["zstd", "gzip"] {
        let full = complete(noise.clone());
        let sent = send(SnugPress::new(), accepting(accepts), full).await;
        assert!(!sent.headers().contains_key("content-encoding"));
        assert_eq!(sent.body().size_hint().exact(), Some(5000));
        assert_eq!(sent.into_body().collect().await.unwrap().to_bytes(), noise);
    }
}

#[tokio::test]
async fn joins_the_pieces_and_keeps_the_trailers() {
    let text = json(200);
    let (one, two) = text.split_at(900);
    let mut trailers = HeaderMap::new();
    trailers.insert("x-checksum", HeaderValue::from_static("7"));
    let script = Script::new(vec![
        data(one),
        data(two),
        Some(Ok(Frame::trailers(trailers.clone()))),
    ]);
    let sent = send(SnugPress::new(), accepting("gzip"), response(script)).await;
    let (parts, body) = sent.into_parts();
    let body = body.collect().await.unwrap();
    assert_eq!(body.trailers(), Some(&trailers));
    let body = body.to_bytes();
    assert_eq!(parts.headers["content-encoding"], "gzip");
    assert_eq!(decode(&parts.headers, &body), text.as_bytes());
}

#[tokio::test]
async fn never_waits_for_a_body() {
    let text = json(200);
    let (one, two) = text.split_at(900);
    let script = Script::new(vec![data(one), None, data(two)]);
    let sent = send(SnugPress::new(), accepting("zstd"), response(script)).await;
    assert!(!sent.headers().contains_key("content-encoding"));
    assert_eq!(sent.body().size_hint().exact(), Some(text.len() as u64));
    assert!(!sent.body().is_end_stream());
    let body = sent.into_body().collect().await.unwrap().to_bytes();
    assert_eq!(body, text.as_bytes());
}

#[tokio::test]
async fn a_stream_goes_through() {
    let mut script = Script::new(vec![data(&json(200)), None, data(&json(3))]);
    script.length = None;
    let sent = send(SnugPress::new(), accepting("zstd"), response(script)).await;
    assert!(!sent.headers().contains_key("content-encoding"));
    let body = sent.into_body().collect().await.unwrap().to_bytes();
    assert_eq!(body, (json(200) + &json(3)).as_bytes());
}

#[tokio::test]
async fn an_error_arrives_after_what_came_before_it() {
    let text = json(200);
    let error = Some(Err(io::Error::other("the disk is gone")));
    let mut script = Script::new(vec![data(&text), error]);
    script.length = Some(text.len() as u64 + 10);
    let sent = send(SnugPress::new(), accepting("zstd"), response(script)).await;
    assert!(!sent.headers().contains_key("content-encoding"));
    let mut body = sent.into_body();
    let first = body.frame().await.unwrap().unwrap().into_data().unwrap();
    assert_eq!(first, text.as_bytes());
    let error = body.frame().await.unwrap().unwrap_err();
    assert_eq!(error.to_string(), "the disk is gone");
}

#[tokio::test]
async fn a_body_with_the_wrong_length_is_not_disguised() {
    let text = json(200);
    for wrong in [text.len() as u64 - 1, text.len() as u64 + 1] {
        let mut script = Script::new(vec![data(&text)]);
        script.length = Some(wrong);
        let sent = send(SnugPress::new(), accepting("zstd"), response(script)).await;
        assert!(!sent.headers().contains_key("content-encoding"));
        let body = sent.into_body().collect().await.unwrap().to_bytes();
        assert_eq!(body, text.as_bytes());
    }
}

#[tokio::test]
async fn a_body_in_countless_pieces_goes_through() {
    let mut polls: Vec<_> = (0..2000).map(|_| data("")).collect();
    polls.push(data(&json(200)));
    let sent = send(
        SnugPress::new(),
        accepting("zstd"),
        response(Script::new(polls)),
    )
    .await;
    assert!(!sent.headers().contains_key("content-encoding"));
    let body = sent.into_body().collect().await.unwrap().to_bytes();
    assert_eq!(body, json(200).as_bytes());
}

#[test]
fn impossible_levels_are_refused() {
    for level in [0, 10] {
        assert!(std::panic::catch_unwind(|| SnugPress::new().zstd_level(level)).is_err());
        assert!(std::panic::catch_unwind(|| SnugPress::new().gzip_level(level)).is_err());
    }
}

proptest! {
    /// Whatever the content, the pieces, the levels and the limits.
    #[test]
    fn the_client_always_gets_the_same_content(
        pieces in prop::collection::vec(prop::option::weighted(0.9, "([a-c]{0,40}|\\PC{0,40}){0,30}"), 0..6),
        accepts in prop::sample::select(vec!["", "gzip", "zstd", "zstd;q=0.3, gzip;q=0.4", "*"]),
        level in 1..=9_u8,
        min in 0..600_u64,
        max in 0..5000_u64,
    ) {
        let text: String = pieces.iter().flatten().map(String::as_str).collect();
        let polls = pieces.iter().map(|piece| piece.as_deref().and_then(data)).collect();
        let layer = SnugPress::new().min_size(min).max_size(max).zstd_level(level).gzip_level(level);
        let runtime = tokio::runtime::Builder::new_current_thread().build().unwrap();
        runtime.block_on(async {
            let sent = send(layer, accepting(accepts), response(Script::new(polls))).await;
            let (parts, body) = sent.into_parts();
            let expected = body.size_hint().exact();
            let body = body.collect().await.unwrap().to_bytes();
            assert_eq!(Some(body.len() as u64), expected);
            assert_eq!(decode(&parts.headers, &body), text.as_bytes());
        });
    }
}
