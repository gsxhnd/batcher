use cpui::Locale;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lang {
    Zh,
    En,
}

impl Lang {
    pub fn code(self) -> &'static str {
        match self {
            Lang::Zh => "zh",
            Lang::En => "en",
        }
    }

    pub fn from_code(code: &str) -> Self {
        if code.eq_ignore_ascii_case("en") {
            Lang::En
        } else {
            Lang::Zh
        }
    }

    #[allow(dead_code)]
    pub fn toggle(self) -> Self {
        match self {
            Lang::Zh => Lang::En,
            Lang::En => Lang::Zh,
        }
    }

    pub fn locale(self) -> Locale {
        match self {
            Lang::Zh => Locale::zh_cn(),
            Lang::En => Locale::en(),
        }
    }
}

pub fn tr(lang: Lang, zh: &'static str, en: &'static str) -> &'static str {
    match lang {
        Lang::Zh => zh,
        Lang::En => en,
    }
}

#[macro_export]
macro_rules! tf {
    ($lang:expr, $zh:literal, $en:literal) => {{
        match $lang {
            $crate::i18n::Lang::Zh => format!($zh),
            $crate::i18n::Lang::En => format!($en),
        }
    }};
    ($lang:expr, $zh:literal, $en:literal, $($arg:expr),+ $(,)?) => {{
        match $lang {
            $crate::i18n::Lang::Zh => format!($zh, $($arg),+),
            $crate::i18n::Lang::En => format!($en, $($arg),+),
        }
    }};
}
