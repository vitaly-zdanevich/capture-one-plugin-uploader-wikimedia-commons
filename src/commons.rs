//! MediaWiki Action API. Each signed-in account gets its own in-memory cookie jar.
use crate::store::{self, Stash};
use crate::{
    page::{Page, category},
    photo::Photo,
};
use anyhow::{Context, Result, bail, ensure};
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use reqwest::{
    Client, RequestBuilder,
    multipart::{Form, Part},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{path::Path, time::Duration};
use tokio::io::{AsyncReadExt, AsyncSeekExt};
use tokio_util::io::ReaderStream;

const API: &str = "https://commons.wikimedia.org/w/api.php";
const AGENT: &str = concat!(
    "CaptureOneCommons/",
    env!("CARGO_PKG_VERSION"),
    " (https://github.com/vitaly-zdanevich/capture-one-plugin-uploader-wikimedia-commons)"
);

/// No Debug/Serialize implementation so errors cannot inadvertently print credentials.
#[derive(Deserialize)]
pub struct Login {
    pub username: String,
    pub password: String,
    pub bot: bool,
    pub code: String,
    pub remember: bool,
}

/// A CSRF token is valid only in its originating client's cookie jar.
pub struct Auth {
    pub account: String,
    token: String,
}

#[derive(Deserialize)]
pub struct Submission {
    pub own: bool,
    pub page: Page,
}

#[derive(Serialize)]
pub struct Outcome {
    pub url: String,
    pub duplicate: bool,
}

/// The only outbound destination is Commons. Disallow redirects on credential posts.
pub fn client() -> Result<Client> {
    Ok(Client::builder()
        .cookie_store(true)
        .redirect(reqwest::redirect::Policy::none())
        .https_only(true)
        .user_agent(AGENT)
        .connect_timeout(Duration::from_secs(12))
        .timeout(Duration::from_secs(30))
        .build()?)
}

/// Keep the transport replaceable so tests can inspect requests without network access.
pub trait Transport {
    async fn send(&self, request: RequestBuilder) -> Result<Value>;
}

#[derive(Debug, thiserror::Error)]
#[error("Temporary Commons failure. Please retry later.")]
struct Temporary(u64);

#[derive(Debug, thiserror::Error)]
#[error("The saved upload expired. Please retry.")]
struct Expired;

impl Transport for Client {
    async fn send(&self, request: RequestBuilder) -> Result<Value> {
        let response = request.send().await.map_err(|_| Temporary(0))?;
        if response.status().is_server_error() || matches!(response.status().as_u16(), 408 | 429) {
            let delay = response
                .headers()
                .get("retry-after")
                .and_then(|v| v.to_str().ok())
                .and_then(|s| s.parse().ok())
                .unwrap_or(5);
            ensure!(delay <= 120, "Please wait {delay} seconds before retrying.");
            return Err(Temporary(delay).into());
        }
        ensure!(
            response.status().is_success(),
            "Commons returned HTTP {}.",
            response.status()
        );
        let data: Value = response.json().await.map_err(|_| Temporary(0))?;
        if let Some(err) = data.get("error") {
            match err["code"].as_str() {
                Some("maxlag" | "ratelimited" | "readonly") => return Err(Temporary(10).into()),
                Some(
                    "missingresult"
                    | "stashedfilenotfound"
                    | "stashnosuchfilekey"
                    | "invalid-file-key"
                    | "invalid-session-key"
                    | "filekey-missing"
                    | "missing-file-key"
                    | "badfilekey",
                ) => return Err(Expired.into()),
                _ => (),
            }
            bail!("Commons: {}", err["info"].as_str().unwrap_or("API error"));
        }
        Ok(data)
    }
}

/// The transport and request builders share one client, including its session cookies.
pub struct Commons<'a, T> {
    pub http: &'a Client,
    pub transport: &'a T,
}

impl<'a> Commons<'a, Client> {
    pub fn new(http: &'a Client) -> Self {
        Self {
            http,
            transport: http,
        }
    }
}

impl<T: Transport> Commons<'_, T> {
    async fn query(&self, parameters: &[(&str, &str)]) -> Result<Value> {
        let request = self
            .http
            .get(API)
            .query(&[
                ("action", "query"),
                ("format", "json"),
                ("formatversion", "2"),
            ])
            .query(parameters);
        let response = self.transport.send(request).await?;
        response
            .get("query")
            .cloned()
            .context("Incomplete query response from Commons.")
    }

    /// Namespace 14 excludes similarly named files and other pages.
    pub async fn categories(&self, raw: &str) -> Result<Vec<String>> {
        let name = category(raw);
        if name.is_empty() {
            return Ok(vec![]);
        }
        let result = self
            .query(&[
                ("list", "prefixsearch"),
                ("psnamespace", "14"),
                ("pslimit", "10"),
                ("pssearch", &format!("Category:{name}")),
            ])
            .await?;
        let hits = result["prefixsearch"]
            .as_array()
            .context("Could not read category suggestions.")?;
        Ok(hits
            .iter()
            .filter_map(|hit| {
                hit["title"]
                    .as_str()?
                    .strip_prefix("Category:")
                    .map(str::to_string)
            })
            .collect())
    }

    /// Fail closed on an incomplete response rather than transferring an unchecked export.
    pub async fn duplicate(&self, photo: &Photo) -> Result<Option<Outcome>> {
        let result = self
            .query(&[
                ("list", "allimages"),
                ("aisha1", &photo.sha1),
                ("ailimit", "1"),
            ])
            .await?;
        let images = result["allimages"]
            .as_array()
            .context("Could not check for duplicates.")?;
        images
            .first()
            .map(|image| {
                let name = image["name"]
                    .as_str()
                    .context("Missing matched filename.")?;
                Ok(outcome(name, true))
            })
            .transpose()
    }

    /// Use clientlogin for regular accounts and action=login for scoped Bot Passwords.
    pub async fn login(&self, input: &Login) -> Result<Auth> {
        let user = input.username.trim();
        ensure!(
            !user.is_empty() && !input.password.is_empty(),
            "Enter your username and password."
        );
        let query = self.query(&[("meta", "tokens"), ("type", "login")]).await?;
        let token = query["tokens"]["logintoken"]
            .as_str()
            .context("No login token from Commons.")?;
        if input.bot {
            ensure!(
                user.rsplit_once('@')
                    .is_some_and(|(name, app)| !name.is_empty() && !app.is_empty()),
                "Use the full Bot Password username (Name@App)."
            );
            let response = self
                .transport
                .send(self.http.post(API).form(&[
                    ("action", "login"),
                    ("format", "json"),
                    ("lgname", user),
                    ("lgpassword", &input.password),
                    ("lgtoken", token),
                ]))
                .await?;
            ensure!(
                response["login"]["result"] == "Success",
                "Check your Bot Password and full username (Name@App)."
            );
        } else {
            let mut response = self
                .transport
                .send(self.http.post(API).form(&[
                    ("action", "clientlogin"),
                    ("format", "json"),
                    ("username", user),
                    ("password", &input.password),
                    ("logintoken", token),
                    ("loginreturnurl", "https://commons.wikimedia.org/"),
                ]))
                .await?;
            if response["clientlogin"]["status"] == "UI"
                && response["clientlogin"]["requests"]
                    .as_array()
                    .is_some_and(|requests| {
                        requests
                            .iter()
                            .any(|r| r["fields"].get("OATHToken").is_some())
                    })
            {
                ensure!(
                    !input.code.is_empty(),
                    "Enter your one-time authenticator code and sign in again."
                );
                response = self
                    .transport
                    .send(self.http.post(API).form(&[
                        ("action", "clientlogin"),
                        ("format", "json"),
                        ("logincontinue", "1"),
                        ("logintoken", token),
                        ("OATHToken", &input.code),
                    ]))
                    .await?;
            }
            match response["clientlogin"]["status"].as_str() {
                Some("PASS") => (),
                Some("UI" | "REDIRECT" | "RESTART") => bail!(
                    "Commons requires another browser challenge. Try a Bot Password for this account."
                ),
                _ => bail!("Sign-in failed. Check your username, password and authenticator code."),
            }
        }
        let query = self
            .query(&[
                ("meta", "tokens|userinfo"),
                ("type", "csrf"),
                ("assert", "user"),
            ])
            .await?;
        let token = query["tokens"]["csrftoken"]
            .as_str()
            .filter(|s| !s.is_empty() && *s != "+\\")
            .context("Could not confirm sign-in.")?;
        let account = query["userinfo"]["name"]
            .as_str()
            .context("Could not verify the account name.")?;
        Ok(Auth {
            account: account.to_owned(),
            token: token.to_owned(),
        })
    }

    /// Retry transient failures only. Reconcile an ambiguous final response by
    /// hash before sending more bytes, including after a process restart.
    pub async fn publish(
        &self,
        photo: &Photo,
        input: &Submission,
        auth: &Auth,
        path: &Path,
    ) -> Result<Outcome> {
        let rename = &input.page.rename;
        let name = rename.apply(
            rename.compile()?.as_ref(),
            &input.page.title,
            photo.extension,
        )?;
        ensure!(input.own, "Confirm that this photo is your own work.");
        let text = input.page.wikitext(&auth.account)?;
        for attempt in 0..=3 {
            let result = self.transfer(photo, &name, &text, auth, path).await;
            match result {
                Err(ref e) if attempt < 3 && e.is::<Temporary>() => {
                    let wait = e.downcast_ref::<Temporary>().unwrap().0.max(2 << attempt);
                    tokio::time::sleep(Duration::from_secs(wait)).await;
                }
                Ok(outcome) => {
                    let _ = store::remove(path);
                    return Ok(outcome);
                }
                Err(e) if e.is::<Expired>() && attempt < 3 => {
                    store::remove(path)?;
                }
                other => return other,
            }
        }
        unreachable!()
    }

    /// Send at most one 4 MiB slice at a time, streaming from the verified file.
    async fn transfer(
        &self,
        photo: &Photo,
        name: &str,
        text: &str,
        auth: &Auth,
        path: &Path,
    ) -> Result<Outcome> {
        let file = photo.open().await?;
        if let Some(found) = self.duplicate(photo).await? {
            return Ok(found);
        }
        let mut offset = 0;
        let mut key = String::new();
        if let Some(saved) = store::load::<Stash>(path).filter(|s| s.account == auth.account) {
            let status = self
                .upload(
                    auth,
                    Form::new()
                        .text("checkstatus", "1")
                        .text("filekey", saved.key.clone()),
                )
                .await;
            match status {
                Err(e) if e.is::<Expired>() => store::remove(path)?,
                Err(e) => return Err(e),
                Ok(data) => {
                    offset = match data["result"].as_str() {
                        Some("Success") => photo.bytes,
                        Some("Continue") => data["offset"]
                            .as_u64()
                            .context("Cannot verify the saved upload offset.")?,
                        _ => bail!("Could not verify the saved upload."),
                    };
                    ensure!(offset <= photo.bytes, "Invalid upload offset from Commons.");
                    key = saved.key;
                }
            }
        }
        while offset < photo.bytes {
            let length = (photo.bytes - offset).min(4 * 1024 * 1024);
            let mut reader = file.try_clone().await?;
            reader.seek(std::io::SeekFrom::Start(offset)).await?;
            let stream = reqwest::Body::wrap_stream(ReaderStream::new(reader.take(length)));
            let chunk = Part::stream_with_length(stream, length)
                .file_name("chunk.bin")
                .mime_str("application/octet-stream")?;
            let mut form = Form::new()
                .text("stash", "1")
                .text("filename", name.to_owned())
                .text("filesize", photo.bytes.to_string())
                .text("offset", offset.to_string())
                .part("chunk", chunk);
            if !key.is_empty() {
                form = form.text("filekey", key.clone())
            }
            let response = self.upload(auth, form).await?;
            if response["result"] == "Warning" {
                return upload_result(&response);
            }
            ensure!(
                response["result"] == "Continue" || response["result"] == "Success",
                "Unexpected chunk response."
            );
            let next = response["offset"].as_u64().unwrap_or(photo.bytes);
            ensure!(
                next == offset + length,
                "Commons acknowledged an unexpected chunk size."
            );
            offset = next;
            if let Some(k) = response["filekey"].as_str() {
                key = k.to_owned()
            }
            ensure!(!key.is_empty(), "Commons did not return a file key.");
            store::save(
                path,
                &Stash {
                    account: auth.account.clone(),
                    key: key.clone(),
                    offset,
                },
            )?;
        }
        let final_form = Form::new()
            .text("filekey", key)
            .text("filename", name.to_owned())
            .text("text", text.to_owned())
            .text("comment", "Uploaded from Capture One");
        upload_result(&self.upload(auth, final_form).await?)
    }

    async fn upload(&self, auth: &Auth, form: Form) -> Result<Value> {
        let form = form
            .text("action", "upload")
            .text("format", "json")
            .text("formatversion", "2")
            .text("assert", "user")
            .text("assertuser", auth.account.clone())
            .text("token", auth.token.clone());
        let response = self
            .transport
            .send(
                self.http
                    .post(API)
                    .timeout(Duration::from_secs(180))
                    .multipart(form),
            )
            .await?;
        response
            .get("upload")
            .cloned()
            .context("Incomplete upload response.")
    }
}
/// Build a trusted Commons link from a server-returned filename.
fn outcome(name: &str, duplicate: bool) -> Outcome {
    let title = utf8_percent_encode(name, NON_ALPHANUMERIC);
    Outcome {
        url: format!("https://commons.wikimedia.org/wiki/File:{title}"),
        duplicate,
    }
}

fn upload_result(upload: &Value) -> Result<Outcome> {
    let warnings = &upload["warnings"];
    if let Some(name) = warnings["duplicate"][0].as_str() {
        return Ok(outcome(name, true));
    }
    if warnings.get("exists").is_some() {
        bail!("Filename already taken. Change the title or prefix.")
    }
    if let Some(map) = warnings.as_object().filter(|m| !m.is_empty()) {
        bail!(
            "Commons stopped this upload: {}.",
            map.keys().cloned().collect::<Vec<_>>().join(", ")
        );
    }
    ensure!(
        upload["result"] == "Success",
        "Upload not confirmed. Check Commons before retrying."
    );
    Ok(outcome(
        upload["filename"]
            .as_str()
            .context("Missing uploaded filename.")?,
        false,
    ))
}

#[cfg(test)]
#[path = "api_tests.rs"]
mod tests;
