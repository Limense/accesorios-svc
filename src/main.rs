use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use accesorios_svc::catalog::import::import_file;
use accesorios_svc::catalog::repository::CatalogRepository;
use accesorios_svc::config::Config;
use accesorios_svc::db;
use accesorios_svc::i18n::I18n;
use accesorios_svc::web::{AppState, router};
use clap::{Parser, Subcommand};
use tracing_subscriber::EnvFilter;

#[derive(Parser)]
#[command(name = "accesorios-svc", version, about = "Online store engine")]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Start the web server (default).
    Serve,
    /// Load products from a JSON file. Safe to run again: it never duplicates.
    Import {
        /// Path to the catalog JSON (see examples/catalog.sample.json).
        file: PathBuf,
    },
}

type AnyError = Box<dyn std::error::Error>;

#[tokio::main]
async fn main() -> Result<(), AnyError> {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .init();

    let cli = Cli::parse();
    let db_path = std::env::var("DATABASE_PATH").unwrap_or_else(|_| "database/store.db".into());
    let conn = db::open(&db_path).await?;

    match cli.command.unwrap_or(Command::Serve) {
        Command::Import { file } => {
            let report = import_file(&conn, &file).await?;
            println!(
                "Imported {}: {} products created, {} updated, {} variants added.",
                file.display(),
                report.products_created,
                report.products_updated,
                report.variants_added
            );
            Ok(())
        }
        Command::Serve => {
            let config = Config::load()?;
            let state = AppState {
                repo: CatalogRepository::new(conn),
                config: Arc::new(config),
                i18n: Arc::new(I18n::load()),
            };
            // Listen on localhost only: Caddy is the public entry point.
            let addr: SocketAddr = std::env::var("BIND_ADDR")
                .unwrap_or_else(|_| "127.0.0.1:3000".into())
                .parse()?;
            let listener = tokio::net::TcpListener::bind(addr).await?;
            tracing::info!("listening on http://{addr}");
            axum::serve(listener, router(state))
                .with_graceful_shutdown(async {
                    let _ = tokio::signal::ctrl_c().await;
                })
                .await?;
            Ok(())
        }
    }
}
