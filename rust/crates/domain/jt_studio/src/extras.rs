//! What goes out with a post beside its text and pictures: a first comment of the account's own,
//! the accounts tagged on it and those invited to share it as theirs. Optional every time, and
//! never worth the post: a platform that takes none of it gets the post without.
use serde::{Deserialize, Serialize};

/// The longest first comment, in characters.
pub const MAX_FIRST_COMMENT_CHARS: usize = 1_000;
/// The most accounts tagged on a post.
pub const MAX_TAGGED: usize = 10;
/// The most accounts invited to share a post (Instagram's limit).
pub const MAX_COLLABORATORS: usize = 3;
/// The longest username (Instagram's limit).
const MAX_USERNAME_CHARS: usize = 30;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PostExtras {
    /// The account's own first comment under the post.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub first_comment: Option<String>,
    /// The usernames tagged on the post, without `@`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tagged: Vec<String>,
    /// The usernames invited to share the post as theirs too, without `@`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub collaborators: Vec<String>,
}

impl PostExtras {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// `name` as a platform's username: without its `@`, in lower case; `None` when it is none.
pub fn username(name: &str) -> Option<String> {
    let name = name.trim().trim_start_matches('@').to_ascii_lowercase();
    let ok = !name.is_empty()
        && name.len() <= MAX_USERNAME_CHARS
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_'));
    ok.then_some(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_username_is_read_without_its_sign() {
        assert_eq!(
            username(" @Alfa.Atolye_1 ").as_deref(),
            Some("alfa.atolye_1")
        );
        for bad in ["", "@", "iki kelime", "çömlek", &"a".repeat(31)] {
            assert_eq!(username(bad), None, "{bad}");
        }
    }
}
