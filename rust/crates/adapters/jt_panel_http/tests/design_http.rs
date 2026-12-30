//! The design module over the panel's routes, through Postgres and the database's own gate: the
//! module is a workspace's to install, a part belongs to its workspace, an open check keeps a
//! version from the workshop, and a file's bytes are served as a download that nothing can run.
use std::sync::Arc;

use axum::http::{Method, StatusCode, header};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use jt_testkit::fakes::files::MemoryFiles;
use jt_testkit::panel::{Panel, expect_error, ok_json};
use serde_json::{Value, json};

const STEP: &[u8] = b"ISO-10303-21;\nHEADER;\nENDSEC;\nEND-ISO-10303-21;\n";

/// The panel with files kept in memory and the gate the binary serves: it asks the workspace's
/// own module registry, which the harness's usual gate does not.
async fn panel() -> Panel {
    let mut p = Panel::new().await;
    p.deps.files = Arc::new(MemoryFiles::default());
    p.app = jt_panel_http::router(jt_panel_http::AppState {
        deps: p.deps.clone(),
        gate: Arc::new(jt_pg::PgStrategyGate::new(p.db.pool.clone())),
        cookie_secure: false,
        panel_dir: None,
    });
    p
}

async fn install(p: &Panel, cookie: &str) {
    let list = ok_json(
        p.send(
            Method::PUT,
            "/api/workspace/modules/design",
            Some(cookie),
            Some(json!({})),
        )
        .await,
    )
    .await;
    let design = list["modules"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["blueprint"]["id"] == "design")
        .unwrap();
    assert_eq!(design["installed"], true, "{design}");
    assert_eq!(design["blueprint"]["name"], "Design");
}

fn dimension(code: &str, result: &str) -> Value {
    json!({"code": code, "what": "Taban boyu", "wanted": "80 mm ±0.2", "measured": "80 mm",
           "result": result})
}

fn version(dimensions: Vec<Value>) -> Value {
    json!({
        "name": "Motor braketi",
        "request": "3 mm S235 sac, taban 80, kanat 60",
        "process": "sheet",
        "material": "S235",
        "note": "",
        "record": {
            "model_ref": "443c3dcf",
            "measurements": {"box_mm": [80.0, 50.0, 60.0], "mass_kg": 0.154},
            "dimension_checks": dimensions,
            "workshop_check": {
                "result": "passed",
                "summary": "Atölyede üretilebilir.",
                "source": "Jeeta bilgi bankası, revizyon 3",
                "items": [{"rule": "Sac kalınlığı", "value": "3 mm", "limit": "0,5 - 6 mm",
                           "result": "passed"}]
            },
            "assumptions": ["M8 için Ø9 geçiş deliği"],
            "input": {"thickness": 3.0}
        }
    })
}

#[tokio::test]
async fn a_part_goes_from_its_first_version_to_the_workshop_in_its_own_workspace() {
    let p = panel().await;
    for (method, path) in [
        (Method::GET, "/api/designs"),
        (Method::GET, "/api/designs/motor-braketi"),
        (Method::POST, "/api/designs/motor-braketi/versions"),
        (Method::POST, "/api/designs/motor-braketi/recheck"),
        (Method::POST, "/api/designs/motor-braketi/files"),
        (Method::POST, "/api/designs/motor-braketi/send"),
        (
            Method::GET,
            "/api/design-files/0193e7a0-0000-7000-8000-000000000001",
        ),
    ] {
        expect_error(
            p.send(method, path, None, None).await,
            StatusCode::UNAUTHORIZED,
            "UNAUTHENTICATED",
        )
        .await;
    }
    let (a, _) = p.register("design-a@example.test", "A").await;
    let (b, _) = p.register("design-b@example.test", "B").await;

    // The module is a workspace's to install: until then every route refuses, by its name.
    for (method, path, body) in [
        (Method::GET, "/api/designs", None),
        (Method::GET, "/api/designs/motor-braketi", None),
        (
            Method::POST,
            "/api/designs/motor-braketi/versions",
            Some(version(vec![dimension("Ö1", "passed")])),
        ),
        (
            Method::POST,
            "/api/designs/motor-braketi/send",
            Some(json!({"quantity": 40})),
        ),
    ] {
        let refused = expect_error(
            p.send(method, path, Some(&a), body).await,
            StatusCode::CONFLICT,
            "MODULE_NOT_INSTALLED",
        )
        .await;
        assert_eq!(refused["details"], json!({"module": "design"}), "{path}");
    }
    install(&p, &a).await;
    assert_eq!(
        ok_json(p.get("/api/designs", &a).await).await,
        json!({"items": [], "next_cursor": null})
    );
    // One workspace's installation is not another's.
    expect_error(
        p.get("/api/designs", &b).await,
        StatusCode::CONFLICT,
        "MODULE_NOT_INSTALLED",
    )
    .await;

    // The first version creates the part. A failed dimension keeps it from the workshop.
    let saved = ok_json(
        p.send(
            Method::POST,
            "/api/designs/motor-braketi/versions",
            Some(&a),
            Some(version(vec![
                dimension("Ö1", "failed"),
                dimension("Ö2", "passed"),
            ])),
        )
        .await,
    )
    .await;
    assert_eq!(saved["design"]["key"], "motor-braketi");
    assert_eq!(saved["design"]["status"], "open_items");
    assert_eq!(saved["design"]["open_items"], 1);
    assert_eq!(saved["version"]["version"], 1);
    assert_eq!(
        saved["version"]["open_items"],
        json!([{"kind": "dimension_failed", "code": "Ö1", "what": "Taban boyu",
                "wanted": "80 mm ±0.2", "measured": "80 mm"}])
    );
    let refused = expect_error(
        p.send(
            Method::POST,
            "/api/designs/motor-braketi/send",
            Some(&a),
            Some(json!({"quantity": 40, "manual_checks_confirmed_by": "Ayşe Usta"})),
        )
        .await,
        StatusCode::CONFLICT,
        "CONFLICT",
    )
    .await;
    assert_eq!(refused["details"]["reason"], "open_items");
    assert_eq!(
        refused["details"]["open_items"],
        saved["version"]["open_items"]
    );

    // The changed part is a new version: every dimension passes, one check is a person's.
    let manual = json!({"code": "Ö3", "what": "Çapak alma", "manual": true, "wanted": "var",
                        "result": "unchecked", "reason": "Araç ölçemez"});
    let mut second = version(vec![dimension("Ö1", "passed"), manual]);
    second["note"] = json!("Taban 80 mm yapıldı");
    let saved = ok_json(
        p.send(
            Method::POST,
            "/api/designs/motor-braketi/versions",
            Some(&a),
            Some(second),
        )
        .await,
    )
    .await;
    assert_eq!(saved["version"]["version"], 2);
    assert_eq!(saved["design"]["latest_version"], 2);
    assert_eq!(saved["versions"].as_array().unwrap().len(), 2);
    assert_eq!(
        saved["version"]["open_items"],
        json!([{"kind": "dimension_unchecked", "code": "Ö3", "what": "Çapak alma",
                "reason": "Araç ölçemez", "manual": true}])
    );

    // A file of the version: its bytes must be what its role says.
    let upload = |role: &str, filename: &str, bytes: &[u8]| {
        json!({"version": 2, "role": role, "filename": filename,
               "content_base64": STANDARD.encode(bytes)})
    };
    expect_error(
        p.send(
            Method::POST,
            "/api/designs/motor-braketi/files",
            Some(&a),
            Some(upload(
                "step",
                "motor-braketi.step",
                b"<html>not a model</html>",
            )),
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "VALIDATION",
    )
    .await;
    let file = ok_json(
        p.send(
            Method::POST,
            "/api/designs/motor-braketi/files",
            Some(&a),
            Some(upload("step", "motor-braketi.step", STEP)),
        )
        .await,
    )
    .await;
    assert_eq!(file["role"], "step");
    assert_eq!(file["mime"], "model/step");
    assert_eq!(file["size_bytes"], STEP.len());
    let file_path = format!("/api/design-files/{}", file["id"].as_str().unwrap());
    let served = p.get(&file_path, &a).await;
    assert_eq!(served.status(), StatusCode::OK);
    let h = served.headers();
    assert_eq!(h[header::CONTENT_TYPE], "model/step");
    assert_eq!(
        h[header::CONTENT_DISPOSITION],
        "attachment; filename=\"motor-braketi.step\""
    );
    assert_eq!(h[header::CACHE_CONTROL], "no-store, private");
    assert_eq!(h[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
    assert_eq!(
        h[header::CONTENT_SECURITY_POLICY],
        "default-src 'none'; sandbox; frame-ancestors 'none'"
    );
    let bytes = axum::body::to_bytes(served.into_body(), usize::MAX)
        .await
        .unwrap();
    assert_eq!(&bytes[..], STEP);
    let read = ok_json(p.get("/api/designs/motor-braketi", &a).await).await;
    assert_eq!(read["version"]["files"].as_array().unwrap().len(), 1);
    assert_eq!(read["version"]["files"][0]["id"], file["id"]);
    // The first version is still read, with what kept it.
    let first = ok_json(p.get("/api/designs/motor-braketi?version=1", &a).await).await;
    assert_eq!(
        first["version"]["open_items"][0]["kind"],
        "dimension_failed"
    );
    assert_eq!(first["version"]["files"], json!([]));

    // Another workspace, the module installed there too, sees none of it.
    install(&p, &b).await;
    assert_eq!(
        ok_json(p.get("/api/designs", &b).await).await,
        json!({"items": [], "next_cursor": null})
    );
    for path in ["/api/designs/motor-braketi", file_path.as_str()] {
        expect_error(p.get(path, &b).await, StatusCode::NOT_FOUND, "NOT_FOUND").await;
    }
    // A rep does not hold design.work.
    let (rep, _) = p.join(&a, "design-rep@example.test", "rep").await;
    for path in ["/api/designs", file_path.as_str()] {
        let refused =
            expect_error(p.get(path, &rep).await, StatusCode::FORBIDDEN, "FORBIDDEN").await;
        assert_eq!(refused["details"], json!({"permission": "design.work"}));
    }

    // Without the person's name the manual check stays open; with it the version goes, once.
    let refused = expect_error(
        p.send(
            Method::POST,
            "/api/designs/motor-braketi/send",
            Some(&a),
            Some(json!({"quantity": 40})),
        )
        .await,
        StatusCode::CONFLICT,
        "CONFLICT",
    )
    .await;
    assert_eq!(refused["details"]["reason"], "open_items");
    let sent = ok_json(
        p.send(
            Method::POST,
            "/api/designs/motor-braketi/send",
            Some(&a),
            Some(
                json!({"quantity": 40, "due_date": "2026-12-20", "note": "Acil",
                        "manual_checks_confirmed_by": "Ayşe Usta"}),
            ),
        )
        .await,
    )
    .await;
    assert_eq!(sent["design"]["status"], "sent");
    assert_eq!(sent["design"]["open_items"], 0);
    let order = &sent["version"]["work_order"];
    assert_eq!(order["number"], "IE-motor-braketi-v2");
    assert_eq!(order["quantity"], 40);
    assert_eq!(order["due_date"], "2026-12-20");
    assert_eq!(
        order["manual_approval"],
        json!({"by": "Ayşe Usta", "codes": ["Ö3"]})
    );
    for (path, body) in [
        ("/api/designs/motor-braketi/send", json!({"quantity": 1})),
        (
            "/api/designs/motor-braketi/files",
            upload("step", "motor-braketi.step", STEP),
        ),
    ] {
        let refused = expect_error(
            p.send(Method::POST, path, Some(&a), Some(body)).await,
            StatusCode::CONFLICT,
            "CONFLICT",
        )
        .await;
        assert_eq!(refused["details"]["reason"], "already_sent", "{path}");
    }
    let list = ok_json(p.get("/api/designs", &a).await).await;
    assert_eq!(list["items"].as_array().unwrap().len(), 1);
    assert_eq!(list["items"][0]["status"], "sent");

    // Removed again, the module refuses; what it holds stays for when it is back.
    ok_json(
        p.send(
            Method::DELETE,
            "/api/workspace/modules/design",
            Some(&a),
            None,
        )
        .await,
    )
    .await;
    expect_error(
        p.get("/api/designs", &a).await,
        StatusCode::CONFLICT,
        "MODULE_NOT_INSTALLED",
    )
    .await;
    install(&p, &a).await;
    let list = ok_json(p.get("/api/designs", &a).await).await;
    assert_eq!(list["items"][0]["key"], "motor-braketi");
}
