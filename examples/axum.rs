//! `cargo run --example axum`, and then
//! `curl -si -H 'accept-encoding: zstd' localhost:3000/items | head -5`

use axum::{Json, Router, routing::get};
use snugpress::SnugPress;

#[tokio::main(flavor = "current_thread")]
async fn main() -> std::io::Result<()> {
    let items = || async { Json((0..500).map(|n| format!("item {n}")).collect::<Vec<_>>()) };
    let app = Router::new()
        .route("/items", get(items))
        .layer(SnugPress::new());

    let listener = tokio::net::TcpListener::bind("127.0.0.1:3000").await?;
    println!("http://{}/items", listener.local_addr()?);
    axum::serve(listener, app).await
}
