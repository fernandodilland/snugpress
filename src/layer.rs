use crate::{ResponseBody, ResponseFuture, accept, encoding::Levels};
use http::{Method, Request, Response};
use http_body::Body;
use std::task::{Context, Poll};
use tower_layer::Layer;
use tower_service::Service;

/// The layer that compresses. See the [crate](crate) for which responses.
///
/// ```
/// use snugpress::SnugPress;
///
/// let layer = SnugPress::new().min_size(2048).max_size(512 * 1024);
/// ```
#[derive(Clone, Copy, Debug)]
#[must_use]
pub struct SnugPress {
    pub(crate) min: u64,
    pub(crate) max: u64,
    pub(crate) levels: Levels,
}

impl SnugPress {
    /// Starts with the default settings.
    pub fn new() -> Self {
        Self {
            min: 1024,
            max: 1024 * 1024,
            levels: Levels {
                zstd: 3,
                gzip: None,
            },
        }
    }

    /// The smallest body to compress, in bytes. The default is 1024.
    ///
    /// A smaller one usually fits, with its headers, in a single network packet.
    /// Compressing it does not make it arrive any earlier.
    pub fn min_size(mut self, bytes: u64) -> Self {
        self.min = bytes;
        self
    }

    /// The largest body to compress, in bytes. The default is 1 MiB.
    ///
    /// It limits how long a response can keep a thread busy, and how much memory it
    /// needs.
    pub fn max_size(mut self, bytes: u64) -> Self {
        self.max = bytes;
        self
    }

    /// How hard zstd tries. The default is 3.
    ///
    /// # Panics
    ///
    /// Panics unless it is between 1 and 9.
    #[cfg(feature = "zstd")]
    #[cfg_attr(docsrs, doc(cfg(feature = "zstd")))]
    pub fn zstd_level(mut self, level: u8) -> Self {
        assert!((1..=9).contains(&level), "it must be 1 to 9");
        self.levels.zstd = level.into();
        self
    }

    /// How hard gzip tries. By default it depends on the length of the body: 1 up to
    /// 16 KiB, where trying harder hardly makes a difference, and 4 from there on.
    ///
    /// These are the levels of libdeflate, which are not those of zlib.
    ///
    /// # Panics
    ///
    /// Panics unless it is between 1 and 9.
    #[cfg(feature = "gzip")]
    #[cfg_attr(docsrs, doc(cfg(feature = "gzip")))]
    pub fn gzip_level(mut self, level: u8) -> Self {
        assert!((1..=9).contains(&level), "it must be 1 to 9");
        self.levels.gzip = Some(level.into());
        self
    }
}

impl Default for SnugPress {
    fn default() -> Self {
        Self::new()
    }
}

impl<S> Layer<S> for SnugPress {
    type Service = SnugPressService<S>;

    fn layer(&self, inner: S) -> Self::Service {
        SnugPressService {
            inner,
            settings: *self,
        }
    }
}

/// The service that [`SnugPress`] creates.
#[derive(Clone, Copy, Debug)]
pub struct SnugPressService<S> {
    inner: S,
    settings: SnugPress,
}

impl<S, Q, B> Service<Request<Q>> for SnugPressService<S>
where
    S: Service<Request<Q>, Response = Response<B>>,
    B: Body + Unpin,
{
    type Response = Response<ResponseBody<B>>;
    type Error = S::Error;
    type Future = ResponseFuture<S::Future>;

    fn poll_ready(&mut self, cx: &mut Context<'_>) -> Poll<Result<(), S::Error>> {
        self.inner.poll_ready(cx)
    }

    fn call(&mut self, request: Request<Q>) -> Self::Future {
        // The response to HEAD has no body to compress.
        let encoding = if request.method() == Method::HEAD {
            None
        } else {
            accept::preferred(request.headers())
        };
        ResponseFuture::new(self.inner.call(request), encoding, self.settings)
    }
}
