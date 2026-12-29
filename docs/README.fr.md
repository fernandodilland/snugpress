# snugpress

[English](../README.md) · [Español](README.es.md) · [Português](README.pt-BR.md) · **Français** · [Deutsch](README.de.md) · [日本語](README.ja.md) · [简体中文](README.zh-CN.md)

[![Software License](https://img.shields.io/badge/license-MIT-brightgreen.svg?style=social)](../LICENSE)
[![crates.io version](https://img.shields.io/crates/v/snugpress?style=social&logo=rust)](https://crates.io/crates/snugpress)
[![crates.io downloads](https://img.shields.io/crates/d/snugpress?style=social&logo=rust)](https://crates.io/crates/snugpress)
[![docs.rs](https://img.shields.io/docsrs/snugpress?style=social&logo=docsdotrs)](https://docs.rs/snugpress)
[![CI](https://img.shields.io/github/actions/workflow/status/fernandodilland/snugpress/ci.yml?style=social&logo=githubactions&label=CI)](https://github.com/fernandodilland/snugpress/actions/workflows/ci.yml)

Une compression des réponses HTTP qui exploite la longueur du corps, pour axum et tout ce
qui est construit sur [Tower](https://docs.rs/tower). La taille des réponses change à
peine, et les compresser demande moins de temps CPU.

Un handler qui renvoie du JSON fournit un corps complet, mais le middleware de compression
le traite généralement comme un flux de longueur inconnue. Le compresseur prépare alors
des tables pour des mégaoctets afin de compresser quelques kilooctets. `snugpress`
compresse le corps en une seule fois, avec tout dimensionné pour lui.

## Utilisation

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

Les flux passent sans être modifiés. Pour les compresser eux aussi, ajoutez le layer de
[tower-http](https://docs.rs/tower-http) à l'extérieur de celui-ci. Il ignore ce qui est
déjà compressé :

```rust,ignore
router.layer(SnugPress::new()).layer(CompressionLayer::new())
```

## Ce qu'il fait gagner

Temps CPU que le serveur consacre à une requête entière, comparé à celui obtenu avec le
`CompressionLayer` de tower-http 0.7.1 :

| Corps JSON | zstd | Intervalle à 95% | gzip | Intervalle à 95% |
|---|---|---|---|---|
| 2,0 KB, généré | −16,9% | −19,8% à −15,6% | −25,8% | −26,9% à −24,7% |
| 2,8 KB, données publiques | −19,0% | −19,9% à −18,0% | −33,7% | −34,1% à −33,0% |
| 8,1 KB, généré | −11,2% | −13,5% à −9,9% | −29,1% | −30,1% à −27,8% |
| 14 KB, données publiques | −11,3% | −12,5% à −9,7% | −23,0% | −23,6% à −21,6% |
| 40 KB, généré | −4,0% | −5,4% à −2,4% | −26,7% | −28,1% à −26,3% |
| 55 KB, données publiques | −5,4% | −7,5% à −4,3% | −22,2% | −22,9% à −21,6% |

Dans ces tests, les réponses zstd étaient au plus 0,4% plus grosses, et les réponses gzip
au plus 3,6%.

Les conditions : un serveur axum 0.8 avec deux threads, HTTP/1.1 sans TLS, un token signé
et une session dans Valkey vérifiés à chaque requête, un Intel i5-7400 et Linux 6.12. Les
données générées sont lues depuis Valkey, et les données publiques (des issues GitHub et
des entrées de crates.io) depuis la mémoire. Chaque chiffre est la médiane de 50 tours
mesurés avec [evenbench](https://crates.io/crates/evenbench), et une seconde exécution a
donné des chiffres similaires. tower-http utilisait `zlib-rs`, qui est plus rapide que son
choix par défaut.

## D'où vient la différence

- **zstd** reçoit la longueur avec le corps, si bien que sa fenêtre et ses tables ne sont
  pas plus grandes que nécessaire. Pour un corps de 440 octets, la compression est passée
  de 22,4 µs à 6,3 µs.
- **gzip** utilise [libdeflate](https://github.com/ebiggers/libdeflate), qui est plus
  rapide que zlib mais a besoin du corps entier. Le niveau dépend aussi de la longueur.

Le paramètre de zstd n'est pas nouveau. L'apport de ce crate est de le faire utiliser par
un layer, et uniquement quand c'est sûr.

## Quand il n'aide pas

- **Les gros corps avec zstd.** La préparation des tables est une petite partie du
  travail : à 40 KB, le gain tourne déjà autour de 4%.
- **La latence.** À 1 500 requêtes par seconde, la comparaison du 95e centile n'a pas été
  concluante.
- **Les données très répétitives avec gzip.** La plus forte augmentation de taille, avec
  un fichier rempli de clés répétées, a été de 22%. `gzip_level` peut la réduire.
- **Les clients qui n'acceptent que Brotli.** Ils reçoivent le corps non compressé.
- **Un proxy qui compresse déjà.** Laissez cela au proxy.

## Ce qu'il compresse

- Texte, JSON, XML, JavaScript, WebAssembly et SVG, de 1 KiB à 1 MiB. Les deux limites
  sont modifiables.
- Uniquement les corps de longueur connue qui sont prêts. Il n'en attend jamais un.
- Jamais les réponses partielles ou déjà encodées, ni celles qui ont
  `Cache-Control: no-transform` ou un digest.
- Si le résultat n'est pas plus petit, il envoie l'original.

Il définit `Content-Encoding`, `Content-Length` et `Vary`. `ETag` reste tel quel, pour que
`If-Match` continue de fonctionner.

## Sécurité

- Compresser un secret avec un texte choisi par un attaquant peut révéler le secret, quel
  que soit le compresseur ([BREACH](https://www.breachattack.com)). Envoyez
  `Cache-Control: no-transform` dans ces réponses.
- Une réponse n'en influence jamais une autre. zstd repart de zéro à chaque fois, et les
  tests vérifient que gzip produit les mêmes octets qu'avec un compresseur neuf.
- La mémoire est bornée : jusqu'à `max_size` pour chaque corps pendant sa compression, et
  environ 0,6 MB pour chaque thread qui utilise gzip.
- Il n'y a aucun code `unsafe` ici. zstd et libdeflate sont des bibliothèques C.

## Fonctionnalités

Les deux sont activées par défaut.

| Fonctionnalité | Ajoute |
|---|---|
| `zstd` | Zstandard, préféré quand le client accepte les deux à égalité |
| `gzip` | gzip, via libdeflate |

Leur compilation nécessite un compilateur C.

## Version minimale de Rust prise en charge

Rust 1.88.

## Contribuer

Les signalements de bugs, les idées et les pull requests sont les bienvenus.
Lisez d'abord [CONTRIBUTING.md](../CONTRIBUTING.md), et utilisez les
[Discussions](https://github.com/fernandodilland/snugpress/discussions) pour
vos questions.

## Licence

[snugpress](https://github.com/fernandodilland/snugpress) est distribué
sous la [licence MIT](../LICENSE).
Copyright (c) 2026 [Fernando Dilland](https://github.com/fernandodilland).
