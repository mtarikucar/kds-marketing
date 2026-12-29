//! The adapter against an in-process mock of PayTR: what it signs and sends, and what it makes of
//! the answers and notices. Nothing reaches the internet; every key and person is made up.

use std::sync::{Arc, Mutex};

use axum::Router;
use axum::extract::{Request, State};
use axum::http::StatusCode;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use jt_app::ports::payments::{Charge, Payer, PaymentDesk, Transfer};
use jt_connector::ConnectorError;
use jt_outbound::{Egress, FIXED_HOSTS};
use jt_paytr::{Paytr, Store};
use url::Url;

fn form(body: &[u8]) -> Vec<(String, String)> {
    url::form_urlencoded::parse(body).into_owned().collect()
}

fn field(form: &[(String, String)], name: &str) -> Option<String> {
    form.iter().find(|(k, _)| k == name).map(|(_, v)| v.clone())
}

/// What the mock heard: each call's path and form.
type Heard = Arc<Mutex<Vec<(String, Vec<(String, String)>)>>>;

/// PayTR answering `status` and `answer` to everything, and what it heard.
async fn paytr(status: StatusCode, answer: &'static str) -> (Paytr, Heard) {
    let heard = Heard::default();
    let app = Router::new()
        .fallback(
            move |State(heard): State<Heard>, request: Request| async move {
                let path = request.uri().path().to_owned();
                let body = axum::body::to_bytes(request.into_body(), 1 << 16)
                    .await
                    .unwrap();
                heard.lock().unwrap().push((path, form(&body)));
                (status, answer)
            },
        )
        .with_state(heard.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = Url::parse(&format!("http://{}", listener.local_addr().unwrap())).unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let host = format!("127.0.0.1:{}", base.port().unwrap());
    let egress = Egress::new(FIXED_HOSTS).with_test_hosts([("paytr", host)]);
    (Paytr::at(Arc::new(egress), store(), base), heard)
}

fn store() -> Store {
    Store {
        merchant_id: "42".into(),
        merchant_key: "key".into(),
        merchant_salt: "salt".into(),
        test: true,
    }
}

fn offline() -> Paytr {
    Paytr::new(Arc::new(Egress::new(FIXED_HOSTS)), store())
}

fn charge() -> Charge {
    Charge {
        order_no: "A1".into(),
        title: "Randevu".into(),
        amount_minor: 12_005,
        payer: Payer {
            name: "Ayse Yilmaz".into(),
            email: "ayse@example.invalid".into(),
            phone: "05000000000".into(),
            address: "Deneme Sokak 1".into(),
            ip: "203.0.113.7".into(),
        },
        paid_url: Url::parse("https://jeeta.example.invalid/ok").unwrap(),
        failed_url: Url::parse("https://jeeta.example.invalid/no").unwrap(),
    }
}

fn share() -> Transfer {
    Transfer {
        order_no: "A1".into(),
        transfer_no: "T1".into(),
        seller_minor: 9600,
        total_minor: 12_000,
        name: "Ayse Yilmaz".into(),
        iban: "TR330006100519786457841326".into(),
    }
}

/// The signatures below were made with openssl over PayTR's documented field order.
#[tokio::test]
async fn a_payment_opens_paytrs_form() {
    let (desk, heard) = paytr(StatusCode::OK, r#"{"status":"success","token":"abc123"}"#).await;
    let form_url = desk.open(&charge()).await.unwrap();
    assert_eq!(form_url.path(), "/odeme/guvenli/abc123");
    let (path, sent) = heard.lock().unwrap().remove(0);
    assert_eq!(path, "/odeme/api/get-token");
    let get = |name| field(&sent, name).unwrap();
    assert_eq!(get("payment_amount"), "12005");
    assert_eq!(get("test_mode"), "1");
    assert_eq!(
        get("paytr_token"),
        "zzb/RK8KoTn5ykDKNfx9IQc/95LwLlcD4slbu6XGiFA="
    );
    assert_eq!(
        STANDARD.decode(get("user_basket")).unwrap(),
        br#"[["Randevu","120.05",1]]"#
    );
}

#[tokio::test]
async fn a_sellers_share_is_sent_signed() {
    let (desk, heard) = paytr(StatusCode::OK, r#"{"status":"success"}"#).await;
    desk.transfer(&share()).await.unwrap();
    let (path, sent) = heard.lock().unwrap().remove(0);
    assert_eq!(path, "/odeme/platform/transfer");
    assert_eq!(field(&sent, "submerchant_amount").unwrap(), "9600");
    assert_eq!(
        field(&sent, "paytr_token").unwrap(),
        "vF2kMvd4+PVyfCYyg1MeYn5fwTBjeY8Jb8mZdTAPx/k="
    );
}

#[tokio::test]
async fn a_refund_is_written_in_lira_and_signed() {
    let (desk, heard) = paytr(StatusCode::OK, r#"{"status":"success"}"#).await;
    desk.refund("A1", 12_000).await.unwrap();
    let (path, sent) = heard.lock().unwrap().remove(0);
    assert_eq!(path, "/odeme/iade");
    assert_eq!(field(&sent, "return_amount").unwrap(), "120.00");
    assert_eq!(
        field(&sent, "paytr_token").unwrap(),
        "2NXs7IhXz3gsVGRm7DhLg67Q9lvUUgX95noJf0rGWo8="
    );
}

#[tokio::test]
async fn a_refusal_is_said_and_a_lost_answer_that_moves_money_is_unknown() {
    let refused = r#"{"status":"error","err_no":"010","err_msg":"too much"}"#;
    let (desk, _) = paytr(StatusCode::OK, refused).await;
    let e = desk.transfer(&share()).await.unwrap_err();
    assert_eq!(e.kind(), "permanent");
    assert!(e.to_string().contains("too much"));
    let (desk, _) = paytr(StatusCode::BAD_GATEWAY, "<html>").await;
    let e = desk.transfer(&share()).await.unwrap_err();
    assert_eq!(e.kind(), "unknown");
    let e = desk.open(&charge()).await.unwrap_err();
    assert_eq!(e.kind(), "transient");
}

#[tokio::test]
async fn what_became_of_a_payment_is_read_from_its_lists() {
    for (body, moved) in [
        (r#"{"status":"success","returns":[]}"#, (false, false)),
        (
            r#"{"status":"success","returns":"","submerchant_payments":[{"trans_id":"T1"}]}"#,
            (false, true),
        ),
        (
            r#"{"status":"success","returns":[{"return_amount":"120.00"}]}"#,
            (true, false),
        ),
    ] {
        let (desk, heard) = paytr(StatusCode::OK, body).await;
        let got = desk.look("A1").await.unwrap();
        assert_eq!((got.back, got.shared), moved, "{body}");
        let (path, sent) = heard.lock().unwrap().remove(0);
        assert_eq!(path, "/odeme/durum-sorgu");
        assert_eq!(
            field(&sent, "paytr_token").unwrap(),
            "HbI4Fd9+WQCedwlAy+sYTYYza2ufFDvzhMOmvGeVT7Y="
        );
    }
}

#[test]
fn only_a_notice_paytr_signed_counts() {
    let body = |status: &str| {
        format!(
            "merchant_oid=A1&status={status}&total_amount=12000&hash=CIn5AsXLHxvsDx9YvQw6olwwr7lLGim61zGbw4iMs44%3D"
        )
    };
    let notice = offline()
        .payment_notice(body("success").as_bytes())
        .unwrap();
    assert!(notice.paid);
    assert_eq!(
        (notice.order_no.as_str(), notice.collected_minor),
        ("A1", 12_000)
    );
    assert_eq!(offline().payment_notice(body("failed").as_bytes()), None);
    assert_eq!(offline().payment_notice(b"merchant_oid=A1"), None);
}

#[test]
fn a_transfer_notice_names_the_transfers_that_arrived() {
    let body = "trans_ids=%5B%5C%22T1%5C%22%2C%5C%22T2%5C%22%5D&hash=A9JtCEzUBqGXd6TMe7AFrk131CMYVwzyTkVirVfiZps%3D";
    assert_eq!(
        offline().transfer_notice(body.as_bytes()),
        Some(vec!["T1".to_owned(), "T2".to_owned()])
    );
    let forged = body.replace("T2", "T3");
    assert_eq!(offline().transfer_notice(forged.as_bytes()), None);
}
