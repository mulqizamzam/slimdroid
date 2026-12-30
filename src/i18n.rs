use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Language {
    #[default]
    Id,
    En,
}

impl Language {
    pub fn code(self) -> &'static str {
        match self {
            Self::Id => "ID",
            Self::En => "EN",
        }
    }

    pub fn toggle(self) -> Self {
        match self {
            Self::Id => Self::En,
            Self::En => Self::Id,
        }
    }
}

/// Concise bilingual translation helper (`tr(lang, "Indonesian", "English")`).
#[inline]
pub fn tr<'a>(lang: Language, id: &'a str, en: &'a str) -> &'a str {
    match lang {
        Language::Id => id,
        Language::En => en,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn language_toggle_and_tr_work() {
        assert_eq!(tr(Language::Id, "Halo", "Hello"), "Halo");
        assert_eq!(tr(Language::En, "Halo", "Hello"), "Hello");
        assert_eq!(Language::Id.toggle(), Language::En);
        assert_eq!(Language::En.toggle(), Language::Id);
    }
}
