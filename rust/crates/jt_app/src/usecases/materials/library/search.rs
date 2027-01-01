//! Finding a file by what it is called, shows, says or was filmed for: every word asked for has to
//! be found, whatever its case, Turkish letters or ending ("kediler" finds "kedi").
use crate::ports::materials::MaterialIntelligence;
use jt_studio::Material;

/// The fewest letters of a stored word a longer asked word may start with to count as it.
const STEM: usize = 4;

/// `text` in plain lower case Latin letters, its words apart by one space.
fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars().flat_map(char::to_lowercase) {
        match c {
            'ı' => out.push('i'),
            'ş' => out.push('s'),
            'ğ' => out.push('g'),
            'ç' => out.push('c'),
            'ö' => out.push('o'),
            'ü' | 'û' => out.push('u'),
            'â' => out.push('a'),
            'î' => out.push('i'),
            // What `İ` leaves behind in lower case.
            '\u{307}' => {}
            c if c.is_alphanumeric() => out.push(c),
            _ if out.ends_with(' ') => {}
            _ => out.push(' '),
        }
    }
    out.trim().to_owned()
}

/// The words of a search; empty when it asks for nothing.
pub(super) fn terms(q: &str) -> Vec<String> {
    plain(q)
        .split(' ')
        .filter(|w| !w.is_empty())
        .take(12)
        .map(str::to_owned)
        .collect()
}

/// How well `terms` fit the material: `None` when one of them is nowhere, higher is closer. Its
/// name, labels and collection count more than what is seen or heard in it.
pub(super) fn fit(
    terms: &[String],
    m: &Material,
    seen: Option<&MaterialIntelligence>,
    asked_for: Option<&str>,
) -> Option<u32> {
    let labels: Vec<&str> = m.tags.labels.iter().map(String::as_str).collect();
    let names = plain(&format!(
        "{} {} {}",
        m.title,
        labels.join(" "),
        seen.and_then(|i| i.group_name.as_deref()).unwrap_or("")
    ));
    let mut rest = String::new();
    if let Some(i) = seen {
        rest.push_str(&i.description);
        rest.push(' ');
        rest.push_str(i.alt_text.as_deref().unwrap_or(""));
        for line in i.transcript.iter().flat_map(|t| &t.segments) {
            rest.push(' ');
            rest.push_str(&line.text);
        }
    }
    rest.push(' ');
    rest.push_str(asked_for.unwrap_or(""));
    rest.push(' ');
    rest.push_str(m.reference.as_deref().unwrap_or(""));
    if let Some(x) = &m.rights {
        rest.push(' ');
        rest.push_str(&x.given_by);
    }
    let rest = plain(&rest);
    let mut score = 0;
    for t in terms {
        score += if has(&names, t) {
            3
        } else if has(&rest, t) {
            1
        } else {
            return None;
        };
    }
    Some(score)
}

fn has(text: &str, term: &str) -> bool {
    text.split(' ').any(|word| {
        word.starts_with(term)
            || (term.len() >= STEM && word.contains(term))
            || (word.len() >= STEM && term.starts_with(word))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_are_found_whatever_their_case_letters_or_ending() {
        let text = plain("Boyanmış KEDİ figürü, ÇİÇEKLİ kaide");
        for asked in ["kediler", "boyanmis", "Figür", "çiçek", "kaide"] {
            assert!(terms(asked).iter().all(|t| has(&text, t)), "{asked}");
        }
        assert!(!has(&text, "kopek"));
        assert!(terms("  ,. ").is_empty());
    }
}
