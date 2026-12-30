//! The server's settings, from environment variables ("Running it" in specs/apps/server.md).

use ipnet::IpNet;
use std::collections::HashMap;
use std::net::IpAddr;
use std::path::PathBuf;

/// The protocol versions this server speaks, oldest first (format/SyncFormat.md, "Protocol").
pub const PROTOCOLS: [i64; 1] = [4];

/// Cargo.toml's version, shown as the apps show theirs: 0.5.0 as 0.5 (specs/project.md, "Versions").
pub fn version() -> &'static str {
    let v = env!("CARGO_PKG_VERSION");
    v.strip_suffix(".0").unwrap_or(v)
}

pub struct Config {
    pub data: PathBuf,
    pub port: u16,
    pub name: String,
    pub public_url: Option<String>,
    pub trusted_proxies: Vec<IpNet>,
    pub allow_http: bool,
    pub max_image_bytes: usize,
    /// Each user's default quota, in bytes; none for no limit.
    pub user_quota: Option<i64>,
    pub advertise: bool,
}

impl Config {
    pub fn from_env() -> Result<Config, String> { Config::from(std::env::vars().collect()) }

    fn from(env: HashMap<String, String>) -> Result<Config, String> {
        // shortcut: STICKLER_* settings from before the rename still count (GOBY_* wins); drop once no deployment uses them.
        let get = |name: &str| {
            env.get(&format!("GOBY_{name}")).or_else(|| env.get(&format!("STICKLER_{name}"))).map(|v| v.trim()).filter(|v| !v.is_empty())
        };
        let flag = |name, fallback| get(name).map_or(fallback, |v| ["1", "true", "yes"].contains(&v.to_lowercase().as_str()));
        // One that isn't a number above 0 has never stopped the server: it's as if it weren't set.
        let number = |name| {
            let n = get(name)?.parse::<f64>().ok().filter(|n| n.is_finite() && *n > 0.0);
            if n.is_none() { println!("Ignoring GOBY_{name}, which isn't a number above 0."); }
            n
        };
        let port = env.get("PORT").map_or("8080", |p| p.trim());
        Ok(Config {
            data: get("DATA").unwrap_or("/data").into(),
            port: port.parse().map_err(|_| format!("PORT: “{port}” isn't a port"))?,
            name: get("SERVER_NAME").unwrap_or("Goby Server").into(),
            public_url: get("PUBLIC_URL").map(|u| u.trim_end_matches('/').to_string()),
            trusted_proxies: proxies(get("TRUSTED_PROXIES").unwrap_or(""))?,
            allow_http: flag("ALLOW_HTTP", false),
            max_image_bytes: (number("MAX_IMAGE_MB").unwrap_or(25.0) * 1024.0 * 1024.0) as usize,
            user_quota: number("USER_QUOTA_GB").map(gigabytes),
            advertise: flag("ADVERTISE", true),
        })
    }

    pub fn images(&self) -> PathBuf { self.data.join("images") }
}

pub fn gigabytes(n: f64) -> i64 { (n * 1024f64.powi(3)).round() as i64 }

/// A comma-separated list of addresses and CIDR ranges (`172.16.0.0/12`, `::1`).
fn proxies(list: &str) -> Result<Vec<IpNet>, String> {
    list.split(',').map(str::trim).filter(|s| !s.is_empty())
        .map(|s| s.parse().or_else(|_| s.parse::<IpAddr>().map(IpNet::from)).map_err(|_| format!("GOBY_TRUSTED_PROXIES: “{s}” isn't an address")))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(env: &[(&str, &str)]) -> Result<Config, String> {
        Config::from(env.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect())
    }

    #[test]
    fn unset_and_empty_settings_have_defaults() {
        for env in [&[][..], &[("GOBY_USER_QUOTA_GB", ""), ("GOBY_ADVERTISE", ""), ("GOBY_MAX_IMAGE_MB", "")]] {
            let c = config(env).unwrap();
            assert_eq!((c.port, c.name.as_str(), c.max_image_bytes, c.user_quota), (8080, "Goby Server", 25 << 20, None));
            assert!(c.advertise && !c.allow_http && c.trusted_proxies.is_empty());
        }
    }

    #[test]
    fn a_port_or_proxy_that_makes_no_sense_stops_the_server_and_a_number_is_ignored() {
        for bad in [("PORT", "http"), ("GOBY_TRUSTED_PROXIES", "10.0.0.0/8, proxy")] {
            assert!(config(&[bad]).is_err(), "{bad:?}");
        }
        assert_eq!(config(&[("GOBY_USER_QUOTA_GB", "none"), ("GOBY_MAX_IMAGE_MB", "-1")]).unwrap().user_quota, None);
        let c = config(&[("GOBY_TRUSTED_PROXIES", " 10.0.0.0/8,::1 "), ("GOBY_PUBLIC_URL", "https://goby.example//"), ("GOBY_USER_QUOTA_GB", "0.5")]).unwrap();
        assert_eq!((c.trusted_proxies.len(), c.public_url.as_deref(), c.user_quota), (2, Some("https://goby.example"), Some(1 << 29)));
    }

    #[test]
    fn settings_from_before_the_rename_count_and_the_new_names_win() {
        assert_eq!(config(&[("STICKLER_DATA", "/old")]).unwrap().data, PathBuf::from("/old"));
        assert_eq!(config(&[("STICKLER_SERVER_NAME", "Old"), ("GOBY_SERVER_NAME", "New")]).unwrap().name, "New");
    }
}
