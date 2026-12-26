//! A Goby Server for the apps' own tests, which `scripts/test-server.sh` runs: starts one on a temporary data folder,
//! with accounts `piper` and `sam`, and `temp`, who has a temporary password; prints how to reach it, and its accounts, as
//! one line of JSON; and stops when its input closes.

#[allow(dead_code, unused_imports)]
#[path = "../tests/server/support/mod.rs"]
mod support;

use serde_json::json;
use support::Server;
use tokio::io::AsyncReadExt;

#[tokio::main]
async fn main() {
    let server = Server::start().await;
    let (piper, sam) = (server.account("piper").await, server.account("sam").await);
    let temporary = "temporary-password";
    server.admin().await.send("/admin/users", &[("username", "temp"), ("displayName", "Temp"), ("password", temporary)]).await;
    println!("{}", json!({ "base": server.base, "username": piper.username, "password": piper.password, "other": sam.username, "otherPassword": sam.password, "temp": "temp", "tempPassword": temporary }));
    let _ = tokio::io::stdin().read_to_end(&mut Vec::new()).await;
}
