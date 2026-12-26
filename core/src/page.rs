//! A web page's title and icon, for a link to it (specs/features/links.md).
use fancy_regex::Regex;
use reqwest::Url;
use std::sync::LazyLock;
use std::time::Duration;

/// `icons`: where its icon may be, the best first.
#[derive(Debug, Default, PartialEq)]
pub struct Page { pub title: Option<String>, pub icons: Vec<String> }

fn found(pattern: &Regex, text: &str) -> Option<String> { let c = pattern.captures(text).ok()??; (1..c.len()).find_map(|n| c.get(n)).map(|m| m.as_str().to_string()) }
/// A tag's attribute, in quotes or without.
fn attribute(tag: &str, name: &str) -> Option<String> { found(&Regex::new(&format!(r#"(?i)\s{name}\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s"'>]+))"#)).ok()?, tag) }

/// The characters a page's text names: the few that titles use, and any by number.
fn unescaped(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let named = rest.find(';').filter(|end| *end < 12).and_then(|end| {
            let name = &rest[1..end];
            let c = match name {
                "amp" => '&', "lt" => '<', "gt" => '>', "quot" => '"', "apos" => '\'', "nbsp" => ' ', "ndash" => '–', "mdash" => '—', "hellip" => '…', "middot" => '·', "bull" => '•', "raquo" => '»', "laquo" => '«',
                "lsquo" => '‘', "rsquo" => '’', "ldquo" => '“', "rdquo" => '”', "copy" => '©', "reg" => '®', "trade" => '™', "eacute" => 'é',
                _ => { let n = name.strip_prefix('#')?; char::from_u32(match n.strip_prefix(['x', 'X']) { Some(hex) => u32::from_str_radix(hex, 16).ok()?, None => n.parse().ok()? })? }
            };
            Some((c, end + 1))
        });
        match named { Some((c, end)) => { out.push(c); rest = &rest[end..]; } None => { out.push('&'); rest = &rest[1..]; } }
    }
    out + rest
}

/// What the page at `address` says it's called, and where its icon is.
/// shortcut: read as UTF-8, so an old page in another encoding loses its accents; go by its charset when one's seen.
pub fn read(html: &str, address: &str) -> Page {
    static TAGS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?i)<(?:meta|link)\s(?:[^>"']|"[^"]*"|'[^']*')*>"#).unwrap());
    static TITLE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?is)<title[^>]*>(.*?)</title>").unwrap());
    let tags: Vec<&str> = TAGS.find_iter(html).filter_map(|m| Some(m.ok()?.as_str())).collect();
    let is = |tag: &str, key: &str, value: &str| attribute(tag, key).is_some_and(|v| v.eq_ignore_ascii_case(value));
    let tidy = |t: String| Some(unescaped(&t).split_whitespace().collect::<Vec<_>>().join(" ")).filter(|t| !t.is_empty());
    let named = tags.iter().find(|t| is(t, "property", "og:title") || is(t, "name", "og:title")).and_then(|t| attribute(t, "content")).and_then(tidy);
    let title = named.or_else(|| found(&TITLE, html).and_then(tidy)).map(|t| t.chars().take(300).collect());
    let rel = |t: &str| attribute(t, "rel").unwrap_or_default().to_lowercase();
    let links = |ok: &dyn Fn(&str) -> bool| tags.iter().filter(|t| ok(&rel(t))).filter_map(|t| attribute(t, "href")).map(|h| unescaped(&h)).collect::<Vec<_>>();
    let mut all = links(&|r| r.contains("apple-touch-icon"));
    all.extend(links(&|r| r.split_whitespace().any(|w| w == "icon")));
    all.push("/favicon.ico".into());
    let base = Url::parse(address).ok();
    let icons = all.iter().filter_map(|h| Some(base.as_ref()?.join(h).ok()?.to_string())).filter(|u| u.starts_with("http")).collect();
    Page { title, icons }
}

async fn get(http: &reqwest::Client, address: &str, most: usize) -> Option<(Vec<u8>, String)> {
    let mut answer = http.get(address).send().await.ok()?.error_for_status().ok()?;
    let at = answer.url().to_string();
    let mut out = Vec::new();
    while out.len() < most { match answer.chunk().await.ok()? { Some(part) => out.extend_from_slice(&part), None => break } }
    out.truncate(most);
    Some((out, at))
}

/// Looks up a page's title, and its icon with `decode`, which makes what was found a small PNG (or nothing, if it isn't a
/// picture: the next is tried). Takes as long as the site does, up to about half a minute: not on the thread windows are on.
pub fn look_up(address: &str, decode: impl Fn(&[u8]) -> Option<Vec<u8>>) -> (Option<String>, Option<Vec<u8>>) {
    let nothing = (None, None);
    if !["http://", "https://"].iter().any(|s| address.to_lowercase().starts_with(s)) { return nothing; }
    let Ok(run) = tokio::runtime::Builder::new_current_thread().enable_all().build() else { return nothing };
    let Ok(http) = reqwest::Client::builder().use_preconfigured_tls((*crate::api::tls()).clone()).timeout(Duration::from_secs(8)).user_agent("Mozilla/5.0 Goby").build() else { return nothing };
    run.block_on(async {
        let Some((html, at)) = get(&http, address, 512 * 1024).await else { return nothing };
        let page = read(&String::from_utf8_lossy(&html), &at);
        for icon in page.icons.iter().take(4) {
            if let Some(found) = get(&http, icon, 1024 * 1024).await.and_then(|(data, _)| decode(&data)) { return (page.title, Some(found)); }
        }
        (page.title, None)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};

    #[test]
    fn a_pages_title_and_icons() {
        let html = r#"<head><title> A &amp; B&#8217;s
            page</title><link rel="shortcut icon" href=/i.png><link href='t.png?a=1&amp;b=2' rel="apple-touch-icon"><link rel="stylesheet" href="x.css">"#;
        let p = read(html, "https://a.example/b/c");
        assert_eq!(p.title.as_deref(), Some("A & B’s page"));
        assert_eq!(p.icons, ["https://a.example/b/t.png?a=1&b=2", "https://a.example/i.png", "https://a.example/favicon.ico"]);
        let p = read(r#"<title>Site</title><meta content="The > page" property="og:title">"#, "https://a.example");
        assert_eq!(p.title.as_deref(), Some("The > page"));
        assert_eq!(read("no title & nothing;", "nowhere"), Page::default());
        assert_eq!(unescaped("a & b &bogus; &#x41;&#99999999; &"), "a & b &bogus; A&#99999999; &");
    }

    #[test]
    fn a_page_is_looked_up() {
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let at = format!("http://{}", server.local_addr().unwrap());
        std::thread::spawn(move || for mut s in server.incoming().flatten() {
            let mut asked = [0; 2048];
            let n = s.read(&mut asked).unwrap_or(0);
            let asked = String::from_utf8_lossy(&asked[..n]).to_string();
            let (code, body) = if asked.starts_with("GET /page ") { ("200 OK", "<title>Here</title><link rel=icon href=/broken>") } else if asked.starts_with("GET /broken") { ("200 OK", "text") } else if asked.starts_with("GET /favicon.ico") { ("200 OK", "icon") } else { ("404 Not Found", "") };
            let _ = write!(s, "HTTP/1.1 {code}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
        });
        let decode = |d: &[u8]| (d == b"icon").then(|| b"png".to_vec());
        assert_eq!(look_up(&format!("{at}/page"), decode), (Some("Here".into()), Some(b"png".to_vec())));
        assert_eq!(look_up(&format!("{at}/gone"), decode), (None, None));
        assert_eq!(look_up("file:///etc/passwd", decode), (None, None));
    }
}
