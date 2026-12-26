//! Goby Server from outside: each test starts a server of its own on an empty data folder and talks to it over HTTP
//! and WebSockets, as devices and browsers do. Nothing here uses the server's own code, so the same tests run against
//! any `goby-server`: this one, or the command `GOBY_SERVER` names (split at spaces).

mod support;

mod accounts;
mod admin;
mod files;
mod images;
mod live;
mod notes;
mod sharing;
mod sync;
mod transport;
