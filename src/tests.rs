//! Metadata, filesystem and local HTTP boundary tests. Fixtures contain no user data.
use super::*;
use axum::{body::to_bytes, http::Request as HttpRequest};
use exif::{Field, In, Tag, Value as ExifValue, experimental::Writer};
use page::{Page, filename};
use std::{
    fs,
    io::{Cursor, Seek},
};
use tempfile::tempdir;
use tower::ServiceExt;

pub fn sample_page() -> Page {
    serde_json::from_value(json!({
        "rename":{"prefix":"","pattern":"","replacement":""},
        "title":"Batumi promenade","description":"Black Sea, sunset","date":"2026-01-08",
        "author":"","license":"cc-by-4.0","categories":["Batumi","category:Batumi","Black_Sea"],
        "location":{"lat":41.62,"lon":41.6}
    }))
    .unwrap()
}

#[test]
fn naming_matches_the_pwa_and_checks_the_final_stem() {
    for name in [
        "IMG_0001",
        "iMg_AAAA.jpeg",
        "_DSC1234",
        "DSCF0034.JPG",
        "PXL_20230101_123456789",
        "P1010001",
        "20230101_123456",
        "12345678",
        "Screenshot 2023-01-01",
        "05998DD7-852F-40BF-BCE9-EB6BB9AD7D1B",
        "./foo",
        "foo#bar",
        " .jpg",
        " .TiF",
        "123.png",
    ] {
        assert!(filename("", name, Extension::Jpg).is_err(), "{name}");
    }
    assert!(filename("IMG_", "mountain", Extension::Png).is_err());
    assert_eq!(
        filename("Batumi ", "IMG_0001.JPEG", Extension::Jpg).unwrap(),
        "Batumi IMG_0001.jpg"
    );
    assert_eq!(
        filename("", "სანაპირო", Extension::Jpg).unwrap(),
        "სანაპირო.jpg"
    );
    assert_eq!(
        filename("", "City.2026.JPG", Extension::Tiff).unwrap(),
        "City.2026.tiff"
    );
    assert!(filename("", &"a".repeat(236), Extension::Tiff).is_err());
    assert!(filename("", &"a".repeat(236), Extension::Tif).is_ok());
}

#[tokio::test]
async fn regex_preview_and_publication_match() {
    let dir = tempdir().unwrap();
    let paths = ["one.jpg", "two.PnG", "three.TIF"].map(|name| dir.path().join(name));
    fs::write(&paths[0], fixture("N")).unwrap();
    fs::write(&paths[1], png_fixture()).unwrap();
    fs::write(&paths[2], tiff_fixture("N", true)).unwrap();
    let state = Arc::new(Session::load(paths.into_iter(), dir.path().into()).unwrap());
    let rule = Rename {
        pattern: "^IMG_(\\d+)$".into(),
        replacement: "Batumi_$1".into(),
        prefix: String::new(),
    };
    let result = names(
        State(state.clone()),
        Json(Batch {
            rename: rule,
            titles: vec![
                (2, "IMG_0003.TIF".into()),
                (0, "IMG_0001".into()),
                (1, "IMG_0002".into()),
            ],
        }),
    )
    .await
    .unwrap();
    assert_eq!(result.0[0]["name"], "Batumi_0003.tif");
    assert_eq!(result.0[1]["name"], "Batumi_0001.jpg");
    assert_eq!(result.0[2]["name"], "Batumi_0002.png");
    let unknown = names(
        State(state),
        Json(Batch {
            rename: Rename::default(),
            titles: vec![(3, "Unknown".into())],
        }),
    )
    .await
    .unwrap_err();
    assert_eq!(unknown.0, StatusCode::NOT_FOUND);
    assert!(
        Rename {
            pattern: "[".into(),
            ..Default::default()
        }
        .compile()
        .is_err()
    );
}

#[test]
fn wikitext_uses_own_work_correct_location_and_plain_metadata() {
    let mut page = sample_page();
    let text = page.wikitext("Editor").unwrap();
    for expected in [
        "{{Information",
        "|source={{own}}",
        "|author=[[User:Editor|Editor]]",
        "{{self|cc-by-4.0}}",
        "{{Location|41.620000|41.600000}}",
        "[[Category:Black Sea]]",
    ] {
        assert!(text.contains(expected), "{text}");
    }
    assert_eq!(text.matches("[[Category:Batumi]]").count(), 1);
    page.author = "T. Photographer".into();
    page.description = "A | B }} [[Category:Wrong]]".into();
    page.license = page::License::Zero;
    page.location = None;
    let text = page.wikitext("Editor").unwrap();
    assert!(text.contains("|author=T. Photographer"));
    assert!(text.contains("{{self|cc-zero}}"));
    assert!(!text.contains("{{Location") && !text.contains("[[Category:Wrong]]"));
    page.categories.push("Bad|name".into());
    assert!(page.wikitext("Editor").is_err());
    page.categories.clear();
    page.date = "2026-02-29".into();
    assert!(page.wikitext("Editor").is_err());
    page.date.clear();
    page.location = Some(photo::Location {
        lat: 90.01,
        lon: 0.,
    });
    assert!(page.wikitext("Editor").is_err());
}

/// Reuse the same TIFF directory in JPEG APP1 and PNG eXIf fixtures.
pub fn tiff_fixture(hemisphere: &str, little_endian: bool) -> Vec<u8> {
    let ascii = |s: &str| ExifValue::Ascii(vec![s.as_bytes().to_vec()]);
    let dms = |d, m, s| ExifValue::Rational(vec![(d, 1).into(), (m, 1).into(), (s, 1).into()]);
    let fields = [
        (Tag::ImageWidth, ExifValue::Long(vec![2])),
        (Tag::ImageLength, ExifValue::Long(vec![1])),
        (Tag::BitsPerSample, ExifValue::Short(vec![8, 8, 8])),
        (Tag::PhotometricInterpretation, ExifValue::Short(vec![2])),
        (Tag::SamplesPerPixel, ExifValue::Short(vec![3])),
        (Tag::RowsPerStrip, ExifValue::Long(vec![1])),
        (Tag::ImageDescription, ascii("Test image")),
        (Tag::GPSLatitudeRef, ascii(hemisphere)),
        (Tag::GPSLatitude, dms(41, 30, 0)),
        (Tag::GPSLongitudeRef, ascii("W")),
        (Tag::GPSLongitude, dms(1, 15, 0)),
        (Tag::Artist, ascii("Test Artist")),
        (Tag::DateTimeOriginal, ascii("2025:03:02 11:12:13")),
    ]
    .map(|(tag, value)| Field {
        tag,
        ifd_num: In::PRIMARY,
        value,
    });
    let mut writer = Writer::new();
    for field in &fields {
        writer.push_field(field)
    }
    let mut data = Cursor::new(Vec::new());
    writer.set_strips(&[&[10, 20, 30, 40, 50, 60]], In::PRIMARY);
    writer.write(&mut data, little_endian).unwrap();
    data.into_inner()
}

pub fn png_fixture() -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut info = png::Info::with_size(1, 1);
    info.exif_metadata = Some(tiff_fixture("N", false).into());
    png::Encoder::with_info(&mut bytes, info)
        .unwrap()
        .write_header()
        .unwrap()
        .write_image_data(&[42])
        .unwrap();
    bytes
}

fn fixture(hemisphere: &str) -> Vec<u8> {
    let bytes = tiff_fixture(hemisphere, true);
    let len = (bytes.len() as u16 + 8).to_be_bytes();
    [
        b"\xff\xd8\xff\xe1".as_slice(),
        &len,
        b"Exif\0\0",
        &bytes,
        b"\xff\xd9",
    ]
    .concat()
}

#[tokio::test]
async fn png_and_tiff_read_exif_and_preview_without_changing_the_export() {
    let dir = tempdir().unwrap();
    for (name, bytes) in [
        ("coast.PNG", png_fixture()),
        ("city.tif", tiff_fixture("N", false)),
        ("city.TiFf", tiff_fixture("N", true)),
    ] {
        let path = dir.path().join(name);
        fs::write(&path, &bytes).unwrap();
        let state = Arc::new(Session::load([path.clone()].into_iter(), dir.path().into()).unwrap());
        let p = &state.photos[0];
        assert_eq!(
            p.location,
            Some(photo::Location {
                lat: 41.5,
                lon: -1.25
            }),
            "{name}"
        );
        assert_eq!(p.date.as_deref(), Some("2025-03-02"));
        assert_eq!(p.author.as_deref(), Some("Test Artist"));
        assert_eq!(p.description.as_deref(), Some("Test image"));
        let response = preview(State(state), Path(0)).await.unwrap();
        assert_eq!(response.headers()["content-type"], "image/png");
        let preview = to_bytes(response.into_body(), 4096).await.unwrap();
        if name.ends_with(".PNG") {
            assert_eq!(preview, bytes);
        } else {
            let mut decoder = png::Decoder::new(Cursor::new(preview)).read_info().unwrap();
            let mut pixels = [0; 6];
            decoder.next_frame(&mut pixels).unwrap();
            assert_eq!(pixels, [10, 20, 30, 40, 50, 60]);
        }
        assert_eq!(fs::read(path).unwrap(), bytes);
    }
}

#[test]
fn preview_handles_grayscale_tiff_transparency() {
    for (alpha_type, expected) in [(1, 128), (2, 64)] {
        let fields = [
            (Tag::ImageWidth, vec![2]),
            (Tag::ImageLength, vec![1]),
            (Tag::BitsPerSample, vec![8, 8]),
            (Tag::PhotometricInterpretation, vec![1]),
            (Tag::SamplesPerPixel, vec![2]),
            (Tag::RowsPerStrip, vec![1]),
            (Tag(exif::Context::Tiff, 338), vec![alpha_type]),
        ]
        .map(|(tag, values)| Field {
            tag,
            ifd_num: In::PRIMARY,
            value: ExifValue::Short(values),
        });
        let mut writer = Writer::new();
        for field in &fields {
            writer.push_field(field);
        }
        writer.set_strips(&[&[64, 128, 0, 0]], In::PRIMARY);
        let mut file = tempfile::tempfile().unwrap();
        writer.write(&mut file, true).unwrap();
        file.rewind().unwrap();
        let bytes = photo::tiff_preview(file).unwrap();
        let mut reader = png::Decoder::new(Cursor::new(bytes)).read_info().unwrap();
        let mut preview = [0; 4];
        assert_eq!(reader.info().color_type, png::ColorType::GrayscaleAlpha);
        reader.next_frame(&mut preview).unwrap();
        assert_eq!(preview, [expected, 128, 0, 0]);
    }
}

#[test]
fn preview_samples_compressed_16_bit_tiff_strips_and_applies_orientation() {
    use tiff::encoder::{Compression, TiffEncoder, colortype::RGB16};
    for compression in [Compression::Lzw, Compression::Deflate(Default::default())] {
        let mut file = tempfile::tempfile().unwrap();
        let mut encoder = TiffEncoder::new(&mut file)
            .unwrap()
            .with_compression(compression);
        let mut image = encoder.new_image::<RGB16>(1025, 3).unwrap();
        image.rows_per_strip(2).unwrap();
        image
            .encoder()
            .write_tag(tiff::tags::Tag::Orientation, 6u16)
            .unwrap();
        let mut pixels = vec![0u16; 1025 * 3 * 3];
        pixels[..3].copy_from_slice(&[0xff00, 0x8000, 0x1234]);
        pixels[1025 * 2 * 3] = 0x4200;
        image.write_data(&pixels).unwrap();
        file.rewind().unwrap();
        let bytes = photo::tiff_preview(file).unwrap();
        let mut reader = png::Decoder::new(Cursor::new(bytes)).read_info().unwrap();
        assert_eq!(reader.info().size(), (2, 513));
        let mut preview = vec![0; 2 * 513 * 3];
        reader.next_frame(&mut preview).unwrap();
        assert_eq!(&preview[..6], &[0x42, 0, 0, 0xff, 0x80, 0x12]);
    }
}

#[test]
fn rejects_mismatched_extensions_and_renamed_raw_files() {
    let dir = tempdir().unwrap();
    for (name, bytes) in [
        ("image.png", fixture("S")),
        ("truncated.png", b"\x89PNG\r\n\x1a\n".to_vec()),
        ("image.jpeg", png_fixture()),
        ("image.tiff", png_fixture()),
        ("image.tif", b"II*\0".to_vec()),
        ("image.dng", tiff_fixture("S", true)),
        ("image.psd", fixture("N")),
    ] {
        let path = dir.path().join(name);
        fs::write(&path, bytes).unwrap();
        assert!(Photo::read(path).is_err(), "{name}");
    }
    let path = dir.path().join("raw.tif");
    let mut data = Cursor::new(Vec::new());
    let mut encoder = tiff::encoder::TiffEncoder::new(&mut data).unwrap();
    let mut image = encoder
        .new_image::<tiff::encoder::colortype::Gray8>(1, 1)
        .unwrap();
    image
        .encoder()
        .write_tag(tiff::tags::Tag::Unknown(50706), &[1u8, 4, 0, 0][..])
        .unwrap();
    image.write_data(&[0]).unwrap();
    fs::write(&path, data.into_inner()).unwrap();
    assert!(Photo::read(path).is_err());
}

#[test]
fn reads_exif_without_guessing_a_hemisphere() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("city.JPEG");
    fs::write(&path, fixture("S")).unwrap();
    let p = Photo::read(path.clone()).unwrap();
    assert_eq!(
        p.location,
        Some(photo::Location {
            lat: -41.5,
            lon: -1.25
        })
    );
    assert_eq!(p.date.as_deref(), Some("2025-03-02"));
    assert_eq!(p.author.as_deref(), Some("Test Artist"));
    fs::write(&path, fixture("?")).unwrap();
    assert!(Photo::read(path.clone()).unwrap().location.is_none());
    fs::write(&path, "not a JPEG").unwrap();
    assert!(Photo::read(path).is_err());
}

#[tokio::test]
async fn restores_drafts_and_history_but_rejects_changed_bytes() {
    let dir = tempdir().unwrap();
    let root = dir.path().to_owned();
    let path = root.join("city.jpg");
    fs::write(&path, fixture("N")).unwrap();
    let s = Arc::new(Session::load([path.clone()].into_iter(), root.clone()).unwrap());
    draft(State(s.clone()), Path(0), Json(sample_page()))
        .await
        .unwrap();
    s.remember(&["Birds".into(), "Batumi".into(), "birds".into()])
        .unwrap();
    let restored = Session::load(std::iter::empty(), root.clone()).unwrap();
    assert_eq!(restored.recent(), ["birds", "Batumi"]);
    let data = list(State(Arc::new(restored))).await.0;
    assert_eq!(data["drafts"][0]["title"], "Batumi promenade");
    assert!(!data.to_string().contains("password"));
    assert!(!data.to_string().contains(root.to_str().unwrap()));
    fs::write(path, fixture("S")).unwrap();
    assert!(s.photos[0].open().await.is_err());
    let changed = Session::load(std::iter::empty(), root.clone()).unwrap();
    assert!(changed.photos.is_empty());
    assert!(changed.skipped[0].contains("changed"));
    discard(State(s), Path(0)).await.unwrap();
    assert!(store::pending(&root).is_empty());
}

#[tokio::test]
async fn local_api_requires_its_own_host_and_session() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("a.jpg");
    let bytes = fixture("N");
    fs::write(&path, &bytes).unwrap();
    let state = Arc::new(Session::load([path].into_iter(), dir.path().into()).unwrap());
    let app = router(state, "127.0.0.1:99".into(), "test".into());
    for (host, key, path, code) in [
        ("attacker.example", "test", "/", 403),
        ("127.0.0.1:99", "", "/api/photos", 403),
        ("127.0.0.1:99", "test", "/api/preview/9", 404),
        ("127.0.0.1:99", "test", "/api/photos", 200),
        ("127.0.0.1:99", "test", "/api/preview/0", 200),
        ("127.0.0.1:99", "test", "/", 200),
    ] {
        let request = HttpRequest::builder()
            .uri(path)
            .header("host", host)
            .header("x-session", key)
            .body(Body::empty())
            .unwrap();
        let response = app.clone().oneshot(request).await.unwrap();
        assert_eq!(response.status(), code);
        if path == "/api/preview/0" {
            assert_eq!(response.headers()["content-type"], "image/jpeg");
            assert_eq!(response.headers()["cache-control"], "no-store");
            assert_eq!(to_bytes(response.into_body(), 4096).await.unwrap(), bytes);
        }
    }
}

/// Local routes should work without the internet and without storing any credentials.
#[tokio::test]
async fn local_routes_save_only_known_fields_and_refuse_anonymous_publish() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("IMG_9900.jpg");
    fs::write(&path, fixture("S")).unwrap();
    let state = Arc::new(Session::load([path].into_iter(), dir.path().into()).unwrap());
    let app = router(state.clone(), "localhost".into(), "key".into());
    let call = |method, uri, data: Value| {
        let request = HttpRequest::builder()
            .method(method)
            .uri(uri)
            .header("host", "localhost")
            .header("x-session", "key")
            .header("content-type", "application/json")
            .body(Body::from(data.to_string()))
            .unwrap();
        app.clone().oneshot(request)
    };
    let mut value = serde_json::to_value(sample_page()).unwrap();
    value["password"] = json!("never-persist-this");
    value["path"] = json!("fake-path");
    let response = call("POST", "/api/draft/0", value.clone()).await.unwrap();
    assert_eq!(response.status(), 200);
    let disk = fs::read_to_string(state.path(&state.photos[0], "draft")).unwrap();
    assert!(!disk.contains("never-persist-this") && !disk.contains("fake-path"));
    let response = call("POST", "/api/publish/0", json!({"page":value,"own":true}))
        .await
        .unwrap();
    assert_eq!(response.status(), 401);
    let response = call(
        "POST",
        "/api/signin",
        json!({"username":"Editor","password":"","bot":false,"code":"","remember":false}),
    )
    .await
    .unwrap();
    assert_eq!(response.status(), 400);
    for path in [
        "/api/progress/0",
        "/api/categories?q=",
        "/app.js",
        "/map.js",
        "/style.css",
    ] {
        assert_eq!(call("GET", path, Value::Null).await.unwrap().status(), 200);
    }
    assert_eq!(
        call("DELETE", "/api/draft/0", Value::Null)
            .await
            .unwrap()
            .status(),
        200
    );
    assert_eq!(
        call("POST", "/api/forget", Value::Null)
            .await
            .unwrap()
            .status(),
        200
    );
    assert_eq!(
        call("POST", "/api/close", Value::Null)
            .await
            .unwrap()
            .status(),
        200
    );
}

#[test]
fn filters_identical_exports_and_missing_paths() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("one.jpg");
    let other = dir.path().join("two.jpg");
    fs::write(&path, fixture("S")).unwrap();
    fs::copy(&path, &other).unwrap();
    let state = Session::load(
        [path, other, dir.path().join("missing.jpg")].into_iter(),
        dir.path().into(),
    )
    .unwrap();
    assert_eq!(state.photos.len(), 1);
    assert_eq!(state.skipped.len(), 2);
}
