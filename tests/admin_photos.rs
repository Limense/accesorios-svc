//! Photo upload: the raw-body endpoint used by static/admin.js.

mod common;

use std::io::Cursor;

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use common::*;
use image::{DynamicImage, ImageFormat, RgbImage};

fn png(w: u32, h: u32) -> Vec<u8> {
    let img = DynamicImage::ImageRgb8(RgbImage::from_fn(w, h, |x, y| {
        image::Rgb([(x % 255) as u8, (y % 255) as u8, 40])
    }));
    let mut out = Cursor::new(Vec::new());
    img.write_to(&mut out, ImageFormat::Png).unwrap();
    out.into_inner()
}

async fn product_id(t: &TestApp, slug: &'static str) -> i64 {
    t.conn
        .call(move |c| {
            c.query_row("SELECT id FROM products WHERE slug = ?1", [slug], |r| {
                r.get(0)
            })
        })
        .await
        .unwrap()
}

async fn photo_of(t: &TestApp, id: i64) -> Option<String> {
    t.conn
        .call(move |c| {
            c.query_row("SELECT photo FROM products WHERE id = ?1", [id], |r| {
                r.get(0)
            })
        })
        .await
        .unwrap()
}

fn upload(uri: &str, cookie: Option<&str>, csrf: Option<&str>, body: Vec<u8>) -> Request<Body> {
    let mut b = Request::builder()
        .method("POST")
        .uri(uri)
        .header(header::CONTENT_TYPE, "application/octet-stream");
    if let Some(c) = cookie {
        b = b.header(header::COOKIE, c);
    }
    if let Some(t) = csrf {
        b = b.header("x-csrf-token", t);
    }
    b.body(Body::from(body)).unwrap()
}

fn files_in(dir: &std::path::Path) -> Vec<String> {
    std::fs::read_dir(dir)
        .map(|rd| {
            rd.filter_map(|e| e.ok())
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default()
}

#[tokio::test]
async fn a_valid_photo_is_stored_resized_and_shown_in_the_shop() {
    let t = test_app().await;
    let s = sign_in(&t).await;
    let id = product_id(&t, "collar-cruz").await;
    let uri = format!("/admin/productos/{id}/foto");

    let r = send(
        &t.app,
        upload(&uri, Some(&s.cookie), Some(&s.csrf), png(1800, 2250)),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert!(r.body.contains(r#""ok":true"#));

    let name = photo_of(&t, id).await.expect("photo saved");
    assert!(
        accesorios_svc::products::photos::is_generated(&name),
        "{name}: the server picks the name"
    );
    let thumb = accesorios_svc::products::photos::thumb_name(&name);
    assert!(r.body.contains(&format!("/uploads/{thumb}")));

    // Public folder: only the two WebP files. The original is kept elsewhere.
    let mut public = files_in(&t.paths.uploads);
    public.sort();
    let mut expected = vec![thumb.clone(), name.clone()];
    expected.sort();
    assert_eq!(public, expected);
    assert_eq!(files_in(&t.paths.originals).len(), 1);

    // The thumbnail is served with long-lived caching and the card uses it.
    let served = send(&t.app, get(&format!("/uploads/{thumb}"), None)).await;
    assert_eq!(served.status, StatusCode::OK);
    assert!(
        served.headers["cache-control"]
            .to_str()
            .unwrap()
            .contains("immutable")
    );
    let shop = send(&t.app, get("/tienda", None)).await;
    assert!(shop.body.contains(&format!("/uploads/{thumb}")));
    let page = send(&t.app, get("/producto/collar-cruz", None)).await;
    assert!(
        page.body.contains(&format!("/uploads/{name}")),
        "detail page uses the big image"
    );
    assert!(!page.body.contains(&format!("/uploads/{thumb}\" alt")));
}

#[tokio::test]
async fn the_original_is_never_reachable_from_the_web() {
    let t = test_app().await;
    let s = sign_in(&t).await;
    let id = product_id(&t, "collar-cruz").await;
    send(
        &t.app,
        upload(
            &format!("/admin/productos/{id}/foto"),
            Some(&s.cookie),
            Some(&s.csrf),
            png(64, 64),
        ),
    )
    .await;
    let original = files_in(&t.paths.originals).pop().unwrap();
    for uri in [
        format!("/uploads/{original}"),
        format!("/originals/{original}"),
        format!("/uploads/../originals/{original}"),
    ] {
        assert_eq!(
            send(&t.app, get(&uri, None)).await.status,
            StatusCode::NOT_FOUND,
            "{uri}"
        );
    }
}

#[tokio::test]
async fn replacing_a_photo_deletes_the_previous_files() {
    let t = test_app().await;
    let s = sign_in(&t).await;
    let id = product_id(&t, "collar-cruz").await;
    let uri = format!("/admin/productos/{id}/foto");
    send(
        &t.app,
        upload(&uri, Some(&s.cookie), Some(&s.csrf), png(200, 200)),
    )
    .await;
    let first = photo_of(&t, id).await.unwrap();
    send(
        &t.app,
        upload(&uri, Some(&s.cookie), Some(&s.csrf), png(300, 300)),
    )
    .await;
    let second = photo_of(&t, id).await.unwrap();
    assert_ne!(first, second);
    let public = files_in(&t.paths.uploads);
    assert_eq!(public.len(), 2, "{public:?}");
    assert!(!public.contains(&first));
}

#[tokio::test]
async fn files_that_are_not_images_are_refused_and_change_nothing() {
    let t = test_app().await;
    let s = sign_in(&t).await;
    let id = product_id(&t, "collar-cruz").await;
    let uri = format!("/admin/productos/{id}/foto");
    let svg = b"<svg xmlns='http://www.w3.org/2000/svg'><script>alert(1)</script></svg>".to_vec();
    for body in [
        b"just text".to_vec(),
        svg,
        Vec::new(),
        png(10, 10)[..30].to_vec(),
    ] {
        let r = send(&t.app, upload(&uri, Some(&s.cookie), Some(&s.csrf), body)).await;
        assert_eq!(r.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", r.body);
        assert!(r.body.contains("not_an_image"));
    }
    assert_eq!(photo_of(&t, id).await, None);
    assert!(files_in(&t.paths.uploads).is_empty());
}

#[tokio::test]
async fn oversized_pictures_and_bodies_are_refused() {
    let t = test_app().await;
    let s = sign_in(&t).await;
    let id = product_id(&t, "collar-cruz").await;
    let uri = format!("/admin/productos/{id}/foto");
    // Over 8 MiB of body: stopped by the body limit before any decoding.
    let r = send(
        &t.app,
        upload(
            &uri,
            Some(&s.cookie),
            Some(&s.csrf),
            vec![0; 9 * 1024 * 1024],
        ),
    )
    .await;
    assert_eq!(r.status, StatusCode::PAYLOAD_TOO_LARGE);
    // A small file that decodes to a huge canvas.
    let r = send(
        &t.app,
        upload(&uri, Some(&s.cookie), Some(&s.csrf), png(9000, 10)),
    )
    .await;
    assert_eq!(r.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(r.body.contains("too_large"));
    assert_eq!(photo_of(&t, id).await, None);
}

#[tokio::test]
async fn uploads_need_a_session_and_the_csrf_header() {
    let t = test_app().await;
    let s = sign_in(&t).await;
    let id = product_id(&t, "collar-cruz").await;
    let uri = format!("/admin/productos/{id}/foto");

    let r = send(&t.app, upload(&uri, None, None, png(20, 20))).await;
    assert_eq!(r.location(), Some("/admin/login"));

    for token in [None, Some("forged")] {
        let r = send(&t.app, upload(&uri, Some(&s.cookie), token, png(20, 20))).await;
        assert_eq!(r.status, StatusCode::FORBIDDEN);
    }
    assert_eq!(photo_of(&t, id).await, None);
    assert!(files_in(&t.paths.uploads).is_empty());
}

#[tokio::test]
async fn uploading_to_an_unknown_product_is_a_404_and_writes_nothing() {
    let t = test_app().await;
    let s = sign_in(&t).await;
    for id in ["9999", "abc", "0"] {
        let r = send(
            &t.app,
            upload(
                &format!("/admin/productos/{id}/foto"),
                Some(&s.cookie),
                Some(&s.csrf),
                png(20, 20),
            ),
        )
        .await;
        assert_eq!(r.status, StatusCode::NOT_FOUND, "{id}");
    }
    assert!(files_in(&t.paths.uploads).is_empty() && files_in(&t.paths.originals).is_empty());
}

#[tokio::test]
async fn the_edit_page_points_the_script_at_the_right_url() {
    let t = test_app().await;
    let s = sign_in(&t).await;
    let id = product_id(&t, "collar-cruz").await;
    let page = send(
        &t.app,
        get(&format!("/admin/productos/{id}"), Some(&s.cookie)),
    )
    .await;
    assert!(
        page.body
            .contains(&format!(r#"data-upload-url="/admin/productos/{id}/foto""#))
    );
    assert!(page.body.contains(&format!(r#"data-csrf="{}""#, s.csrf)));
    let js = send(&t.app, get("/static/admin.js", None)).await;
    assert_eq!(js.status, StatusCode::OK);
    assert!(js.body.contains("X-CSRF-Token"));
}
