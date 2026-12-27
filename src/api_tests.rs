//! In-memory HTTP fixtures inspect actual encoded login, stash, and publish requests.
use super::*;
use serde_json::json;
use std::{collections::VecDeque, fs, sync::Mutex};
use tempfile::tempdir;

/// Capture multipart streams by consuming the same reqwest body as a remote server.
struct Mock {
    replies: Mutex<VecDeque<Result<Value>>>,
    calls: Mutex<Vec<String>>,
}

impl Mock {
    fn new(replies: impl IntoIterator<Item = Result<Value>>) -> Self {
        Self {
            replies: Mutex::new(replies.into_iter().collect()),
            calls: Mutex::default(),
        }
    }
}

impl Transport for Mock {
    async fn send(&self, request: RequestBuilder) -> Result<Value> {
        let mut request = request.build()?;
        let bytes = match request.body_mut().take() {
            Some(body) => {
                axum::body::to_bytes(axum::body::Body::new(body), 6 * 1024 * 1024).await?
            }
            None => Default::default(),
        };
        let line = format!("{} {}", request.url(), String::from_utf8_lossy(&bytes));
        self.calls.lock().unwrap().push(line);
        self.replies
            .lock()
            .unwrap()
            .pop_front()
            .expect("unexpected HTTP request")
    }
}

fn input() -> Submission {
    Submission {
        own: true,
        page: crate::tests::sample_page(),
    }
}
fn auth() -> Auth {
    Auth {
        account: "Editor".into(),
        token: "test-csrf".into(),
    }
}
fn empty() -> Result<Value> {
    Ok(json!({"query":{"allimages":[]}}))
}
fn found() -> Result<Value> {
    Ok(json!({"query":{"allimages":[{"name":"Existing image.jpg"}]}}))
}
fn success() -> Result<Value> {
    Ok(json!({"upload":{"result":"Success","filename":"Batumi promenade.jpg"}}))
}
fn export(dir: &Path, data: &[u8]) -> Photo {
    let path = dir.join("City.jpg");
    fs::write(&path, [b"\xff\xd8\xff".as_slice(), data].concat()).unwrap();
    Photo::read(path).unwrap()
}

#[tokio::test]
async fn original_png_and_tiff_bytes_and_suffixes_reach_commons() {
    let dir = tempdir().unwrap();
    for (ext, bytes) in [
        ("png", crate::tests::png_fixture()),
        ("tif", crate::tests::tiff_fixture("N", true)),
        ("tiff", crate::tests::tiff_fixture("S", false)),
    ] {
        let path = dir.path().join(format!("city.{ext}"));
        fs::write(&path, &bytes).unwrap();
        let photo = Photo::read(path).unwrap();
        let name = format!("Batumi promenade.{ext}");
        let http = client().unwrap();
        let transport = Mock::new([
            empty(),
            Ok(json!({"upload":{"result":"Success","filekey":"abc"}})),
            Ok(json!({"upload":{"result":"Success","filename":name}})),
        ]);
        let api = Commons {
            http: &http,
            transport: &transport,
        };
        let mut item = input();
        item.page.title.push_str(".JPG");
        api.publish(&photo, &item, &auth(), &dir.path().join("stash"))
            .await
            .unwrap();
        let calls = transport.calls.lock().unwrap();
        assert!(calls[1].contains(String::from_utf8_lossy(&bytes).as_ref()));
        assert!(calls[1].contains(&name) && calls[2].contains(&name));
    }
}

#[tokio::test]
async fn no_upload_for_generic_unconfirmed_or_duplicate_images() {
    let dir = tempdir().unwrap();
    let file = export(dir.path(), b"test-image");
    let path = dir.path().join("stash");
    let http = client().unwrap();
    let transport = Mock::new([found()]);
    let api = Commons {
        http: &http,
        transport: &transport,
    };
    let mut item = input();
    item.page.title = "IMG_1234".into();
    assert!(api.publish(&file, &item, &auth(), &path).await.is_err());
    item.page.rename.prefix = "Batumi ".into();
    item.own = false;
    assert!(api.publish(&file, &item, &auth(), &path).await.is_err());
    item.own = true;
    let result = api.publish(&file, &item, &auth(), &path).await.unwrap();
    assert!(result.duplicate && result.url.ends_with("File:Existing%20image%2Ejpg"));
    let calls = transport.calls.lock().unwrap();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].contains(&format!("aisha1={}", file.sha1)));
}

#[tokio::test]
async fn regular_account_otp_bot_password_and_category_search() {
    for bot in [false, true] {
        let mut replies = vec![Ok(json!({"query":{"tokens":{"logintoken":"secret"}}}))];
        if bot {
            replies.push(Ok(json!({"login":{"result":"Success"}})));
        } else {
            replies.extend([
                Ok(json!({"clientlogin":{"status":"UI","requests":[{"fields":{"OATHToken":{}}}]}})),
                Ok(json!({"clientlogin":{"status":"PASS"}})),
            ]);
        }
        replies.extend([
            Ok(json!({"query":{"tokens":{"csrftoken":"csrf"},"userinfo":{"name":"Editor"}}})),
            Ok(json!({"query":{"prefixsearch":[{"title":"Category:Batumi"},{"title":"File:ignored"}]}})),
        ]);
        let http = client().unwrap();
        let transport = Mock::new(replies);
        let api = Commons {
            http: &http,
            transport: &transport,
        };
        let login = Login {
            username: if bot { "Editor@App" } else { "Editor" }.into(),
            password: "demo".into(),
            code: "123456".into(),
            remember: false,
            bot,
        };
        assert_eq!(api.login(&login).await.unwrap().account, "Editor");
        assert_eq!(api.categories("Bat").await.unwrap(), ["Batumi"]);
        let calls = transport.calls.lock().unwrap();
        assert!(calls.last().unwrap().contains("psnamespace=14"));
        if bot {
            assert!(calls[1].contains("lgname=Editor%40App"))
        } else {
            assert!(
                calls[1].contains("action=clientlogin") && calls[2].contains("OATHToken=123456")
            )
        }
    }
}

#[tokio::test(start_paused = true)]
async fn resumes_at_confirmed_offset_after_transient_error() {
    let dir = tempdir().unwrap();
    let file = export(dir.path(), b"photo-payload");
    let path = dir.path().join("stash");
    store::save(
        &path,
        &Stash {
            account: "Editor".into(),
            key: "prior".into(),
            offset: 3,
        },
    )
    .unwrap();
    let http = client().unwrap();
    let transport = Mock::new([
        Err(Temporary(0).into()),
        empty(),
        Ok(json!({"upload":{"result":"Continue","offset":9}})),
        Ok(json!({"upload":{"result":"Success","filekey":"newkey"}})),
        success(),
    ]);
    let api = Commons {
        http: &http,
        transport: &transport,
    };
    let outcome = api.publish(&file, &input(), &auth(), &path).await.unwrap();
    assert!(!outcome.duplicate && !path.exists());
    let calls = transport.calls.lock().unwrap();
    assert!(calls[2].contains("checkstatus") && calls[2].contains("prior"));
    assert!(calls[3].contains("payload") && !calls[3].contains("photo-payload"));
    assert!(calls[4].contains("newkey") && calls[4].contains("{{self|cc-by-4.0}}"));
    assert!(!calls[4].contains("ignorewarnings"));
}

#[tokio::test(start_paused = true)]
async fn handles_lost_publish_response_and_bounds_retries() {
    let dir = tempdir().unwrap();
    let file = export(dir.path(), b"image");
    let path = dir.path().join("stash");
    let http = client().unwrap();
    let transport = Mock::new([
        empty(),
        Ok(json!({"upload":{"result":"Success","filekey":"abc"}})),
        Err(Temporary(0).into()),
        found(),
    ]);
    let api = Commons {
        http: &http,
        transport: &transport,
    };
    assert!(
        api.publish(&file, &input(), &auth(), &path)
            .await
            .unwrap()
            .duplicate
    );
    assert_eq!(transport.calls.lock().unwrap().len(), 4);
    let transport = Mock::new((0..4).map(|_| Err(Temporary(0).into())));
    let api = Commons {
        http: &http,
        transport: &transport,
    };
    assert!(api.publish(&file, &input(), &auth(), &path).await.is_err());
    assert_eq!(transport.calls.lock().unwrap().len(), 4);
}

#[tokio::test]
async fn multi_chunk_and_expired_upload_restart() {
    let dir = tempdir().unwrap();
    let file = export(dir.path(), &vec![b'x'; 4 * 1024 * 1024]);
    let path = dir.path().join("stash");
    store::save(
        &path,
        &Stash {
            account: "Editor".into(),
            key: "stale".into(),
            offset: 10,
        },
    )
    .unwrap();
    let http = client().unwrap();
    let transport = Mock::new([
        empty(),
        Err(Expired.into()),
        Ok(json!({"upload":{"result":"Continue","filekey":"first","offset":4194304}})),
        Ok(json!({"upload":{"result":"Success","filekey":"last"}})),
        success(),
    ]);
    let api = Commons {
        http: &http,
        transport: &transport,
    };
    api.publish(&file, &input(), &auth(), &path).await.unwrap();
    let calls = transport.calls.lock().unwrap();
    assert!(calls[3].contains("first") && calls[3].contains("4194304"));
    assert!(calls[4].contains("last"));
}

#[test]
fn does_not_override_warnings_or_claim_success_without_confirmation() {
    assert!(upload_result(&json!({"warnings":{"exists":"taken.jpg"}})).is_err());
    assert!(
        upload_result(&json!({"result":"Warning","warnings":{"duplicate":["known.jpg"]}}))
            .unwrap()
            .duplicate
    );
    assert!(upload_result(&json!({"result":"Success"})).is_err());
}
