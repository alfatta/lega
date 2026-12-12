//! Detects the operating system's display language.

use crate::domain::preferences::Language;

/// The OS language mapped to a supported [`Language`]: Indonesian when the
/// primary system language is Indonesian, English otherwise.
pub fn system_language() -> Language {
    sys_locale::get_locale()
        .map(|tag| language_from_tag(&tag))
        .unwrap_or(Language::English)
}

/// Maps a locale tag to a language. "id-ID", "id" and the legacy "in_ID"
/// mean Indonesian; anything else means English.
fn language_from_tag(tag: &str) -> Language {
    let primary = tag
        .split(['-', '_', '.', '@'])
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    if primary == "id" || primary == "in" {
        Language::Indonesian
    } else {
        Language::English
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locale_tags() {
        assert_eq!(language_from_tag("id-ID"), Language::Indonesian);
        assert_eq!(language_from_tag("id"), Language::Indonesian);
        assert_eq!(language_from_tag("in_ID"), Language::Indonesian);
        assert_eq!(language_from_tag("en-US"), Language::English);
        assert_eq!(language_from_tag("en-ID"), Language::English);
        assert_eq!(language_from_tag("ja-JP"), Language::English);
        assert_eq!(language_from_tag(""), Language::English);
    }
}
