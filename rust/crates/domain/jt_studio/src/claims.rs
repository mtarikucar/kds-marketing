//! Claims the law asks a business to stand behind, read in a post's words: a discount (Fiyat
//! Etiketi Yönetmeliği art. 11: the price before it is the lowest of the ten days before) and an
//! environmental benefit (Ticari Reklam Yönetmeliği art. 17: it has to be provable). A writer that
//! is not the business may say either only as the business itself wrote it: in its knowledge
//! cards, or in what it asked for. A post marked as an advertisement carries the mark where it is
//! seen first, never among the hashtags at its end.
use crate::truth::{turkish_fold, words};

/// A claim nothing the business wrote backs, or a mark in the wrong place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClaimRefusal {
    /// A discount the business did not write, with what named it.
    Discount(String),
    /// An environmental claim the business did not write.
    Green(String),
    /// The advertisement mark stands below the first line.
    AdMarkLate(String),
}

impl ClaimRefusal {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Discount(_) => "discount_not_in_cards",
            Self::Green(_) => "green_claim_not_in_cards",
            Self::AdMarkLate(_) => "ad_mark_not_first",
        }
    }

    /// The words that made it.
    pub fn matched(&self) -> &str {
        match self {
            Self::Discount(m) | Self::Green(m) | Self::AdMarkLate(m) => m,
        }
    }
}

/// How a word that names a discount begins, folded.
const DISCOUNT: &[&str] = &["indirim", "discount"];
/// The environmental claims, folded: whole words, the last one with any ending.
const GREEN: &[&str] = &[
    "cevre dostu",
    "cevreci",
    "doga dostu",
    "dogaya zarar vermeyen",
    "surdurulebilir",
    "ekolojik",
    "karbon notr",
    "sifir atik",
    "geri donusturulebilir",
    "eco friendly",
    "sustainable",
    "carbon neutral",
];
/// The marks of an advertisement, folded, as a hashtag of its own.
const AD_MARKS: &[&str] = &[
    "reklam",
    "isbirligi",
    "sponsorlu",
    "tanitim",
    "ad",
    "sponsored",
];

/// Where `phrase` stands in `text` (both folded words): its words in order, the last one with any
/// ending.
fn stands(text: &[String], phrase: &str) -> Option<String> {
    let phrase: Vec<&str> = phrase.split(' ').collect();
    let (last, before) = phrase.split_last()?;
    text.windows(phrase.len())
        .find(|w| w.iter().zip(before).all(|(a, b)| a == b) && w[before.len()].starts_with(last))
        .map(|w| w.join(" "))
}

/// The percentages `text` states ("%20", "% 20", "20%", "yüzde 20").
fn percentages(text: &str) -> Vec<String> {
    let folded = turkish_fold(text).replace('%', " % ");
    let parts: Vec<&str> = folded.split_whitespace().collect();
    let number = |i: usize| {
        let digits: String = parts
            .get(i)?
            .chars()
            .take_while(char::is_ascii_digit)
            .collect();
        (!digits.is_empty()).then_some(digits)
    };
    parts
        .iter()
        .enumerate()
        .filter(|(_, p)| matches!(**p, "%" | "yuzde"))
        .filter_map(|(i, _)| number(i + 1).or_else(|| number(i.checked_sub(1)?)))
        .collect()
}

/// The first claim of a post (its `text` and `tags`) that `backing`, what the business itself
/// wrote, does not make.
pub fn check_claims(text: &str, tags: &[String], backing: &str) -> Result<(), ClaimRefusal> {
    let all = format!("{text}\n{}", tags.join(" "));
    let said = words(&turkish_fold(&all));
    let known = words(&turkish_fold(backing));
    if let Some(found) = DISCOUNT.iter().find_map(|d| stands(&said, d)) {
        let backed = DISCOUNT.iter().any(|d| stands(&known, d).is_some());
        let written = percentages(backing);
        let stray = percentages(&all).into_iter().find(|p| !written.contains(p));
        if let Some(stray) = stray {
            return Err(ClaimRefusal::Discount(format!("%{stray}")));
        }
        if !backed {
            return Err(ClaimRefusal::Discount(found));
        }
    }
    for claim in GREEN {
        if let Some(found) = stands(&said, claim)
            && stands(&known, claim).is_none()
        {
            return Err(ClaimRefusal::Green(found));
        }
    }
    let marks = |t: &str| {
        t.split_whitespace()
            .filter_map(|w| w.strip_prefix('#'))
            .map(|w| words(&turkish_fold(w)).concat())
            .find(|w| AD_MARKS.contains(&w.as_str()))
    };
    let tagged = tags
        .iter()
        .map(|t| words(&turkish_fold(t)).concat())
        .find(|t| AD_MARKS.contains(&t.as_str()));
    if let Some(mark) = marks(text).or(tagged) {
        let first = text.lines().map(str::trim).find(|l| !l.is_empty());
        let line = words(&turkish_fold(first.unwrap_or_default())).join(" ");
        let first_words: Vec<String> = words(&line);
        let shown = AD_MARKS.iter().any(|m| first_words.iter().any(|w| w == m))
            || line.contains("is birligi")
            || line.contains("ucretli ortaklik");
        if !shown {
            return Err(ClaimRefusal::AdMarkLate(mark));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn says(text: &str, tags: &[&str], backing: &str) -> &'static str {
        let tags: Vec<String> = tags.iter().map(|t| (*t).to_owned()).collect();
        check_claims(text, &tags, backing).map_or_else(|e| e.code(), |()| "fine")
    }

    #[test]
    fn a_claim_stands_only_as_the_business_wrote_it() {
        let discount = "discount_not_in_cards";
        assert_eq!(
            says("Bugün %20 indirim var", &[], "Kargo ücretsiz."),
            discount
        );
        assert_eq!(says("İNDİRİMLİ fiyatlar", &[], ""), discount);
        assert_eq!(
            says("Yeni ürün", &["yılbaşıindirimi", "indirim"], ""),
            discount
        );
        let card = "Ocak boyunca yüzde 20 indirim yapıyoruz.";
        assert_eq!(says("Bugün %20 indirim var", &[], card), "fine");
        assert_eq!(says("Bugün % 30 indirim var", &[], card), discount);
        // A percentage that is no discount claims none.
        assert_eq!(says("%100 el işi", &[], ""), "fine");
        let green = "green_claim_not_in_cards";
        assert_eq!(says("Çevre dostu reçine", &[], ""), green);
        assert_eq!(says("Sürdürülebilirliğe önem veriyoruz", &[], ""), green);
        assert_eq!(
            says("Çevre dostu reçine", &[], "Çevre dostu boya kullanırız"),
            "fine"
        );
        assert_eq!(says("Bu çevrede dostlar", &[], ""), "fine");
    }

    #[test]
    fn an_advertisement_is_marked_where_it_is_seen_first() {
        let late = "ad_mark_not_first";
        assert_eq!(
            says("Yeni kahvemiz\nTadına bak", &["kahve", "reklam"], ""),
            late
        );
        assert_eq!(says("Yeni kahvemiz\n#İşbirliği", &[], ""), late);
        assert_eq!(says("Reklam | Yeni kahvemiz", &["reklam"], ""), "fine");
        assert_eq!(says("#işbirliği Yeni kahvemiz", &[], ""), "fine");
        assert_eq!(
            says("Kurumsal iş birliği için yaz", &["kurumsal"], ""),
            "fine"
        );
    }
}
