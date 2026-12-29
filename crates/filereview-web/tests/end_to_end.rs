use axum::body::to_bytes;
use axum::http::{Request, StatusCode};
use tower::ServiceExt;

#[tokio::test]
async fn find_duplicates_via_http() {
    let td = tempfile::tempdir().unwrap();
    let docs = td.path().join("Documents");
    let dls = td.path().join("Downloads");
    std::fs::create_dir_all(&docs).unwrap();
    std::fs::create_dir_all(&dls).unwrap();
    std::fs::write(docs.join("r.pdf"), b"same bytes payload").unwrap();
    std::fs::write(dls.join("r.pdf"), b"same bytes payload").unwrap();

    // Build an in-process router with an in-memory DB.
    let pool = std::sync::Arc::new(filereview_core::db::open_in_memory().unwrap());
    filereview_core::scan::scan(
        &pool,
        td.path(),
        &filereview_core::scan::ScanOptions { gc: true, thread_count: None },
    )
    .unwrap();
    let app = filereview_web::build_test_router(pool);

    let req = Request::builder()
        .method("POST")
        .uri("/api/duplicates")
        .header("content-type", "application/json")
        .body(axum::body::Body::from("{}"))
        .unwrap();
    let resp = app.oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let body = to_bytes(resp.into_body(), usize::MAX).await.unwrap();
    let v: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(
        v.as_array().unwrap().len(),
        1,
        "expected exactly 1 duplicate group, got: {v}"
    );
}
