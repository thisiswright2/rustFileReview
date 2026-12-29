// MCP end-to-end integration test.
//
// Uses rmcp's in-process duplex transport to wire a FileReviewServer directly
// to an rmcp client, without spawning a subprocess. The client feature of rmcp
// is enabled only in dev-dependencies so this compiles only for tests.

use rmcp::{ServiceExt, model::CallToolRequestParams};

#[tokio::test]
async fn find_duplicates_via_mcp() {
    let td = tempfile::tempdir().unwrap();
    let docs = td.path().join("Documents");
    let dls = td.path().join("Downloads");
    std::fs::create_dir_all(&docs).unwrap();
    std::fs::create_dir_all(&dls).unwrap();
    std::fs::write(docs.join("r.pdf"), b"same bytes payload").unwrap();
    std::fs::write(dls.join("r.pdf"), b"same bytes payload").unwrap();

    // Populate in-memory DB.
    let pool = std::sync::Arc::new(filereview_core::db::open_in_memory().unwrap());
    filereview_core::scan::scan(
        &pool,
        td.path(),
        &filereview_core::scan::ScanOptions { gc: true, thread_count: None },
    )
    .unwrap();

    // Wire server and client over an in-process duplex channel.
    // tokio::io::duplex gives two AsyncRead+AsyncWrite halves.
    let (server_transport, client_transport) = tokio::io::duplex(64 * 1024);

    let server = filereview_mcp::FileReviewServer::for_test(pool);
    tokio::spawn(async move {
        let running = server.serve(server_transport).await.unwrap();
        running.waiting().await.unwrap();
    });

    // `()` implements rmcp's ClientHandler (no-op client).
    let client = ().serve(client_transport).await.unwrap();

    let result = client
        .call_tool(
            CallToolRequestParams::new("find_duplicates").with_arguments(
                serde_json::json!({ "min_size_bytes": 0 })
                    .as_object()
                    .unwrap()
                    .clone(),
            ),
        )
        .await
        .unwrap();

    let text = result
        .content
        .first()
        .and_then(|c| c.as_text())
        .expect("expected a text content block")
        .text
        .clone();

    let v: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(
        v.as_array().unwrap().len(),
        1,
        "expected exactly 1 duplicate group, got: {v}"
    );

    client.cancel().await.unwrap();
}
