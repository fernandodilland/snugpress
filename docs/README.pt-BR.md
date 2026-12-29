# snugpress

[English](../README.md) · [Español](README.es.md) · **Português** · [Français](README.fr.md) · [Deutsch](README.de.md) · [日本語](README.ja.md) · [简体中文](README.zh-CN.md)

[![Software License](https://img.shields.io/badge/license-MIT-brightgreen.svg?style=social)](../LICENSE)
[![crates.io version](https://img.shields.io/crates/v/snugpress?style=social&logo=rust)](https://crates.io/crates/snugpress)
[![crates.io downloads](https://img.shields.io/crates/d/snugpress?style=social&logo=rust)](https://crates.io/crates/snugpress)
[![docs.rs](https://img.shields.io/docsrs/snugpress?style=social&logo=docsdotrs)](https://docs.rs/snugpress)
[![CI](https://img.shields.io/github/actions/workflow/status/fernandodilland/snugpress/ci.yml?style=social&logo=githubactions&label=CI)](https://github.com/fernandodilland/snugpress/actions/workflows/ci.yml)

Compressão de respostas HTTP que usa o comprimento do corpo, para o axum e qualquer outra
coisa construída sobre o [Tower](https://docs.rs/tower). O tamanho das respostas quase não
muda, e comprimi-las leva menos tempo de CPU.

Um handler que retorna JSON entrega um corpo completo, mas o middleware de compressão
geralmente o trata como um stream de comprimento desconhecido. O compressor então prepara
tabelas para megabytes a fim de comprimir alguns quilobytes. O `snugpress` comprime o
corpo de uma só vez, com tudo dimensionado para ele.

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

Os streams passam sem alteração. Para comprimi-los também, adicione o layer do
[tower-http](https://docs.rs/tower-http) por fora deste. Ele ignora o que já está
comprimido:

```rust,ignore
router.layer(SnugPress::new()).layer(CompressionLayer::new())
```

## Quanto ele economiza

Tempo de CPU que o servidor gasta em uma requisição inteira, comparado com o
`CompressionLayer` do tower-http 0.7.1:

| Corpo JSON | zstd | Intervalo de 95% | gzip | Intervalo de 95% |
|---|---|---|---|---|
| 2,0 KB, gerado | −16,9% | −19,8% a −15,6% | −25,8% | −26,9% a −24,7% |
| 2,8 KB, dados públicos | −19,0% | −19,9% a −18,0% | −33,7% | −34,1% a −33,0% |
| 8,1 KB, gerado | −11,2% | −13,5% a −9,9% | −29,1% | −30,1% a −27,8% |
| 14 KB, dados públicos | −11,3% | −12,5% a −9,7% | −23,0% | −23,6% a −21,6% |
| 40 KB, gerado | −4,0% | −5,4% a −2,4% | −26,7% | −28,1% a −26,3% |
| 55 KB, dados públicos | −5,4% | −7,5% a −4,3% | −22,2% | −22,9% a −21,6% |

Nesses testes, as respostas em zstd foram no máximo 0,4% maiores, e as em gzip no máximo
3,6%.

As condições: um servidor axum 0.8 com duas threads, HTTP/1.1 sem TLS, um token assinado e
uma sessão no Valkey verificados em cada requisição, um Intel i5-7400 e Linux 6.12. Os
dados gerados são lidos do Valkey, e os dados públicos (issues do GitHub e entradas do
crates.io) da memória. Cada número é a mediana de 50 rodadas medidas com o
[evenbench](https://crates.io/crates/evenbench), e uma segunda execução deu números
parecidos. O tower-http usou o `zlib-rs`, que é mais rápido que o padrão dele.

## De onde vem a diferença

- **zstd** recebe o comprimento junto com o corpo, então a janela e as tabelas não são
  maiores que o necessário. Para um corpo de 440 bytes, a compressão passou de 22,4 µs
  para 6,3 µs.
- **gzip** usa a [libdeflate](https://github.com/ebiggers/libdeflate), que é mais rápida
  que a zlib, mas precisa do corpo inteiro. O nível também depende do comprimento.

O parâmetro do zstd não é novo. O que este crate faz é levar um layer a usá-lo, e apenas
quando isso é seguro.

## Quando ele não ajuda

- **Corpos grandes com zstd.** Preparar as tabelas é uma parte pequena do trabalho: com
  40 KB a economia já fica em torno de 4%.
- **Latência.** A 1.500 requisições por segundo, a comparação do percentil 95 foi
  inconclusiva.
- **Dados muito repetitivos com gzip.** O maior aumento de tamanho, com um arquivo cheio
  de chaves repetidas, foi de 22%. `gzip_level` pode reduzi-lo.
- **Clientes que só aceitam Brotli.** Eles recebem o corpo sem compressão.
- **Um proxy que já comprime.** Deixe isso com o proxy.

## O que ele comprime

- Texto, JSON, XML, JavaScript, WebAssembly e SVG, de 1 KiB a 1 MiB. Os dois limites podem
  ser alterados.
- Apenas corpos de comprimento conhecido que estão prontos. Ele nunca espera por um.
- Nunca respostas parciais ou já codificadas, nem as que têm
  `Cache-Control: no-transform` ou um digest.
- Se o resultado não for menor, ele envia o original.

Ele define `Content-Encoding`, `Content-Length` e `Vary`. O `ETag` fica como está, para
que o `If-Match` continue funcionando.

## Segurança

- Comprimir um segredo junto com um texto escolhido por um atacante pode revelar o
  segredo, qualquer que seja o compressor ([BREACH](https://www.breachattack.com)). Envie
  `Cache-Control: no-transform` nessas respostas.
- Uma resposta nunca influencia outra. O zstd começa do zero toda vez, e os testes
  verificam que o gzip produz os mesmos bytes que com um compressor novo.
- A memória é limitada: até `max_size` para cada corpo enquanto é comprimido, e cerca de
  0,6 MB para cada thread que usa gzip.
- Não há código `unsafe` aqui. O zstd e a libdeflate são bibliotecas em C.

## Features

As duas são habilitadas por padrão.

| Feature | O que adiciona |
|---|---|
| `zstd` | Zstandard, preferido quando o cliente aceita os dois igualmente |
| `gzip` | gzip, por meio da libdeflate |

Para compilá-las é preciso um compilador C.

## Versão mínima de Rust suportada

Rust 1.88.

## Como contribuir

Relatos de bugs, ideias e pull requests são bem-vindos. Leia primeiro o
[CONTRIBUTING.md](../CONTRIBUTING.md) e use as
[Discussions](https://github.com/fernandodilland/snugpress/discussions) para
perguntas.

## Licença

O [snugpress](https://github.com/fernandodilland/snugpress) é distribuído
sob a [licença MIT](../LICENSE).
Copyright (c) 2026 [Fernando Dilland](https://github.com/fernandodilland).
