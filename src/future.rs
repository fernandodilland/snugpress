use crate::{
    ResponseBody, SnugPress,
    body::Frames,
    eligible::{is_eligible, vary},
    encoding::Encoding,
};
use bytes::{Buf, Bytes};
use http::{
    HeaderValue, Response,
    header::{ACCEPT_RANGES, CONTENT_ENCODING, CONTENT_LENGTH},
};
use http_body::{Body, Frame};
use pin_project_lite::pin_project;
use std::{
    collections::VecDeque,
    future::Future,
    pin::Pin,
    task::{Context, Poll, ready},
};

/// A body in more pieces than this passes through.
const MOST_FRAMES: usize = 64;

pin_project! {
    /// The future of [`SnugPressService`](crate::SnugPressService).
    #[derive(Debug)]
    pub struct ResponseFuture<F> {
        #[pin]
        inner: F,
        encoding: Option<Encoding>,
        settings: SnugPress,
    }
}

impl<F> ResponseFuture<F> {
    pub(crate) fn new(inner: F, encoding: Option<Encoding>, settings: SnugPress) -> Self {
        Self {
            inner,
            encoding,
            settings,
        }
    }
}

impl<F, B, E> Future for ResponseFuture<F>
where
    F: Future<Output = Result<Response<B>, E>>,
    B: Body + Unpin,
{
    type Output = Result<Response<ResponseBody<B>>, E>;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let this = self.project();
        let response = ready!(this.inner.poll(cx))?;
        Poll::Ready(Ok(process(response, *this.encoding, *this.settings, cx)))
    }
}

fn process<B: Body + Unpin>(
    response: Response<B>,
    encoding: Option<Encoding>,
    settings: SnugPress,
    cx: &mut Context<'_>,
) -> Response<ResponseBody<B>> {
    let (mut parts, mut body) = response.into_parts();
    let length = body.size_hint().exact();
    let length = length.filter(|n| (settings.min..=settings.max).contains(n) && *n > 0);
    let Some(length) = length.filter(|_| is_eligible(&parts)) else {
        return Response::from_parts(parts, ResponseBody::untouched(body));
    };
    // Also without compressing, because another client could get it compressed.
    vary(&mut parts.headers);
    let Some(encoding) = encoding else {
        return Response::from_parts(parts, ResponseBody::untouched(body));
    };

    let (mut frames, complete) = read(&mut body, length, cx);
    if !complete {
        return Response::from_parts(parts, ResponseBody::new(frames, Some(body)));
    }
    if let Some(compressed) = encoding.compress(&join(&frames), settings.levels) {
        let headers = &mut parts.headers;
        headers.insert(CONTENT_ENCODING, HeaderValue::from_static(encoding.name()));
        headers.insert(CONTENT_LENGTH, HeaderValue::from(compressed.len()));
        headers.remove(ACCEPT_RANGES);
        frames.retain(|frame| frame.as_ref().is_ok_and(Frame::is_trailers));
        frames.push_front(Ok(Frame::data(compressed)));
    }
    Response::from_parts(parts, ResponseBody::new(frames, None))
}

/// Takes whatever is ready, and tells whether that is the whole body.
fn read<B: Body + Unpin>(
    body: &mut B,
    length: u64,
    cx: &mut Context<'_>,
) -> (Frames<B::Error>, bool) {
    let mut frames = VecDeque::with_capacity(1);
    let mut left = length;
    while !body.is_end_stream() {
        if frames.len() == MOST_FRAMES {
            return (frames, false);
        }
        match Pin::new(&mut *body).poll_frame(cx) {
            Poll::Ready(Some(Ok(frame))) => {
                let frame = frame.map_data(|mut data| data.copy_to_bytes(data.remaining()));
                let read = frame.data_ref().map_or(0, Bytes::len) as u64;
                frames.push_back(Ok(frame));
                let Some(rest) = left.checked_sub(read) else {
                    return (frames, false);
                };
                left = rest;
            }
            Poll::Ready(Some(Err(error))) => {
                frames.push_back(Err(error));
                return (frames, false);
            }
            Poll::Ready(None) => break,
            Poll::Pending => return (frames, false),
        }
    }
    // A shorter body is a mistake of the service that the server has to notice, and
    // with a new length it would not.
    (frames, left == 0)
}

fn join<E>(frames: &Frames<E>) -> Bytes {
    let mut data = frames.iter().flatten().filter_map(Frame::data_ref);
    let first = data.next().cloned().unwrap_or_default();
    let rest: Vec<_> = data.collect();
    if rest.is_empty() {
        return first;
    }
    let mut whole = first.to_vec();
    for data in rest {
        whole.extend_from_slice(data);
    }
    whole.into()
}
