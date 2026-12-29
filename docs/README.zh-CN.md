# snugpress

[English](../README.md) · [Español](README.es.md) · [Português](README.pt-BR.md) · [Français](README.fr.md) · [Deutsch](README.de.md) · [日本語](README.ja.md) · **简体中文**

[![Software License](https://img.shields.io/badge/license-MIT-brightgreen.svg?style=social)](../LICENSE)
[![crates.io version](https://img.shields.io/crates/v/snugpress?style=social&logo=rust)](https://crates.io/crates/snugpress)
[![crates.io downloads](https://img.shields.io/crates/d/snugpress?style=social&logo=rust)](https://crates.io/crates/snugpress)
[![docs.rs](https://img.shields.io/docsrs/snugpress?style=social&logo=docsdotrs)](https://docs.rs/snugpress)
[![CI](https://img.shields.io/github/actions/workflow/status/fernandodilland/snugpress/ci.yml?style=social&logo=githubactions&label=CI)](https://github.com/fernandodilland/snugpress/actions/workflows/ci.yml)

利用响应体长度的 HTTP 响应压缩，适用于 axum 以及其他任何基于 [Tower](https://docs.rs/tower) 构建的框架。响应大小几乎不变，而压缩它们所用的 CPU 时间更少。

返回 JSON 的处理函数交出的是一个完整的响应体，但压缩中间件通常把它当作长度未知的流。于是压缩器为了压缩几 KB 的数据，却按几 MB 的规模准备各种表。`snugpress` 一次性压缩整个响应体，所有资源都按它的大小配置。

## 用法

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

流会原样通过。如果也想压缩流，请在本层外面再加上 [tower-http](https://docs.rs/tower-http) 的层。它会跳过已经压缩过的内容：

```rust,ignore
router.layer(SnugPress::new()).layer(CompressionLayer::new())
```

## 能节省多少

服务器处理一个完整请求所花费的 CPU 时间，与 tower-http 0.7.1 的 `CompressionLayer` 相比：

| JSON 响应体 | zstd | 95% 区间 | gzip | 95% 区间 |
|---|---|---|---|---|
| 2.0 KB，生成数据 | −16.9% | −19.8% 至 −15.6% | −25.8% | −26.9% 至 −24.7% |
| 2.8 KB，公开数据 | −19.0% | −19.9% 至 −18.0% | −33.7% | −34.1% 至 −33.0% |
| 8.1 KB，生成数据 | −11.2% | −13.5% 至 −9.9% | −29.1% | −30.1% 至 −27.8% |
| 14 KB，公开数据 | −11.3% | −12.5% 至 −9.7% | −23.0% | −23.6% 至 −21.6% |
| 40 KB，生成数据 | −4.0% | −5.4% 至 −2.4% | −26.7% | −28.1% 至 −26.3% |
| 55 KB，公开数据 | −5.4% | −7.5% 至 −4.3% | −22.2% | −22.9% 至 −21.6% |

在这些测试中，zstd 响应最多大 0.4%，gzip 响应最多大 3.6%。

测试条件：双线程的 axum 0.8 服务器，不带 TLS 的 HTTP/1.1，每个请求都要检查一个签名令牌和一个存放在 Valkey 中的会话，Intel i5-7400，Linux 6.12。生成数据从 Valkey 读取，公开数据（GitHub issue 和 crates.io 条目）从内存读取。每个数字都是用 [evenbench](https://crates.io/crates/evenbench) 测量的 50 轮的中位数，第二次运行得到了相近的结果。tower-http 使用了 `zlib-rs`，它比默认实现更快。

## 差异从何而来

- **zstd** 在拿到响应体的同时拿到长度，因此窗口和表不会超出所需。对于 440 字节的响应体，压缩耗时从 22.4 µs 降到 6.3 µs。
- **gzip** 使用 [libdeflate](https://github.com/ebiggers/libdeflate)，它比 zlib 快，但需要完整的响应体。压缩级别也取决于长度。

zstd 的这个参数并不新鲜。这个 crate 所做的是让一个层用上它，并且只在安全时使用。

## 什么时候没有帮助

- **使用 zstd 压缩大响应体**。准备各种表只占工作量的一小部分：到 40 KB 时，节省幅度已经只有约 4%。
- **延迟**。在每秒 1,500 个请求时，第 95 百分位的比较没有得出明确结论。
- **用 gzip 压缩重复度很高的数据**。体积增幅最大的情况是一个充满重复键的文件，为 22%。`gzip_level` 可以缩小这个差距。
- **只接受 Brotli 的客户端**。它们会收到未压缩的响应体。
- **已经在做压缩的代理**。交给代理处理即可。

## 它压缩哪些内容

- 文本、JSON、XML、JavaScript、WebAssembly 和 SVG，大小在 1 KiB 到 1 MiB 之间。上下限都可以修改。
- 只处理长度已知且已经就绪的响应体。它从不等待。
- 绝不处理部分响应或已编码的响应，也不处理带 `Cache-Control: no-transform` 或摘要的响应。
- 如果压缩结果并没有更小，就发送原始内容。

它会设置 `Content-Encoding`、`Content-Length` 和 `Vary`。`ETag` 保持不变，这样 `If-Match` 可以继续工作。

## 安全

- 把机密与攻击者选定的文本一起压缩，可能会泄露机密，无论使用哪种压缩器（[BREACH](https://www.breachattack.com)）。请在这类响应中发送 `Cache-Control: no-transform`。
- 一个响应永远不会影响另一个响应。zstd 每次都从零开始，测试也会检查 gzip 输出的字节与使用全新压缩器时相同。
- 内存占用有上限：每个响应体在压缩期间最多占用 `max_size`，每个使用 gzip 的线程约占 0.6 MB。
- 这里没有 `unsafe` 代码。zstd 和 libdeflate 是 C 库。

## Features

两者默认都启用。

| Feature | 添加的内容 |
|---|---|
| `zstd` | Zstandard，当客户端对两者的接受程度相同时优先使用 |
| `gzip` | 通过 libdeflate 提供的 gzip |

构建它们需要 C 编译器。

## 最低支持的 Rust 版本

Rust 1.88。

## 参与贡献

欢迎提交 bug 报告、想法和 pull request。请先阅读 [CONTRIBUTING.md](../CONTRIBUTING.md)，有问题请到 [Discussions](https://github.com/fernandodilland/snugpress/discussions) 提问。

## 许可证

[snugpress](https://github.com/fernandodilland/snugpress) 基于 [MIT 许可证](../LICENSE)发布。Copyright (c) 2026 [Fernando Dilland](https://github.com/fernandodilland)。
