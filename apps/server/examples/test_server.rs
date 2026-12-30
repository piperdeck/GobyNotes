//! A Goby Server for the apps' own tests, which `scripts/test-server.sh` runs: starts one on a temporary data folder,
//! with accounts `piper` and `sam`, and `temp`, who has a temporary password; prints how to reach it, and its accounts, as
//! one line of JSON; and stops when its input closes. It can also be restored from a backup: `backup` makes one, and
//! `restore` starts the server again from it, at the same address; each answers with a line.

#[allow(dead_code, unused_imports)]
#[path = "../tests/server/support/mod.rs"]
mod support;

use serde_json::json;
use support::Server;
use support::server::{DataFolder, command};
use tokio::io::{AsyncBufReadExt, BufReader};

#[tokio::main]
async fn main() {
    let mut server = Server::start().await;
    let (piper, sam) = (server.account("piper").await, server.account("sam").await);
    let temporary = "temporary-password";
    server.admin().await.send("/admin/users", &[("username", "temp"), ("displayName", "Temp"), ("password", temporary)]).await;
    println!("{}", json!({ "base": server.base, "username": piper.username, "password": piper.password, "other": sam.username, "otherPassword": sam.password, "temp": "temp", "tempPassword": temporary }));
    let port = server.base.rsplit(':').next().unwrap().to_string();
    let backups = DataFolder::new();
    let tar = backups.path().join("goby.tar");
    let mut commands = BufReader::new(tokio::io::stdin()).lines();
    while let Ok(Some(line)) = commands.next_line().await {
        match line.as_str() {
            "backup" => assert!(command(server.data.path()).arg("backup").arg(&tar).output().await.unwrap().status.success()),
            "restore" => {
                server.stop().await;
                let data = DataFolder::new();
                assert!(tokio::process::Command::new("tar").arg("-xf").arg(&tar).arg("-C").arg(data.path()).status().await.unwrap().success());
                server = Server::on(data, &[("GOBY_ALLOW_HTTP", "true"), ("GOBY_SERVER_NAME", "Test server"), ("PORT", &port)]).await;
            }
            other => panic!("“{other}” isn't backup or restore"),
        }
        println!("done");
    }
}
