/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/27 05:43:48.693601
+ Revised: 	2026/12/27 05:43:48.693601
*/

//! What the public page says, in the languages the server knows.

/// Its words in one language.
#[derive(Debug, PartialEq, Eq)]
pub struct Words {
    /// The language's code.
    pub language: &'static str,
    pub film: &'static str,
    pub series: &'static str,
    pub book: &'static str,
    /// The button that leads to the app.
    pub get: &'static str,
    /// What Renar is.
    pub about: &'static str,
    /// Instead of a title that isn't there.
    pub missing: &'static str,
}

const ENGLISH: Words = Words {
    language: "en",
    film: "Film",
    series: "Series",
    book: "Book",
    get: "Get Renar",
    about: "Your films, shows & books in one place",
    missing: "This title isn't on Renar",
};

/// Portuguese is written so that it reads right in Portugal and in Brazil.
const OTHERS: [Words; 4] = [
    Words {
        language: "gl",
        film: "Filme",
        series: "Serie",
        book: "Libro",
        get: "Obter Renar",
        about: "Os teus filmes, series e libros nun só lugar",
        missing: "Este título non está en Renar",
    },
    Words {
        language: "pt",
        film: "Filme",
        series: "Série",
        book: "Livro",
        get: "Obter o Renar",
        about: "Os seus filmes, séries e livros em um só lugar",
        missing: "Este título não está no Renar",
    },
    Words {
        language: "es",
        film: "Película",
        series: "Serie",
        book: "Libro",
        get: "Obtener Renar",
        about: "Tus películas, series y libros en un solo lugar",
        missing: "Este título no está en Renar",
    },
    Words {
        language: "eo",
        film: "Filmo",
        series: "Serio",
        book: "Libro",
        get: "Akiri Renar",
        about: "Viaj filmoj, serioj kaj libroj en unu loko",
        missing: "Ĉi tiu titolo ne estas en Renar",
    },
];

impl Words {
    /// Those of a language, or the English ones.
    pub fn of(language: &str) -> &'static Self {
        let known = OTHERS.iter().find(|words| words.language == language);
        known.unwrap_or(&ENGLISH)
    }
}

/// The first language of an `Accept-Language` that the page speaks. A browser sends the favourite one first.
pub fn preferred(asked: &str) -> &'static str {
    let mut tags = asked.split(',').map(|tag| {
        let tag = tag.split([';', '-']).next().unwrap_or_default();
        tag.trim().to_ascii_lowercase()
    });
    let known = |tag: String| {
        let words = Words::of(&tag);
        (words.language == tag).then_some(words.language)
    };
    tags.find_map(known).unwrap_or(ENGLISH.language)
}

#[cfg(test)]
mod tests {
    use renar_model_titles::LANGUAGES;

    use super::{Words, preferred};

    #[test]
    fn every_language_of_the_server_has_words() {
        for language in LANGUAGES {
            assert_eq!(Words::of(language).language, language);
        }
        assert_eq!(Words::of("fr").language, "en");
    }

    #[test]
    fn the_favourite_language_it_speaks_wins() {
        let asked = [
            "gl-ES,gl;q=0.9,es;q=0.8",
            "fr-FR, PT-br;q=0.8, en;q=0.5",
            "en-GB,es",
            "fr",
            "",
        ];
        assert_eq!(asked.map(preferred), ["gl", "pt", "en", "en", "en"]);
    }
}
