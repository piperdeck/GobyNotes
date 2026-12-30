use super::{Reply, Server};

/// An admin's browser in the admin panel: its cookie, and the CSRF token its pages carry.
pub struct Browser {
    base: String,
    pub cookie: String,
    http: reqwest::Client,
}

impl Browser {
    /// Makes the server's first account, `root`, with its setup link.
    pub async fn set_up(server: &Server) -> Browser {
        let link = server.setup_link.as_ref().expect("a server without accounts prints a link");
        let made = Browser::form(server, link, "", &[("username", "root"), ("displayName", "Root"), ("password", "root-password")]).await;
        assert_eq!(made.status, 303, "{}", text(&made));
        Browser::with_cookie_of(server, &made)
    }

    pub async fn sign_in(server: &Server, username: &str, password: &str) -> Result<Browser, Reply> {
        let reply = Browser::form(server, "/admin/login", "", &[("username", username), ("password", password)]).await;
        if reply.status == 303 { Ok(Browser::with_cookie_of(server, &reply)) } else { Err(reply) }
    }

    fn with_cookie_of(server: &Server, reply: &Reply) -> Browser {
        let cookie = reply.header("set-cookie").split(';').next().unwrap().to_string();
        assert!(cookie.starts_with("goby_admin="), "{cookie}");
        Browser { base: server.base.clone(), cookie, http: reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).build().unwrap() }
    }

    /// A form sent as it is, with any cookie.
    pub async fn form(server: &Server, path: &str, cookie: &str, fields: &[(&str, &str)]) -> Reply {
        Reply::read(server.request("POST", path).header("cookie", cookie).form(fields).send().await.unwrap()).await
    }

    pub async fn page(&self, path: &str) -> String {
        text(&Reply::read(self.http.get(format!("{}{path}", self.base)).header("cookie", &self.cookie).send().await.unwrap()).await)
    }

    /// Fills in and sends one of the panel's forms.
    pub async fn send(&self, path: &str, fields: &[(&str, &str)]) -> Reply {
        let page = self.page("/admin").await;
        let csrf = between(&page, r#"name="csrf" value=""#, "\"").expect("signed in, the page has forms");
        let fields: Vec<_> = fields.iter().copied().chain([("csrf", csrf)]).collect();
        Reply::read(self.http.post(format!("{}{path}", self.base)).header("cookie", &self.cookie).form(&fields).send().await.unwrap()).await
    }

    /// A new invite code.
    pub async fn invite(&self) -> String {
        let made = self.send("/admin/invites", &[]).await;
        made.header("location").strip_prefix("/admin?invite=").expect("back to the panel, with the code").to_string()
    }

    /// The path of a user's page, from the list of users.
    pub async fn user(&self, username: &str) -> Option<String> {
        let page = self.page("/admin").await;
        let end = page.find(&format!("\">{username}</a>"))?;
        page[..end].rfind("/admin/users/").map(|start| page[start..end].to_string())
    }

    /// Does something on a user's page: `lock`, `delete`….
    pub async fn act(&self, username: &str, action: &str, fields: &[(&str, &str)]) -> Reply {
        let user = self.user(username).await.expect("the user is listed");
        self.send(&format!("{user}/{action}"), fields).await
    }
}

pub fn text(reply: &Reply) -> String { String::from_utf8(reply.bytes.clone()).unwrap() }

/// What's between `start` and the next `end`.
pub fn between<'a>(text: &'a str, start: &str, end: &str) -> Option<&'a str> {
    let rest = &text[text.find(start)? + start.len()..];
    Some(&rest[..rest.find(end)?])
}
