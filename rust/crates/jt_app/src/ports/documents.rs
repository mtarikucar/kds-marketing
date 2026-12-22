//! Reading a document's content: its text, or one of its pages as an image, so an agent that
//! cannot fetch an address still reads what a customer sent (`usecases::inbox::media`).
//! `jt_documents` implements it.
use async_trait::async_trait;

/// What a document is, by its bytes (and, for the Office formats that share a container, by what
/// is inside it).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DocumentFormat {
    Pdf,
    Word,
    Spreadsheet,
    Presentation,
    /// Plain text of any kind: a text file, CSV, a calendar invitation, an enclosed email, HTML
    /// or XML source.
    Text,
}

impl DocumentFormat {
    pub fn key(self) -> &'static str {
        match self {
            Self::Pdf => "pdf",
            Self::Word => "word",
            Self::Spreadsheet => "spreadsheet",
            Self::Presentation => "presentation",
            Self::Text => "text",
        }
    }
}

/// A document's text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocumentText {
    pub format: DocumentFormat,
    /// The text, in reading order; a PDF's pages, a workbook's sheets and a presentation's slides
    /// each under a line naming it (`--- page 1 ---`).
    pub text: String,
    /// How many pages (slides, sheets) it has, when it has them.
    pub pages: Option<u32>,
    /// No page holds any text of its own: a scan or a photo, to be looked at page by page.
    pub scanned: bool,
    /// The text went on past what is read ([`MAX_TEXT_CHARS`], [`MAX_PAGES`]) and was cut.
    pub cut: bool,
}

/// One page of a PDF as a PNG image.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocumentPage {
    pub png: Vec<u8>,
    pub width: u32,
    pub height: u32,
    /// How many pages the document has.
    pub pages: u32,
}

/// The most characters of a document's text that are read.
pub const MAX_TEXT_CHARS: usize = 2_000_000;
/// The most pages of a PDF whose text is read.
pub const MAX_PAGES: usize = 1_000;

/// Why a document could not be read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DocumentError {
    /// Not a document whose text is read here (an archive, a program, a legacy `.doc`): its bytes
    /// can still be handed over.
    Unsupported,
    /// It is locked with a password.
    Protected,
    /// Its bytes are damaged.
    Damaged,
    /// It has no such page.
    NoSuchPage { pages: u32 },
    /// Too many documents are being read, or this one took too long: try again shortly.
    Busy,
}

impl DocumentError {
    pub fn key(self) -> &'static str {
        match self {
            Self::Unsupported => "unsupported",
            Self::Protected => "password_protected",
            Self::Damaged => "damaged",
            Self::NoSuchPage { .. } => "no_such_page",
            Self::Busy => "busy",
        }
    }
}

/// Reads documents off the async runtime, a few at once, each within a time.
#[async_trait]
pub trait DocumentReader: Send + Sync {
    /// The text of `bytes`.
    async fn text(&self, bytes: Vec<u8>) -> Result<DocumentText, DocumentError>;
    /// Page `page` (from 1) of the PDF `bytes`, at most `max_bytes` as a PNG.
    async fn page(
        &self,
        bytes: Vec<u8>,
        page: u32,
        max_bytes: usize,
    ) -> Result<DocumentPage, DocumentError>;
}

/// Reads nothing: the default where no reader is wired.
pub struct UnavailableDocumentReader;

#[async_trait]
impl DocumentReader for UnavailableDocumentReader {
    async fn text(&self, _bytes: Vec<u8>) -> Result<DocumentText, DocumentError> {
        Err(DocumentError::Unsupported)
    }
    async fn page(
        &self,
        _bytes: Vec<u8>,
        _page: u32,
        _max_bytes: usize,
    ) -> Result<DocumentPage, DocumentError> {
        Err(DocumentError::Unsupported)
    }
}
