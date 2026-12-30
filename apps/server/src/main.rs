//! Goby Server (specs/apps/server.md): syncs notes between people's devices, and lets them share.
//!
//! - `http` is what every request goes through, on its way to `api` (the apps), `admin` (the panel) or `sockets`.
//! - `server` is what the server knows and does, whoever asks. It ties together `store` (the database's queries),
//!   `sync` (the documents, with the core) and `live` (who's in which note, and notices).
//! - `db`, `documents`, `docid`, `passwords` and `config` are what those are made of.

mod admin;
mod api;
mod commands;
mod config;
mod db;
mod docid;
mod documents;
mod http;
mod live;
mod passwords;
mod server;
mod sockets;
mod store;
mod sync;

use config::{Config, version};
use server::App;
use std::error::Error;
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};
use std::path::Path;
use std::process::ExitCode;
use std::sync::Arc;
use tokio::net::TcpListener;
use tokio::signal::unix::{SignalKind, signal};

fn main() -> ExitCode {
    let words: Vec<String> = std::env::args().skip(1).collect();
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    let done = match words[..] {
        [] | ["serve"] => serve(),
        ["backup", file] => backup(file),
        ["export", username, folder] => export(username, folder),
        ["version" | "--version"] => { println!("{}", version()); Ok(()) }
        _ => return usage(),
    };
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => { eprintln!("{e}"); ExitCode::FAILURE }
    }
}

fn usage() -> ExitCode {
    eprintln!("Goby Server {}

  goby-server [serve]                  run the server
  goby-server backup <file>            write a consistent snapshot (a tar of the database and images)
  goby-server export <user> <folder>   write a user's notes as note files and images", version());
    ExitCode::from(2)
}

fn backup(file: &str) -> Result<(), Box<dyn Error>> {
    commands::backup(&Config::from_env()?, Path::new(file))?;
    println!("Backed up to {file}. To restore, stop the server and unpack it into the data volume.");
    Ok(())
}

fn export(username: &str, folder: &str) -> Result<(), Box<dyn Error>> {
    let folder = Path::new(folder).join("Notes");
    let (notes, images) = commands::export(&Config::from_env()?, username, &folder)?;
    println!("Exported {notes} notes and {images} images for {username} to {}.", folder.display());
    Ok(())
}

#[tokio::main]
async fn serve() -> Result<(), Box<dyn Error>> {
    let config = Config::from_env()?;
    let store = store::Store { db: db::open(&config.data)? };
    // Both kinds of address, or only the old kind where there's no IPv6.
    let listener = match TcpListener::bind((Ipv6Addr::UNSPECIFIED, config.port)).await {
        Ok(listener) => listener,
        Err(_) => TcpListener::bind((Ipv4Addr::UNSPECIFIED, config.port)).await.map_err(|e| format!("Couldn't listen on port {}: {e}", config.port))?,
    };
    let port = listener.local_addr()?.port();
    let app = Arc::new(App::new(config, store)?);
    if let Some(token) = &app.server().setup_token {
        // Without plain HTTP, the link only works through the HTTPS proxy, whose address we may not know.
        let base = app.config.public_url.clone().unwrap_or(if app.config.allow_http { format!("http://localhost:{port}") } else { "https://<your server's address>".into() });
        println!("\nNo accounts yet. Open this link to make the first one, an admin:\n\n  {base}/admin/setup/{token}\n");
    }
    let advertised = app.config.advertise.then(|| advertise(&app.config.name, port).inspect_err(|e| println!("Couldn't advertise on the local network: {e}")).ok()).flatten();
    println!("Goby Server {} (“{}”) listening on port {port}", version(), app.config.name);

    let (mut interrupted, mut stopped) = (signal(SignalKind::interrupt())?, signal(SignalKind::terminate())?);
    let stopping = app.clone();
    let until_asked = async move {
        tokio::select! { _ = interrupted.recv() => {}, _ = stopped.recv() => {} }
        stopping.server().stop();
    };
    let routes = http::routes(app).into_make_service_with_connect_info::<SocketAddr>();
    axum::serve(listener, routes).with_graceful_shutdown(until_asked).await?;
    // Says goodbye on the network, so apps stop listing it.
    if let Some(daemon) = advertised && let Ok(gone) = daemon.shutdown() { let _ = gone.recv_timeout(std::time::Duration::from_secs(1)); }
    Ok(())
}

/// Advertises the server on the local network (Bonjour), where the apps look for one.
fn advertise(name: &str, port: u16) -> mdns_sd::Result<mdns_sd::ServiceDaemon> {
    // A host name of its own, so it's never this computer's, which has its own responder.
    let host = format!("goby-{}.local.", passwords::new_device_id());
    let service = mdns_sd::ServiceInfo::new("_goby._tcp.local.", name, &host, "", port, &[("version", version())][..])?.enable_addr_auto();
    let daemon = mdns_sd::ServiceDaemon::new()?;
    daemon.register(service)?;
    Ok(daemon)
}
