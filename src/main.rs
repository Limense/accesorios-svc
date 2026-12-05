use std::net::SocketAddr;
use std::path::PathBuf;

use accesorios_svc::auth::session::Keys;
use accesorios_svc::auth::{self, repository::UserRepository};
use accesorios_svc::catalog::import::import_file;
use accesorios_svc::config::Config;
use accesorios_svc::db;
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
    /// Create an admin account. The password is typed hidden, never as an argument.
    CreateUser {
        /// Lowercase letters, digits, '.', '_' or '-' (3 to 32 characters).
        username: String,
        /// Read the password from standard input (one line) instead of
        /// asking for it, for scripts: `printf '%s\n' "$PW" | ... --password-stdin`.
        #[arg(long)]
        password_stdin: bool,
    },
    /// Save the database and the photos into <dest>/<date-time>/ (safe while the server runs).
    Backup {
        /// Folder that will hold the backups.
        #[arg(default_value = "backups")]
        dest: PathBuf,
    },
    /// Replace the password of an existing admin (forgot-password path).
    SetPassword { username: String },
}

/// Asks for the password twice without echoing it.
fn prompt_new_password() -> Result<String, AnyError> {
    let first = rpassword::prompt_password("New password: ")?;
    let second = rpassword::prompt_password("Repeat it: ")?;
    if first != second {
        return Err("the two passwords are different".into());
    }
    Ok(first)
}

type AnyError = Box<dyn std::error::Error>;

/// `SESSION_SECRET` if set; otherwise a key file next to the database
/// (created on first run, readable only by its owner).
fn load_session_keys(db_path: &str) -> Result<Keys, AnyError> {
    if db_path == ":memory:" {
        return Ok(Keys::random()?);
    }
    let key_file = std::path::Path::new(db_path).with_file_name("session.key");
    let env_secret = std::env::var("SESSION_SECRET").ok();
    Ok(Keys::load(env_secret.as_deref(), &key_file)?)
}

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
        Command::CreateUser {
            username,
            password_stdin,
        } => {
            let password = if password_stdin {
                let mut line = String::new();
                std::io::stdin().read_line(&mut line)?;
                line.trim_end_matches(['\r', '\n']).to_string()
            } else {
                prompt_new_password()?
            };
            let name = auth::create_user(&UserRepository::new(conn), &username, &password).await?;
            println!("Admin {name:?} created. Sign in at /admin/login.");
            Ok(())
        }
        Command::SetPassword { username } => {
            let password = prompt_new_password()?;
            let name = auth::set_password(&UserRepository::new(conn), &username, &password).await?;
            println!("Password of {name:?} updated.");
            Ok(())
        }
        Command::Backup { dest } => {
            let paths = accesorios_svc::products::photos::Paths::from_env();
            let report = accesorios_svc::backup::run(
                &conn,
                &dest,
                &accesorios_svc::backup::stamp_now(),
                &paths,
            )
            .await?;
            println!(
                "Backup saved in {} ({} photo files, database checked).",
                report.dir.display(),
                report.photo_files
            );
            Ok(())
        }
        Command::Serve => {
            let config = Config::load()?;
            let keys = load_session_keys(&db_path)?;
            let state = AppState::new(conn, config, keys);
            // Listen on localhost only: Caddy is the public entry point.
            let addr: SocketAddr = std::env::var("BIND_ADDR")
                .unwrap_or_else(|_| "127.0.0.1:3000".into())
                .parse()?;
            let listener = tokio::net::TcpListener::bind(addr).await?;
            tracing::info!("listening on http://{addr}");
            axum::serve(
                listener,
                router(state).into_make_service_with_connect_info::<SocketAddr>(),
            )
            .with_graceful_shutdown(async {
                let _ = tokio::signal::ctrl_c().await;
            })
            .await?;
            Ok(())
        }
    }
}
