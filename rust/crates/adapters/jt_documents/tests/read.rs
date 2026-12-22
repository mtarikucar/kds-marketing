//! Real files, as the usual programs write them, through the reader.
use jt_app::ports::documents::{DocumentError, DocumentFormat, DocumentReader};
use jt_documents::Documents;

macro_rules! fixture {
    ($name:literal) => {
        include_bytes!(concat!("fixtures/", $name)).to_vec()
    };
}

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";

#[tokio::test]
async fn a_pdf_gives_its_text_page_by_page() {
    let found = Documents::default()
        .text(fixture!("text.pdf"))
        .await
        .unwrap();
    assert_eq!(found.format, DocumentFormat::Pdf);
    assert_eq!(found.pages, Some(2));
    assert!(!found.scanned && !found.cut);
    assert!(
        found.text.contains("İş Ortaklığı Sözleşmesi\n"),
        "{}",
        found.text
    );
    assert!(
        found.text.contains("Taraflar: Örnek Yazılım ve şubesi"),
        "{}",
        found.text
    );
    let (first, second) = (found.text.find("Bayi"), found.text.find("İkinci sayfa"));
    assert!(first.is_some() && first < second, "{}", found.text);
    assert!(!found.text.contains("BayiOran"), "{}", found.text);
}

#[tokio::test]
async fn a_scan_has_no_text_and_its_page_is_an_image() {
    let reader = Documents::default();
    let found = reader.text(fixture!("scan.pdf")).await.unwrap();
    assert!(found.scanned);
    let page = reader.page(fixture!("scan.pdf"), 1, 5 << 20).await.unwrap();
    assert!(page.png.starts_with(PNG));
    assert_eq!(page.pages, 1);
    assert!(page.width > 800 && page.height > page.width);
    let small = reader.page(fixture!("scan.pdf"), 1, 20_000).await.unwrap();
    assert!(small.png.len() <= 20_000);
    assert_eq!(
        reader
            .page(fixture!("scan.pdf"), 2, 5 << 20)
            .await
            .unwrap_err(),
        DocumentError::NoSuchPage { pages: 1 }
    );
}

#[tokio::test]
async fn only_a_pdf_that_needs_a_password_is_refused() {
    let reader = Documents::default();
    assert_eq!(
        reader.text(fixture!("locked.pdf")).await.unwrap_err(),
        DocumentError::Protected
    );
    let found = reader.text(fixture!("restricted.pdf")).await.unwrap();
    assert!(found.text.contains("readable"));
}

#[tokio::test]
async fn office_files_give_their_text() {
    let reader = Documents::default();
    let word = reader.text(fixture!("word.docx")).await.unwrap();
    assert_eq!(word.format, DocumentFormat::Word);
    for part in ["Teklif", "Fiyat 12.500 TL, süre 30 gün.", "Ürün", "Adet"] {
        assert!(word.text.contains(part), "{}", word.text);
    }
    let sheet = reader.text(fixture!("sheet.xlsx")).await.unwrap();
    assert_eq!(sheet.format, DocumentFormat::Spreadsheet);
    for part in ["Fiyatlar", "Ürün\tTutar", "Menü\t1250.5", "Boş"] {
        assert!(sheet.text.contains(part), "{}", sheet.text);
    }
    let slides = reader.text(fixture!("slides.pptx")).await.unwrap();
    assert_eq!(slides.format, DocumentFormat::Presentation);
    assert!(slides.text.contains("Açılış") && slides.text.contains("Birinci madde"));
}

#[tokio::test]
async fn broken_and_unknown_files_are_refused_by_name() {
    let reader = Documents::default();
    let mut cut = fixture!("word.docx");
    cut.truncate(cut.len() / 2);
    assert_eq!(reader.text(cut).await.unwrap_err(), DocumentError::Damaged);
    assert_eq!(
        reader
            .text(vec![0, 1, 2, 3, 0, 0, 255, 254])
            .await
            .unwrap_err(),
        DocumentError::Unsupported
    );
    assert_eq!(
        reader
            .text(b"%PDF-1.7\nnothing".to_vec())
            .await
            .unwrap_err(),
        DocumentError::Damaged
    );
}
