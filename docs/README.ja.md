# snugpress

[English](../README.md) · [Español](README.es.md) · [Português](README.pt-BR.md) · [Français](README.fr.md) · [Deutsch](README.de.md) · **日本語** · [简体中文](README.zh-CN.md)

[![Software License](https://img.shields.io/badge/license-MIT-brightgreen.svg?style=social)](../LICENSE)
[![crates.io version](https://img.shields.io/crates/v/snugpress?style=social&logo=rust)](https://crates.io/crates/snugpress)
[![crates.io downloads](https://img.shields.io/crates/d/snugpress?style=social&logo=rust)](https://crates.io/crates/snugpress)
[![docs.rs](https://img.shields.io/docsrs/snugpress?style=social&logo=docsdotrs)](https://docs.rs/snugpress)
[![CI](https://img.shields.io/github/actions/workflow/status/fernandodilland/snugpress/ci.yml?style=social&logo=githubactions&label=CI)](https://github.com/fernandodilland/snugpress/actions/workflows/ci.yml)

ボディの長さを活用する HTTP レスポンス圧縮です。axum をはじめ、[Tower](https://docs.rs/tower) 上に構築されたあらゆるものに使えます。レスポンスのサイズはほとんど変わらず、圧縮にかかる CPU 時間が減ります。

JSON を返すハンドラーは完全なボディを渡しますが、圧縮ミドルウェアはたいてい、それを長さ不明のストリームとして扱います。そのためコンプレッサーは、数キロバイトを圧縮するのに、数メガバイト向けのテーブルを準備します。`snugpress` は、すべてをボディのサイズに合わせ、一度で圧縮します。

## 使い方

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

ストリームはそのまま通過します。ストリームも圧縮するには、このレイヤーの外側に [tower-http](https://docs.rs/tower-http) のレイヤーを追加してください。そのレイヤーは、圧縮済みのものをスキップします。

```rust,ignore
router.layer(SnugPress::new()).layer(CompressionLayer::new())
```

## 削減できる量

サーバーが 1 つのリクエスト全体に費やす CPU 時間を、tower-http 0.7.1 の `CompressionLayer` と比較した結果です。

| JSON ボディ | zstd | 95% 区間 | gzip | 95% 区間 |
|---|---|---|---|---|
| 2.0 KB、生成データ | −16.9% | −19.8% ～ −15.6% | −25.8% | −26.9% ～ −24.7% |
| 2.8 KB、公開データ | −19.0% | −19.9% ～ −18.0% | −33.7% | −34.1% ～ −33.0% |
| 8.1 KB、生成データ | −11.2% | −13.5% ～ −9.9% | −29.1% | −30.1% ～ −27.8% |
| 14 KB、公開データ | −11.3% | −12.5% ～ −9.7% | −23.0% | −23.6% ～ −21.6% |
| 40 KB、生成データ | −4.0% | −5.4% ～ −2.4% | −26.7% | −28.1% ～ −26.3% |
| 55 KB、公開データ | −5.4% | −7.5% ～ −4.3% | −22.2% | −22.9% ～ −21.6% |

これらのテストでは、サイズの増加は zstd のレスポンスで最大 0.4%、gzip のレスポンスで最大 3.6% でした。

条件は次のとおりです。2 スレッドの axum 0.8 サーバー、TLS なしの HTTP/1.1、リクエストごとに検査する署名付きトークンと Valkey 上のセッション、Intel i5-7400、Linux 6.12。生成データは Valkey から、公開データ(GitHub の Issue と crates.io のエントリー)はメモリから読み込みます。各数値は [evenbench](https://crates.io/crates/evenbench) で計測した 50 ラウンドの中央値で、2 回目の実行でも同様の結果になりました。tower-http には、そのデフォルトより高速な `zlib-rs` を使いました。

## 差が生まれる理由

- **zstd** はボディと一緒にその長さも受け取るため、ウィンドウとテーブルが必要以上に大きくなりません。440 バイトのボディでは、圧縮時間が 22.4 µs から 6.3 µs になりました。
- **gzip** には [libdeflate](https://github.com/ebiggers/libdeflate) を使います。zlib より高速ですが、ボディ全体が必要です。圧縮レベルも長さに応じて決まります。

zstd のこのパラメーター自体は新しいものではありません。このクレートは、安全な場合にかぎって、レイヤーがそれを使えるようにします。

## 効果がない場合

- **zstd での大きなボディ。** テーブルの準備は作業全体のごく一部です。40 KB では、削減率はすでに 4% 程度です。
- **レイテンシー。** 毎秒 1,500 リクエストでは、95 パーセンタイルの比較で明確な結論は出ませんでした。
- **gzip での非常に反復の多いデータ。** サイズの増加が最も大きかったのは、同じキーが繰り返し現れるファイルで、22% でした。`gzip_level` で抑えられます。
- **Brotli しか受け付けないクライアント。** 無圧縮のボディを受け取ります。
- **すでに圧縮を行っているプロキシ。** 圧縮はプロキシに任せてください。

## 圧縮の対象

- テキスト、JSON、XML、JavaScript、WebAssembly、SVG で、1 KiB から 1 MiB のもの。下限と上限はどちらも変更できます。
- 長さが分かっていて、すでに準備できているボディのみです。ボディを待つことはありません。
- 部分レスポンスやエンコード済みのレスポンス、`Cache-Control: no-transform` やダイジェストを持つレスポンスは、決して圧縮しません。
- 結果が小さくならない場合は、元のデータを送ります。

`Content-Encoding`、`Content-Length`、`Vary` を設定します。`If-Match` が引き続き機能するように、`ETag` は変更しません。

## セキュリティ

- 秘密情報を、攻撃者が選んだテキストと一緒に圧縮すると、どのコンプレッサーを使っても秘密情報が漏れる可能性があります([BREACH](https://www.breachattack.com))。そうしたレスポンスでは `Cache-Control: no-transform` を送ってください。
- あるレスポンスが別のレスポンスに影響することはありません。zstd は毎回まっさらな状態から始めます。gzip については、新しいコンプレッサーを使った場合と同じバイト列になることをテストで確認しています。
- メモリ使用量には上限があります。圧縮中はボディごとに最大 `max_size`、gzip を使うスレッドごとに約 0.6 MB です。
- ここには `unsafe` なコードはありません。zstd と libdeflate は C ライブラリです。

## フィーチャー

どちらもデフォルトで有効です。

| フィーチャー | 追加されるもの |
|---|---|
| `zstd` | Zstandard。クライアントが両方を同等に受け付ける場合に優先されます |
| `gzip` | libdeflate による gzip |

ビルドには C コンパイラーが必要です。

## サポートする最小の Rust バージョン

Rust 1.88 です。

## コントリビューション

バグ報告、アイデア、プルリクエストを歓迎します。まず [CONTRIBUTING.md](../CONTRIBUTING.md) をお読みください。質問には [Discussions](https://github.com/fernandodilland/snugpress/discussions) をご利用ください。

## ライセンス

[snugpress](https://github.com/fernandodilland/snugpress) は [MIT ライセンス](../LICENSE)の下で公開されています。Copyright (c) 2026 [Fernando Dilland](https://github.com/fernandodilland).
