# snugpress

[English](../README.md) · **Español** · [Português](README.pt-BR.md) · [Français](README.fr.md) · [Deutsch](README.de.md) · [日本語](README.ja.md) · [简体中文](README.zh-CN.md)

[![Software License](https://img.shields.io/badge/license-MIT-brightgreen.svg?style=social)](../LICENSE)
[![crates.io version](https://img.shields.io/crates/v/snugpress?style=social&logo=rust)](https://crates.io/crates/snugpress)
[![crates.io downloads](https://img.shields.io/crates/d/snugpress?style=social&logo=rust)](https://crates.io/crates/snugpress)
[![docs.rs](https://img.shields.io/docsrs/snugpress?style=social&logo=docsdotrs)](https://docs.rs/snugpress)
[![CI](https://img.shields.io/github/actions/workflow/status/fernandodilland/snugpress/ci.yml?style=social&logo=githubactions&label=CI)](https://github.com/fernandodilland/snugpress/actions/workflows/ci.yml)

Compresión de respuestas HTTP que aprovecha la longitud del cuerpo, para axum y cualquier
otra cosa construida sobre [Tower](https://docs.rs/tower). El tamaño de las respuestas
casi no cambia, y comprimirlas toma menos tiempo de CPU.

Un handler que devuelve JSON entrega un cuerpo completo, pero el middleware de compresión
normalmente lo trata como un flujo de longitud desconocida. Entonces el compresor prepara
tablas para megabytes con tal de comprimir unos cuantos kilobytes. `snugpress` comprime el
cuerpo de una sola vez, con todo dimensionado a su medida.

## Uso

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

Los flujos pasan sin cambios. Para comprimirlos también, agrega el layer de
[tower-http](https://docs.rs/tower-http) por fuera de este. Se salta lo que ya está
comprimido:

```rust,ignore
router.layer(SnugPress::new()).layer(CompressionLayer::new())
```

## Cuánto ahorra

Tiempo de CPU que el servidor gasta en una petición completa, comparado con el
`CompressionLayer` de tower-http 0.7.1:

| Cuerpo JSON | zstd | Intervalo del 95% | gzip | Intervalo del 95% |
|---|---|---|---|---|
| 2.0 KB, generado | −16.9% | −19.8% a −15.6% | −25.8% | −26.9% a −24.7% |
| 2.8 KB, datos públicos | −19.0% | −19.9% a −18.0% | −33.7% | −34.1% a −33.0% |
| 8.1 KB, generado | −11.2% | −13.5% a −9.9% | −29.1% | −30.1% a −27.8% |
| 14 KB, datos públicos | −11.3% | −12.5% a −9.7% | −23.0% | −23.6% a −21.6% |
| 40 KB, generado | −4.0% | −5.4% a −2.4% | −26.7% | −28.1% a −26.3% |
| 55 KB, datos públicos | −5.4% | −7.5% a −4.3% | −22.2% | −22.9% a −21.6% |

En estas pruebas las respuestas con zstd fueron como máximo 0.4% más grandes, y las de
gzip como máximo 3.6%.

Las condiciones: un servidor axum 0.8 con dos hilos, HTTP/1.1 sin TLS, un token firmado y
una sesión en Valkey revisados en cada petición, un Intel i5-7400 y Linux 6.12. Los datos
generados se leen de Valkey, y los datos públicos (issues de GitHub y entradas de
crates.io) de memoria. Cada cifra es la mediana de 50 rondas medidas con
[evenbench](https://crates.io/crates/evenbench), y una segunda corrida dio cifras
parecidas. tower-http usó `zlib-rs`, que es más rápido que su opción predeterminada.

## De dónde sale la diferencia

- **zstd** recibe la longitud junto con el cuerpo, así que su ventana y sus tablas no son
  más grandes de lo necesario. Para un cuerpo de 440 bytes, comprimir pasó de 22.4 µs a
  6.3 µs.
- **gzip** usa [libdeflate](https://github.com/ebiggers/libdeflate), que es más rápido que
  zlib pero necesita el cuerpo completo. El nivel también depende de la longitud.

El parámetro de zstd no es nuevo. Lo que este crate logra es que un layer lo use, y solo
cuando es seguro hacerlo.

## Cuándo no ayuda

- **Cuerpos grandes con zstd.** Preparar las tablas es una parte pequeña del trabajo: con
  40 KB el ahorro ya ronda el 4%.
- **Latencia.** A 1,500 peticiones por segundo la comparación del percentil 95 no fue
  concluyente.
- **Datos muy repetitivos con gzip.** El mayor aumento de tamaño, con un archivo lleno de
  llaves repetidas, fue de 22%. `gzip_level` puede reducirlo.
- **Clientes que solo aceptan Brotli.** Reciben el cuerpo sin comprimir.
- **Un proxy que ya comprime.** Déjaselo al proxy.

## Qué comprime

- Texto, JSON, XML, JavaScript, WebAssembly y SVG, de 1 KiB a 1 MiB. Ambos límites se
  pueden cambiar.
- Solo cuerpos de longitud conocida que ya estén listos. Nunca espera a ninguno.
- Nunca respuestas parciales o ya codificadas, ni las que tengan
  `Cache-Control: no-transform` o un digest.
- Si el resultado no es más pequeño, envía el original.

Pone `Content-Encoding`, `Content-Length` y `Vary`. `ETag` se queda como está, para que
`If-Match` siga funcionando.

## Seguridad

- Comprimir un secreto junto con texto elegido por un atacante puede revelar el secreto,
  sea cual sea el compresor ([BREACH](https://www.breachattack.com)). Envía
  `Cache-Control: no-transform` en esas respuestas.
- Una respuesta nunca influye en otra. zstd empieza desde cero cada vez, y las pruebas
  comprueban que gzip da los mismos bytes que con un compresor nuevo.
- La memoria está acotada: hasta `max_size` por cada cuerpo mientras se comprime, y cerca
  de 0.6 MB por cada hilo que usa gzip.
- Aquí no hay código `unsafe`. zstd y libdeflate son bibliotecas de C.

## Opciones

Las dos vienen activadas de forma predeterminada.

| Opción | Agrega |
|---|---|
| `zstd` | Zstandard, preferido cuando el cliente acepta ambos por igual |
| `gzip` | gzip, mediante libdeflate |

Para compilarlas se necesita un compilador de C.

## Versión mínima de Rust

Rust 1.88.

## Cómo contribuir

Los reportes de errores, las ideas y los pull requests son bienvenidos. Primero
lee [CONTRIBUTING.md](../CONTRIBUTING.md), y usa
[Discussions](https://github.com/fernandodilland/snugpress/discussions) para las preguntas.

## Licencia

[snugpress](https://github.com/fernandodilland/snugpress) se publica bajo la [licencia MIT](../LICENSE).
Copyright (c) 2026 [Fernando Dilland](https://github.com/fernandodilland).
