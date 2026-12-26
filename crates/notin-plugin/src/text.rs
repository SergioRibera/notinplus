//! Matching that ignores case and accents, with excerpts, for plugin
//! search.

/// Text folded to lower case without accents, remembering where each folded byte came
/// from so matches map back to the original.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Folded<'a> {
    original: &'a str,
    lower: String,
    /// `origin[i]` = byte offset in `original` of the char that produced
    /// folded byte `i`; one extra entry for the end.
    origin: Vec<usize>,
}

impl<'a> Folded<'a> {
    #[must_use]
    pub fn new(original: &'a str) -> Self {
        let mut lower = String::with_capacity(original.len());
        let mut origin = Vec::with_capacity(original.len() + 1);
        for (at, ch) in original.char_indices() {
            for ch_lower in ch.to_lowercase() {
                let before = lower.len();
                lower.push(plain(ch_lower));
                origin.extend(std::iter::repeat_n(at, lower.len() - before));
            }
        }
        origin.push(original.len());
        Self {
            original,
            lower,
            origin,
        }
    }

    /// Byte range in the original text of the first match of an
    /// already [`fold`]ed `needle`.
    #[must_use]
    pub fn find(&self, needle: &str) -> Option<(usize, usize)> {
        if needle.is_empty() {
            return None;
        }
        let at = self.lower.find(needle)?;
        let end = at + needle.len();
        Some((self.origin[at], self.origin[end]))
    }

    /// The match with up to `context` characters on each side, white
    /// space collapsed and ellipses where it was cut.
    #[must_use]
    pub fn excerpt(&self, needle: &str, context: usize) -> Option<String> {
        let (start, end) = self.find(needle)?;
        let before = &self.original[..start];
        let after = &self.original[end..];
        let from = before
            .char_indices()
            .rev()
            .take(context)
            .last()
            .map_or(start, |(i, _)| i);
        let to = after
            .char_indices()
            .nth(context)
            .map_or(self.original.len(), |(i, _)| end + i);
        let piece = self.original[from..to]
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        Some(format!(
            "{}{piece}{}",
            if from > 0 { "…" } else { "" },
            if to < self.original.len() { "…" } else { "" }
        ))
    }
}

/// `text` in lower case without accents, the form [`Folded::find`] expects.
#[must_use]
pub fn fold(text: &str) -> String {
    text.chars()
        .flat_map(char::to_lowercase)
        .map(plain)
        .collect()
}

/// Byte ranges of `text` that say `query`, ignoring case, accents and how
/// words are spaced or broken into lines. They never overlap.
#[must_use]
pub fn find_all(text: &str, query: &str) -> Vec<std::ops::Range<usize>> {
    let needle = spaced(query.trim()).0;
    if needle.is_empty() {
        return Vec::new();
    }
    let (folded, origin) = spaced(text);
    folded
        .match_indices(&needle)
        .map(|(at, found)| {
            let last = at + found.len() - 1;
            // Up to the end of the character the last byte came from.
            let end = text[origin[last]..]
                .chars()
                .next()
                .map_or(text.len(), |c| origin[last] + c.len_utf8());
            origin[at]..end
        })
        .collect()
}

/// `text` folded, each run of white space as one space, and where in
/// `text` each byte came from.
fn spaced(text: &str) -> (String, Vec<usize>) {
    let mut folded = String::with_capacity(text.len());
    let mut origin = Vec::with_capacity(text.len());
    for (at, ch) in text.char_indices() {
        if ch.is_whitespace() {
            if !folded.ends_with(' ') {
                folded.push(' ');
                origin.push(at);
            }
            continue;
        }
        for lower in ch.to_lowercase() {
            let before = folded.len();
            folded.push(plain(lower));
            origin.extend(std::iter::repeat_n(at, folded.len() - before));
        }
    }
    (folded, origin)
}

/// A lower-case letter without its accent.
const fn plain(ch: char) -> char {
    match ch {
        'á' | 'à' | 'ä' | 'â' | 'ã' | 'å' => 'a',
        'é' | 'è' | 'ë' | 'ê' => 'e',
        'í' | 'ì' | 'ï' | 'î' => 'i',
        'ó' | 'ò' | 'ö' | 'ô' | 'õ' => 'o',
        'ú' | 'ù' | 'ü' | 'û' => 'u',
        'ñ' => 'n',
        'ç' => 'c',
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::{Folded, find_all, fold};

    #[test]
    fn every_place_is_found_across_lines_and_accents() {
        let text = "Alta  PRESIÓN; la alta\r\npresion baja. İalta presión€";
        let found: Vec<&str> = find_all(text, " alta presión ")
            .into_iter()
            .map(|range| &text[range])
            .collect();
        assert_eq!(found, ["Alta  PRESIÓN", "alta\r\npresion", "alta presión"]);
        assert_eq!(find_all("aaaa", "aa").len(), 2);
        assert_eq!(find_all("cuesta 3€", "3€").first(), Some(&(7..11)));
        assert_eq!(find_all(text, "  ").len(), 0);
        assert_eq!(find_all("", "a").len(), 0);
    }

    #[test]
    fn matches_map_back_to_the_original() {
        let text = "Ninguna CONDENACIÓN hay";
        let folded = Folded::new(text);
        let (start, end) = folded.find(&fold("condenación")).expect("match");
        assert_eq!(&text[start..end], "CONDENACIÓN");
    }

    #[test]
    fn accents_do_not_matter_either_way() {
        let text = "Génesis y éxodo";
        let folded = Folded::new(text);
        let (start, end) = folded.find(&fold("GENESIS")).expect("match");
        assert_eq!(&text[start..end], "Génesis");
        assert!(folded.find(&fold("exodo")).is_some());
    }

    #[test]
    fn excerpt_cuts_with_ellipses() {
        let text = "uno dos tres cuatro cinco seis siete";
        let folded = Folded::new(text);
        assert_eq!(
            folded.excerpt("cuatro", 4).as_deref(),
            Some("…res cuatro cin…")
        );
        assert_eq!(folded.excerpt("uno", 100).as_deref(), Some(text));
        assert_eq!(folded.excerpt("ocho", 4), None);
    }
}
