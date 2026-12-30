//! Images: files in the data folder's `images/`, each named for its contents.

use super::SignedIn;
use crate::http::{HttpError, JSON_LIMIT, body, done, json_body, ok};
use crate::passwords::hex;
use crate::server::Shared;
use axum::Router;
use axum::extract::{Path, Request, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use serde_json::{Value as Json, json};
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;

const TYPES: [(&str, &str); 8] = [
    ("png", "image/png"), ("jpeg", "image/jpeg"), ("gif", "image/gif"), ("heic", "image/heic"), ("webp", "image/webp"),
    ("tiff", "image/tiff"), ("pdf", "application/pdf"), ("svg", "image/svg+xml"),
];

pub fn routes() -> Router<Shared> {
    Router::new().route("/api/images/missing", post(missing)).route("/api/images/{name}", get(download).put(upload))
}

/// An image's name: the first 32 hex digits of its SHA-256, and its extension, which gives its type. None for
/// anything else, so a name never leads out of the folder.
fn parse(name: &str) -> Option<(&str, &'static str)> {
    let (hash, extension) = name.split_once('.')?;
    let is_hash = hash.len() == 32 && hash.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
    TYPES.iter().find(|(e, _)| is_hash && *e == extension).map(|(_, kind)| (hash, *kind))
}

pub fn is_image_name(name: &str) -> bool { parse(name).is_some() }

/// The ones the server doesn't have, of the images a device says it sent.
async fn missing(State(app): State<Shared>, SignedIn(_): SignedIn, request: Request) -> Result<Response, HttpError> {
    let body = json_body(request, JSON_LIMIT).await?;
    let names = body.get("names").and_then(Json::as_array).and_then(|names| names.iter().map(Json::as_str).collect::<Option<Vec<_>>>())
        .ok_or_else(|| HttpError::bad_request("“names” is a list of images' names."))?;
    let server = app.server();
    let mut missing = vec![];
    for name in names { if !server.store.has_image(name)? { missing.push(name); } }
    Ok(ok(json!(missing)))
}

async fn upload(State(app): State<Shared>, SignedIn(signed): SignedIn, Path(name): Path<String>, request: Request) -> Result<Response, HttpError> {
    let Some((hash, _)) = parse(&name) else {
        return Err(HttpError::new(StatusCode::BAD_REQUEST, "bad_name", "An image's name is 32 hex digits of its SHA-256 and its extension."));
    };
    let data = body(request, app.config.max_image_bytes).await?;
    if hex(&Sha256::digest(&data)[..16]) != hash { return Err(HttpError::new(StatusCode::BAD_REQUEST, "hash_mismatch", "The image doesn't match its name.")); }
    {
        let server = app.server();
        if server.store.has_image(&name)? { return Ok(done()); }
        // shortcut: images uploaded at the same moment can go over it by what's on its way; count those if it matters.
        let full = app.quota(&signed.user).map_or(Ok(false), |quota| server.store.usage(signed.user.id).map(|used| used + data.len() as i64 > quota))?;
        if full { return Err(HttpError::new(StatusCode::INSUFFICIENT_STORAGE, "storage_full", "Your storage is full.")); }
    }
    // Whole or not at all, and on the disk before the server says it has it. Each device's upload has its own name
    // until then.
    let (path, part) = (app.config.images().join(&name), app.config.images().join(format!("{name}.{}.part", signed.device.id)));
    let written = async {
        let mut file = tokio::fs::File::create(&part).await?;
        file.write_all(&data).await?;
        file.sync_all().await?;
        tokio::fs::rename(&part, &path).await
    }.await;
    if let Err(e) = written {
        let _ = tokio::fs::remove_file(&part).await;
        return Err(HttpError::internal(format!("couldn't write {name}: {e}")));
    }
    app.server().store.add_image(&name, signed.user.id, data.len())?;
    Ok(StatusCode::CREATED.into_response())
}

async fn download(State(app): State<Shared>, SignedIn(signed): SignedIn, Path(name): Path<String>) -> Result<Response, HttpError> {
    let missing = || HttpError::not_found("There's no such image.");
    let (_, kind) = parse(&name).ok_or_else(missing)?;
    if !app.server().store.can_see_image(signed.user.id, &name)? { return Err(missing()); }
    let data = tokio::fs::read(app.config.images().join(&name)).await.map_err(|e| { eprintln!("Couldn't read {name}: {e}"); missing() })?;
    let headers = [
        (header::CONTENT_TYPE, kind), (header::CACHE_CONTROL, "private, max-age=31536000, immutable"),
        // An SVG or PDF opened by itself runs nothing.
        (header::CONTENT_SECURITY_POLICY, "default-src 'none'"), (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    ];
    Ok((headers, data).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_images_own_name_will_do() {
        assert!(is_image_name("0123456789abcdef0123456789abcdef.png"));
        for bad in ["", "x.png", "0123456789ABCDEF0123456789abcdef.png", "0123456789abcdef0123456789abcdef.exe", "0123456789abcdef0123456789abcdef.png.part", "../../../0123456789abcdef012345678.png"] {
            assert!(!is_image_name(bad), "{bad}");
        }
    }
}
