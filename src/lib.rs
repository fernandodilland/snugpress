//! Compresses HTTP responses using something that is already known about most of them:
//! the length of the body.
//!
//! A handler that returns JSON hands over a complete body. Compression middleware
//! usually treats it as a stream of unknown length, so the compressor prepares tables
//! for megabytes, whatever the size of the response. For a few kilobytes, preparing
//! them takes longer than compressing.
//!
//! [`SnugPress`] is a [Tower](https://docs.rs/tower) layer, for axum and anything else
//! that uses Tower, that compresses such bodies in one go, with everything sized for them.
//!
//! ```
//! # #[cfg(feature = "gzip")] {
//! use axum::{Json, Router, routing::get};
//! use snugpress::SnugPress;
//!
//! let app: Router = Router::new()
//!     .route("/numbers", get(|| async { Json((0..1000).collect::<Vec<u32>>()) }))
//!     .layer(SnugPress::new());
//! # }
//! ```
//!
//! # Which responses are compressed
//!
//! Those that meet all of these conditions:
//!
//! - The client accepts zstd or gzip. With the same preference for both, it is zstd.
//! - The body has a known length, between [`min_size`](SnugPress::min_size) and
//!   [`max_size`](SnugPress::max_size), and is ready without waiting.
//! - `Content-Type` is text, JSON, XML, JavaScript, WebAssembly or SVG.
//! - It is not a partial response, nor is it encoded already.
//! - It has no `Cache-Control: no-transform`, `Content-Digest` or `Repr-Digest`.
//! - Compressing makes it smaller.
//!
//! The others pass through untouched, frame by frame. That includes streams and
//! server-sent events.
//!
//! # Security
//!
//! Compressing a secret together with text chosen by an attacker reveals the secret
//! little by little through the length of the response, whatever the compressor. The
//! attack is known as [BREACH](https://www.breachattack.com). Send
//! `Cache-Control: no-transform` in such responses, and this layer will leave them alone.
//!
//! Nothing from one response can end up in another: zstd starts from nothing every
//! time, and libdeflate, whose working memory each thread reuses, does not look at what
//! the previous use left there.
//!
//! # Blocking
//!
//! The work is done in the thread that polls the response. A megabyte of JSON took
//! between 1 and 3 milliseconds with zstd and up to 12 with gzip, on a 3 GHz processor
//! from 2017. `max_size` limits it.
#![cfg_attr(docsrs, feature(doc_cfg))]

mod accept;
mod body;
mod eligible;
mod encoding;
mod future;
mod layer;

pub use body::ResponseBody;
pub use future::ResponseFuture;
pub use layer::{SnugPress, SnugPressService};

#[cfg(all(doctest, feature = "gzip", feature = "zstd"))]
#[doc = include_str!("../README.md")]
struct ReadmeDoctests;
