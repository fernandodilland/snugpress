# snugpress

[English](../README.md) · [Español](README.es.md) · [Português](README.pt-BR.md) · [Français](README.fr.md) · **Deutsch** · [日本語](README.ja.md) · [简体中文](README.zh-CN.md)

[![Software License](https://img.shields.io/badge/license-MIT-brightgreen.svg?style=social)](../LICENSE)
[![crates.io version](https://img.shields.io/crates/v/snugpress?style=social&logo=rust)](https://crates.io/crates/snugpress)
[![crates.io downloads](https://img.shields.io/crates/d/snugpress?style=social&logo=rust)](https://crates.io/crates/snugpress)
[![docs.rs](https://img.shields.io/docsrs/snugpress?style=social&logo=docsdotrs)](https://docs.rs/snugpress)
[![CI](https://img.shields.io/github/actions/workflow/status/fernandodilland/snugpress/ci.yml?style=social&logo=githubactions&label=CI)](https://github.com/fernandodilland/snugpress/actions/workflows/ci.yml)

Komprimierung von HTTP-Antworten, die die Länge des Bodys nutzt, für axum und alles
andere, was auf [Tower](https://docs.rs/tower) aufbaut. Die Größe der Antworten ändert
sich kaum, und ihre Komprimierung braucht weniger CPU-Zeit.

Ein Handler, der JSON zurückgibt, übergibt einen vollständigen Body, doch
Komprimierungs-Middleware behandelt ihn meist als Stream unbekannter Länge. Der
Kompressor bereitet dann Tabellen für Megabytes vor, um ein paar Kilobytes zu
komprimieren. `snugpress` komprimiert den Body in einem Durchgang, wobei alles auf ihn
zugeschnitten ist.

## Verwendung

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

Streams werden unverändert durchgereicht. Um auch sie zu komprimieren, füge außerhalb
dieses Layers den von [tower-http](https://docs.rs/tower-http) hinzu. Er überspringt, was
bereits komprimiert ist:

```rust,ignore
router.layer(SnugPress::new()).layer(CompressionLayer::new())
```

## Wie viel es spart

CPU-Zeit, die der Server für einen ganzen Request aufwendet, verglichen mit dem
`CompressionLayer` von tower-http 0.7.1:

| JSON-Body | zstd | 95%-Intervall | gzip | 95%-Intervall |
|---|---|---|---|---|
| 2,0 KB, generiert | −16,9% | −19,8% bis −15,6% | −25,8% | −26,9% bis −24,7% |
| 2,8 KB, öffentliche Daten | −19,0% | −19,9% bis −18,0% | −33,7% | −34,1% bis −33,0% |
| 8,1 KB, generiert | −11,2% | −13,5% bis −9,9% | −29,1% | −30,1% bis −27,8% |
| 14 KB, öffentliche Daten | −11,3% | −12,5% bis −9,7% | −23,0% | −23,6% bis −21,6% |
| 40 KB, generiert | −4,0% | −5,4% bis −2,4% | −26,7% | −28,1% bis −26,3% |
| 55 KB, öffentliche Daten | −5,4% | −7,5% bis −4,3% | −22,2% | −22,9% bis −21,6% |

In diesen Tests waren die zstd-Antworten höchstens 0,4% größer und die gzip-Antworten
höchstens 3,6%.

Die Bedingungen: ein axum-0.8-Server mit zwei Threads, HTTP/1.1 ohne TLS, ein signiertes
Token und eine Session in Valkey, die bei jedem Request geprüft werden, ein Intel
i5-7400 und Linux 6.12. Die generierten Daten werden aus Valkey gelesen, die
öffentlichen Daten (GitHub-Issues und Einträge von crates.io) aus dem Arbeitsspeicher.
Jeder Wert ist der Median aus 50 Runden, gemessen mit
[evenbench](https://crates.io/crates/evenbench), und ein zweiter Lauf ergab ähnliche
Werte. tower-http verwendete `zlib-rs`, das schneller ist als sein Standard.

## Woher der Unterschied kommt

- **zstd** erhält die Länge zusammen mit dem Body, sodass Fenster und Tabellen nicht
  größer als nötig sind. Bei einem Body von 440 Bytes sank die Zeit für die
  Komprimierung von 22,4 µs auf 6,3 µs.
- **gzip** verwendet [libdeflate](https://github.com/ebiggers/libdeflate), das schneller
  ist als zlib, aber den ganzen Body braucht. Auch die Stufe hängt von der Länge ab.

Der Parameter von zstd ist nicht neu. Diese Crate sorgt dafür, dass ein Layer ihn nutzt,
und zwar nur, wenn das sicher ist.

## Wann es nicht hilft

- **Große Bodys mit zstd.** Das Vorbereiten der Tabellen ist nur ein kleiner Teil der
  Arbeit: Bei 40 KB liegt die Ersparnis schon bei etwa 4%.
- **Latenz.** Bei 1.500 Requests pro Sekunde war der Vergleich des 95. Perzentils nicht
  eindeutig.
- **Stark repetitive Daten mit gzip.** Die größte Zunahme der Größe, bei einer Datei
  voller wiederholter Schlüssel, betrug 22%. `gzip_level` kann sie verringern.
- **Clients, die nur Brotli akzeptieren.** Sie erhalten den unkomprimierten Body.
- **Ein Proxy, der bereits komprimiert.** Überlass das dem Proxy.

## Was es komprimiert

- Text, JSON, XML, JavaScript, WebAssembly und SVG, von 1 KiB bis 1 MiB. Beide Grenzen
  lassen sich ändern.
- Nur Bodys bekannter Länge, die bereitstehen. Es wartet nie auf einen.
- Niemals partielle oder bereits kodierte Antworten und auch keine mit
  `Cache-Control: no-transform` oder einem Digest.
- Ist das Ergebnis nicht kleiner, sendet es das Original.

Es setzt `Content-Encoding`, `Content-Length` und `Vary`. `ETag` bleibt unverändert,
damit `If-Match` weiterhin funktioniert.

## Sicherheit

- Ein Geheimnis zusammen mit Text zu komprimieren, den ein Angreifer wählt, kann das
  Geheimnis verraten, unabhängig vom Kompressor ([BREACH](https://www.breachattack.com)).
  Sende in solchen Antworten `Cache-Control: no-transform`.
- Eine Antwort beeinflusst nie eine andere. zstd beginnt jedes Mal bei null, und die
  Tests prüfen, dass gzip dieselben Bytes liefert wie mit einem neuen Kompressor.
- Der Speicherverbrauch ist begrenzt: bis zu `max_size` für jeden Body, während er
  komprimiert wird, und rund 0,6 MB für jeden Thread, der gzip verwendet.
- Hier gibt es keinen `unsafe`-Code. zstd und libdeflate sind C-Bibliotheken.

## Features

Beide sind standardmäßig aktiviert.

| Feature | Ergänzt |
|---|---|
| `zstd` | Zstandard, bevorzugt, wenn der Client beide gleichermaßen akzeptiert |
| `gzip` | gzip, über libdeflate |

Zum Bauen ist ein C-Compiler erforderlich.

## Minimal unterstützte Rust-Version

Rust 1.88.

## Mitwirken

Fehlerberichte, Ideen und Pull Requests sind willkommen. Lies zuerst
[CONTRIBUTING.md](../CONTRIBUTING.md) und nutze die
[Discussions](https://github.com/fernandodilland/snugpress/discussions) für
Fragen.

## Lizenz

[snugpress](https://github.com/fernandodilland/snugpress) wird unter der
[MIT-Lizenz](../LICENSE) veröffentlicht.
Copyright (c) 2026 [Fernando Dilland](https://github.com/fernandodilland).
