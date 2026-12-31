//! Claims the law asks a business to stand behind, read in a post's words: a discount (Fiyat
//! Etiketi Yönetmeliği art. 11: the price before it is the lowest of the ten days before) and an
//! environmental benefit (Ticari Reklam Yönetmeliği art. 17: it has to be provable). A writer that
//! is not the business may say either only as the business itself wrote it: in its knowledge
//! cards, or in what it asked for. So is a price, that a stock runs out, a prize draw
//! (it needs a permit) and what customers say of it. The words the business rules out are not
//! written at all. A post marked as an advertisement carries the mark where it is seen first,
//! never among the hashtags at its end.
use crate::truth::{turkish_fold, words};

/// A claim nothing the business wrote backs, or a mark in the wrong place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClaimRefusal {
    /// A discount the business did not write, with what named it.
    Discount(String),
    /// An environmental claim the business did not write.
    Green(String),
    /// A price the business did not write, as the text states it.
    Price(String),
    /// The stock is said to run out and the business did not write so.
    Stock(String),
    /// A prize draw the business did not write.
    Contest(String),
    /// Customers are said to praise it and the business did not write so.
    Review(String),
    /// A word the business rules out.
    Avoided(String),
    /// The advertisement mark stands below the first line.
    AdMarkLate(String),
}

impl ClaimRefusal {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Discount(_) => "discount_not_in_cards",
            Self::Green(_) => "green_claim_not_in_cards",
            Self::Price(_) => "price_not_in_cards",
            Self::Stock(_) => "stock_not_in_cards",
            Self::Contest(_) => "contest_not_in_cards",
            Self::Review(_) => "review_not_in_cards",
            Self::Avoided(_) => "word_ruled_out",
            Self::AdMarkLate(_) => "ad_mark_not_first",
        }
    }

    /// The words that made it.
    pub fn matched(&self) -> &str {
        match self {
            Self::Discount(m)
            | Self::Green(m)
            | Self::Price(m)
            | Self::Stock(m)
            | Self::Contest(m)
            | Self::Review(m)
            | Self::Avoided(m)
            | Self::AdMarkLate(m) => m,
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
/// That a stock runs out, folded: whole words, the last one with any ending.
const STOCK: &[&str] = &[
    "stoklarla sinirli",
    "stoklar tuken",
    "tukenmek uzere",
    "son adet",
    "son parca",
    "sinirli stok",
    "sinirli sayida",
    "selling out",
    "limited stock",
];
/// A prize draw, folded: whole words, the last one with any ending.
const CONTEST: &[&str] = &["cekilis", "hediye kazan", "giveaway", "sweepstake"];
/// What customers are said to think, folded: whole words, the last one with any ending.
const REVIEW: &[&str] = &[
    "musteri yorum",
    "musterimizin yorum",
    "musterilerimizin yorum",
    "musterimiz diyor",
    "musterimiz yazdi",
    "musterilerimiz diyor",
    "mutlu musteri",
    "memnun musteri",
    "5 yildiz",
    "bes yildiz",
    "customer review",
    "happy customer",
    "testimonial",
    "5 star",
    "five star",
];
/// How a sentence says that something is not done or not written, folded.
const RULED_OUT: &[&str] = &["kacin", "yasak", "never", "avoid"];
const NOT_DONE: &[&str] = &["maz", "mez", "mayiz", "meyiz", "mayin", "meyin"];
/// What is counted when stock runs out ("son 3 adet"), folded.
const PIECES: &[&str] = &["adet", "parca", "tane", "urun"];
/// How a price's currency is written, folded.
const CURRENCIES: &[&str] = &["tl", "try", "lira", "liraya", "liradan", "₺"];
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

/// The last pieces `text` counts down ("son 3 adet").
fn last_pieces(text: &[String]) -> Option<String> {
    text.windows(3)
        .find(|w| {
            w[0] == "son"
                && w[1].chars().all(|c| c.is_ascii_digit())
                && PIECES.iter().any(|p| w[2].starts_with(p))
        })
        .map(|w| w.join(" "))
}

/// The quoted parts of `text`.
fn quoted(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find(['"', '“', '”', '«']) {
        let open = &rest[at..];
        let inner = &open[open.chars().next().map_or(1, char::len_utf8)..];
        let Some(end) = inner.find(['"', '”', '“', '»']) else {
            break;
        };
        out.push(&inner[..end]);
        rest = &inner[end + inner[end..].chars().next().map_or(1, char::len_utf8)..];
    }
    out
}

/// The words `written` (what the business wrote: its cards, its prohibitions) rules out: the ones
/// quoted in a sentence that says they are avoided, forbidden or not used. What a parenthesis adds
/// is not read, and `name`, the business's own, is never one of them.
pub fn ruled_out(written: &str, name: &str) -> Vec<String> {
    let name = words(&turkish_fold(name)).concat();
    let mut out: Vec<String> = Vec::new();
    for line in written.lines() {
        let mut depth = 0u32;
        let plain: String = line
            .chars()
            .filter(|c| {
                match c {
                    '(' => depth += 1,
                    ')' => depth = depth.saturating_sub(1),
                    _ => return depth == 0,
                }
                false
            })
            .collect();
        for sentence in plain.split(['.', '!', '?']) {
            // What is quoted says nothing about the sentence around it.
            let mut around = sentence.to_owned();
            let named = quoted(sentence);
            for q in &named {
                around = around.replacen(q, " ", 1);
            }
            let around = words(&turkish_fold(&around));
            let says_no = around.iter().any(|w| {
                RULED_OUT.iter().any(|r| w.starts_with(r))
                    || NOT_DONE.iter().any(|n| w.ends_with(n))
            });
            if !says_no {
                continue;
            }
            for q in named {
                let phrase = words(&turkish_fold(q)).join(" ");
                if !phrase.is_empty() && phrase.replace(' ', "") != name && !out.contains(&phrase) {
                    out.push(phrase);
                }
            }
        }
    }
    out
}

/// Each of `avoided` ([`ruled_out`]) that `text` or `tags` write, as whole words.
#[must_use]
pub fn check_words(text: &str, tags: &[String], avoided: &[String]) -> Vec<ClaimRefusal> {
    let said = words(&turkish_fold(&format!("{text}\n{}", tags.join("\n")))).join(" ");
    let said = format!(" {said} ");
    avoided
        .iter()
        .filter(|a| said.contains(&format!(" {a} ")))
        .map(|found| ClaimRefusal::Avoided(found.clone()))
        .collect()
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

/// A number as it is compared: its digits, the thousands' marks and the decimals left out.
fn amount(part: &str) -> Option<String> {
    let part = part.trim_matches(|c: char| !c.is_ascii_digit());
    let whole = match part.rfind([',', '.']) {
        Some(at) if part.len() - at - 1 != 3 => &part[..at],
        _ => part,
    };
    let digits: String = whole.chars().filter(char::is_ascii_digit).collect();
    (!digits.is_empty()).then_some(digits)
}

/// The words of `text`, folded, a number apart from the currency written on it.
fn priced_words(text: &str) -> Vec<String> {
    let mut out = String::new();
    let mut before = ' ';
    for c in turkish_fold(text).chars() {
        if c == '₺' || (before.is_ascii_digit() && c.is_alphabetic()) {
            out.push(' ');
        }
        out.push(if matches!(c, '\'' | '’') { ' ' } else { c });
        if c == '₺' {
            out.push(' ');
        }
        before = c;
    }
    out.split_whitespace().map(str::to_owned).collect()
}

/// The prices `text` states ("2.750 TL", "₺2750", "2750 liraya").
fn prices(text: &str) -> Vec<String> {
    let parts = priced_words(text);
    let currency = |w: &str| {
        let w = w.trim_matches(|c: char| !c.is_alphanumeric() && c != '₺');
        CURRENCIES.contains(&w)
    };
    parts
        .iter()
        .enumerate()
        .filter(|(_, w)| currency(w))
        .filter_map(|(i, w)| {
            let before = i.checked_sub(1).and_then(|b| amount(&parts[b]));
            let after = || parts.get(i + 1).and_then(|p| amount(p));
            match w.as_str() {
                "₺" => after().or(before),
                _ => before,
            }
        })
        .collect()
}

/// Whether a post says that AI made what it shows ("yapay zekâ ile hazırlandı", `#AI`).
pub fn says_ai_made(text: &str, tags: &[String]) -> bool {
    let all = turkish_fold(&format!("{text}\n{}", tags.join(" ")));
    all.contains("yapay zek")
        || all.contains("yapayzek")
        || words(&all)
            .iter()
            .any(|w| matches!(w.as_str(), "ai" | "aı"))
}

/// Every claim of a post (its `text` and `tags`) that `backing`, what the business itself
/// wrote, does not make.
#[must_use]
pub fn check_claims(text: &str, tags: &[String], backing: &str) -> Vec<ClaimRefusal> {
    let mut refused = Vec::new();
    let all = format!("{text}\n{}", tags.join(" "));
    let said = words(&turkish_fold(&all));
    let known = words(&turkish_fold(backing));
    if let Some(found) = DISCOUNT.iter().find_map(|d| stands(&said, d)) {
        let backed = DISCOUNT.iter().any(|d| stands(&known, d).is_some());
        let written = percentages(backing);
        let stray = percentages(&all).into_iter().find(|p| !written.contains(p));
        if let Some(stray) = stray {
            refused.push(ClaimRefusal::Discount(format!("%{stray}")));
        } else if !backed {
            refused.push(ClaimRefusal::Discount(found));
        }
    }
    for claim in GREEN {
        if let Some(found) = stands(&said, claim)
            && stands(&known, claim).is_none()
        {
            refused.push(ClaimRefusal::Green(found));
        }
    }
    let stated = prices(&all);
    if !stated.is_empty() {
        let written: Vec<String> = priced_words(backing)
            .iter()
            .flat_map(|w| w.split(['-', '–', '/']))
            .filter_map(amount)
            .collect();
        if let Some(stray) = stated.into_iter().find(|p| !written.contains(p)) {
            refused.push(ClaimRefusal::Price(stray));
        }
    }
    for claim in STOCK {
        if let Some(found) = stands(&said, claim)
            && stands(&known, claim).is_none()
        {
            refused.push(ClaimRefusal::Stock(found));
        }
    }
    if let Some(found) = last_pieces(&said)
        && last_pieces(&known).as_ref() != Some(&found)
    {
        refused.push(ClaimRefusal::Stock(found));
    }
    for claim in CONTEST {
        if let Some(found) = stands(&said, claim)
            && stands(&known, claim).is_none()
        {
            refused.push(ClaimRefusal::Contest(found));
        }
    }
    let stars = |t: &str| t.contains("⭐⭐⭐") || t.contains("★★★");
    let praise = REVIEW
        .iter()
        .find_map(|c| stands(&said, c))
        .or_else(|| stars(&all).then(|| "⭐⭐⭐".to_owned()));
    if let Some(found) = praise
        && !stars(backing)
        && !REVIEW.iter().any(|c| stands(&known, c).is_some())
    {
        refused.push(ClaimRefusal::Review(found));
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
            refused.push(ClaimRefusal::AdMarkLate(mark));
        }
    }
    refused
}

#[cfg(test)]
mod tests {
    use super::*;

    fn says(text: &str, tags: &[&str], backing: &str) -> &'static str {
        let tags: Vec<String> = tags.iter().map(|t| (*t).to_owned()).collect();
        check_claims(text, &tags, backing)
            .first()
            .map_or("fine", |e| e.code())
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
    fn a_price_and_a_stock_running_out_stand_only_as_the_business_wrote_them() {
        let price = "price_not_in_cards";
        let card = "Figürler 2.750 – 15.000 TL arası. Magnet ₺450,00.";
        for fine in [
            "Fiyatı 2750 TL'den başlar",
            "2.750₺ ile",
            "15.000 liraya kadar",
            "₺450 magnet",
            "15 cm boyunda, 3 günde",
        ] {
            assert_eq!(says(fine, &[], card), "fine", "{fine}");
        }
        for stray in ["Yalnız 2.500 TL", "₺275", "2500TL"] {
            assert_eq!(says(stray, &[], card), price, "{stray}");
        }
        let stock = "stock_not_in_cards";
        assert_eq!(says("Stoklarla sınırlıdır!", &[], card), stock);
        assert_eq!(says("Tükenmek üzere", &[], card), stock);
        assert_eq!(
            says("Sınırlı sayıda", &[], "Her figür sınırlı sayıda basılır."),
            "fine"
        );
    }

    #[test]
    fn a_prize_draw_and_a_praise_stand_only_as_the_business_wrote_them() {
        let contest = "contest_not_in_cards";
        assert_eq!(says("Çekilişimize katıl!", &[], ""), contest);
        assert_eq!(says("Yeni figür", &["çekiliş"], ""), contest);
        let card = "Ocakta izinli bir çekiliş yapıyoruz.";
        assert_eq!(says("Çekilişimize katıl!", &[], card), "fine");
        let review = "review_not_in_cards";
        assert_eq!(says("Binlerce mutlu müşterimiz var", &[], ""), review);
        assert_eq!(says("⭐⭐⭐⭐⭐ bayıldım", &[], ""), review);
        let card = "Müşteri yorumu: \"Bayıldık\" ⭐⭐⭐⭐⭐";
        assert_eq!(says("⭐⭐⭐⭐⭐ Bayıldık", &[], card), "fine");
        assert_eq!(says("Müşterimiz için hazırladık", &[], ""), "fine");
    }

    #[test]
    fn a_word_the_business_rules_out_is_not_written() {
        let written = "Kaçınılacak sözler: \"illüstrasyon\"; \"reis\" gibi hitaplar (yalnız \
            \"eskiden\" geçti); marka adı \"Acme\" yazılır.\nKullanılan sözler: \"hikâye\".\n\
            “En ucuz” denmez.\n\"Sınırlı\" diyebilirsin.";
        let avoided = ruled_out(written, "ACME");
        assert_eq!(avoided, ["illustrasyon", "reis", "en ucuz"]);
        let code = |text: &str, tags: &[String]| {
            check_words(text, tags, &avoided)
                .first()
                .map_or("fine", |e| e.code())
        };
        assert_eq!(code("Bir illüstrasyon, bir anı", &[]), "word_ruled_out");
        assert_eq!(code("Yeni", &["reis".into()]), "word_ruled_out");
        assert_eq!(code("Şehrin en ucuz figürü", &[]), "word_ruled_out");
        assert_eq!(code("Reisler hikâyesi, ucuz değil", &[]), "fine");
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
