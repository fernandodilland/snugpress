# snugpress

**English** · [Español](docs/README.es.md) · [Português](docs/README.pt-BR.md) · [Français](docs/README.fr.md) · [Deutsch](docs/README.de.md) · [日本語](docs/README.ja.md) · [简体中文](docs/README.zh-CN.md)

[![Software License](https://img.shields.io/badge/license-MIT-brightgreen.svg?style=social)](LICENSE)
[![crates.io version](https://img.shields.io/crates/v/snugpress?style=social&logo=rust)](https://crates.io/crates/snugpress)
[![crates.io downloads](https://img.shields.io/crates/d/snugpress?style=social&logo=rust)](https://crates.io/crates/snugpress)
[![docs.rs](https://img.shields.io/docsrs/snugpress?style=social&logo=docsdotrs)](https://docs.rs/snugpress)
[![CI](https://img.shields.io/github/actions/workflow/status/fernandodilland/snugpress/ci.yml?style=social&logo=githubactions&label=CI)](https://github.com/fernandodilland/snugpress/actions/workflows/ci.yml)

HTTP response compression that uses the length of the body, for axum and anything
else built on [Tower](https://docs.rs/tower). The size of the responses barely
changes, and compressing them takes less CPU time.

A handler that returns JSON hands over a complete body, but compression middleware
usually treats it as a stream of unknown length. The compressor then prepares tables
for megabytes to compress a few kilobytes. `snugpress` compresses the body in one go,
with everything sized for it.

## Usage

```sh
cargo add snugpress
```

```rust
use axum::{Json, Router, routing::get};
use snugpress::SnugPress;

let app: Router = Router::new()
    .route("/numbers", get(|| async { Json((0..1000).collect::<Vec<u32>>()) }))
    .layer(SnugPress::new());
```

Streams pass through untouched. To compress them too, add the layer of
[tower-http](https://docs.rs/tower-http) outside this one. It skips what is already
compressed:

```rust,ignore
router.layer(SnugPress::new()).layer(CompressionLayer::new())
```

## How much it saves

CPU time that the server spends on a whole request, compared with the
`CompressionLayer` of tower-http 0.7.1:

| JSON body | zstd | 95% interval | gzip | 95% interval |
|---|---|---|---|---|
| 2.0 KB, generated | −16.9% | −19.8% to −15.6% | −25.8% | −26.9% to −24.7% |
| 2.8 KB, public data | −19.0% | −19.9% to −18.0% | −33.7% | −34.1% to −33.0% |
| 8.1 KB, generated | −11.2% | −13.5% to −9.9% | −29.1% | −30.1% to −27.8% |
| 14 KB, public data | −11.3% | −12.5% to −9.7% | −23.0% | −23.6% to −21.6% |
| 40 KB, generated | −4.0% | −5.4% to −2.4% | −26.7% | −28.1% to −26.3% |
| 55 KB, public data | −5.4% | −7.5% to −4.3% | −22.2% | −22.9% to −21.6% |

In these tests the zstd responses were at most 0.4% larger, and the gzip ones at most
3.6%.

The conditions: an axum 0.8 server with two threads, HTTP/1.1 without TLS, a signed
token and a session in Valkey checked on every request, an Intel i5-7400 and Linux
6.12. The generated data is read from Valkey, and the public data (GitHub issues and
crates.io entries) from memory. Each figure is the median of 50 rounds measured with
[evenbench](https://crates.io/crates/evenbench), and a second run gave similar ones.
tower-http used `zlib-rs`, which is faster than its default.

## Where the difference comes from

- **zstd** gets the length along with the body, so its window and tables are no
  larger than needed. For a body of 440 bytes, compressing went from 22.4 µs to 6.3 µs.
- **gzip** uses [libdeflate](https://github.com/ebiggers/libdeflate), which is faster
  than zlib but needs the whole body. The level also depends on the length.

The parameter of zstd is not new. This crate is what makes a layer use it, and only
when that is safe.

## When it does not help

- **Large bodies with zstd.** Preparing the tables is a small part of the work: with
  40 KB the saving is already around 4%.
- **Latency.** At 1,500 requests per second the comparison of the 95th percentile was
  inconclusive.
- **Very repetitive data with gzip.** The largest increase in size, with a file full of
  repeated keys, was 22%. `gzip_level` can reduce it.
- **Clients that only accept Brotli.** They get the plain body.
- **A proxy that already compresses.** Leave it to the proxy.

## What it compresses

- Text, JSON, XML, JavaScript, WebAssembly and SVG, from 1 KiB to 1 MiB. Both limits
  can be changed.
- Only bodies of known length that are ready. It never waits for one.
- Never partial or already encoded responses, nor those with
  `Cache-Control: no-transform` or a digest.
- If the result is not smaller, it sends the original.

It sets `Content-Encoding`, `Content-Length` and `Vary`. `ETag` stays as it is, so
that `If-Match` keeps working.

## Security

- Compressing a secret together with text chosen by an attacker can reveal the secret,
  whatever the compressor ([BREACH](https://www.breachattack.com)). Send
  `Cache-Control: no-transform` in those responses.
- One response never influences another. zstd starts from nothing every time, and the
  tests check that gzip gives the same bytes as with a new compressor.
- Memory is bounded: up to `max_size` for each body while it is compressed, and around
  0.6 MB for each thread that uses gzip.
- There is no `unsafe` code here. zstd and libdeflate are C libraries.

## Features

Both are enabled by default.

| Feature | Adds |
|---|---|
| `zstd` | Zstandard, preferred when the client accepts both equally |
| `gzip` | gzip, through libdeflate |

Building them requires a C compiler.

## Minimum supported Rust version

Rust 1.88.

## Contributing

Bug reports, ideas and pull requests are welcome. Read
[CONTRIBUTING.md](CONTRIBUTING.md) first, and use
[Discussions](https://github.com/fernandodilland/snugpress/discussions) for questions.

## License

[snugpress](https://github.com/fernandodilland/snugpress) is released under the [MIT license](LICENSE).
Copyright (c) 2026 [Fernando Dilland](https://github.com/fernandodilland).
