use std::process::ExitCode;

use scheduling_api::{Config, router};
use tokio::net::TcpListener;

/// Cloud Run sends SIGTERM before stopping an instance.
async fn shutdown() {
    use tokio::signal::unix::{SignalKind, signal};
    let mut terminate = signal(SignalKind::terminate()).expect("can listen for SIGTERM");
    tokio::select! {
        _ = terminate.recv() => {}
        _ = tokio::signal::ctrl_c() => {}
    }
}

async fn serve() -> Result<(), String> {
    let config = Config::from_vars(|name| std::env::var(name).ok())?;
    let port = std::env::var("PORT").unwrap_or_else(|_| "8080".into());
    let port: u16 = port.parse().map_err(|_| "PORT must be a port number")?;
    let listener = TcpListener::bind(("0.0.0.0", port))
        .await
        .map_err(|e| format!("cannot listen on port {port}: {e}"))?;
    match &config.allowed_origin {
        Some(origin) => println!("listening on port {port}, CORS for {origin:?}"),
        None => println!("listening on port {port}, no cross-origin requests allowed"),
    }
    axum::serve(listener, router(&config))
        .with_graceful_shutdown(shutdown())
        .await
        .map_err(|e| e.to_string())
}

#[tokio::main]
async fn main() -> ExitCode {
    match serve().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
