use bytes::{Buf, Bytes};
use http_body::{Body, Frame, SizeHint};
use std::{
    collections::VecDeque,
    fmt,
    pin::Pin,
    task::{Context, Poll, ready},
};

pub type Frames<E> = VecDeque<Result<Frame<Bytes>, E>>;

/// The body of a response that went through [`SnugPress`](crate::SnugPress),
/// compressed or not.
pub struct ResponseBody<B: Body> {
    /// What goes before the rest of `inner`.
    frames: Frames<B::Error>,
    /// `None` when all of it is in `frames`.
    inner: Option<B>,
}

impl<B: Body> ResponseBody<B> {
    pub(crate) fn untouched(inner: B) -> Self {
        Self::new(VecDeque::new(), Some(inner))
    }

    pub(crate) fn new(frames: Frames<B::Error>, inner: Option<B>) -> Self {
        Self { frames, inner }
    }
}

// The frames are never pinned.
impl<B: Body + Unpin> Unpin for ResponseBody<B> {}

impl<B: Body + Unpin> Body for ResponseBody<B> {
    type Data = Bytes;
    type Error = B::Error;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, B::Error>>> {
        if let Some(frame) = self.frames.pop_front() {
            return Poll::Ready(Some(frame));
        }
        let Some(inner) = &mut self.inner else {
            return Poll::Ready(None);
        };
        let frame = ready!(Pin::new(inner).poll_frame(cx));
        Poll::Ready(frame.map(|frame| {
            frame.map(|frame| frame.map_data(|mut data| data.copy_to_bytes(data.remaining())))
        }))
    }

    fn is_end_stream(&self) -> bool {
        self.frames.is_empty() && self.inner.as_ref().is_none_or(Body::is_end_stream)
    }

    fn size_hint(&self) -> SizeHint {
        let data = self.frames.iter().flatten().filter_map(Frame::data_ref);
        let ready: u64 = data.map(|data| data.len() as u64).sum();
        let rest = self
            .inner
            .as_ref()
            .map_or_else(|| SizeHint::with_exact(0), Body::size_hint);
        let mut hint = SizeHint::new();
        hint.set_lower(rest.lower().saturating_add(ready));
        if let Some(upper) = rest.upper() {
            hint.set_upper(upper.saturating_add(ready));
        }
        hint
    }
}

impl<B: Body> fmt::Debug for ResponseBody<B> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ResponseBody").finish_non_exhaustive()
    }
}
