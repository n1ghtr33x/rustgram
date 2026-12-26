//! Colours for blocks of code: comments, strings, numbers and common words.

use crate::kit::theme::c;
use gpui::Hsla;
use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Token {
    Comment,
    Text,
    Number,
    Word,
}

impl Token {
    pub fn color(self, usual: Hsla) -> Hsla {
        match self {
            Self::Comment => usual.opacity(0.55),
            Self::Text => c("historyPeer2NameFg"),
            Self::Number => c("historyPeer3NameFg"),
            Self::Word => c("historyPeer8NameFg"),
        }
    }
}

/// How a family of languages looks.
struct Family {
    names: &'static [&'static str],
    /// What begins a comment until the end of the line
    line: &'static [&'static str],
    block: Option<(&'static str, &'static str)>,
    quotes: &'static str,
    words: &'static str,
}

const FAMILIES: [Family; 7] = [
    Family {
        names: &["rust", "rs"],
        line: &["//"],
        block: Some(("/*", "*/")),
        quotes: "\"",
        words: "as async await break const continue crate dyn else enum extern false fn for if impl in \
                let loop match mod move mut pub ref return self Self static struct super trait true \
                type unsafe use where while",
    },
    Family {
        names: &[
            "c", "cpp", "c++", "h", "hpp", "cs", "csharp", "c#", "java", "kotlin", "kt", "swift", "go",
            "js", "javascript", "ts", "typescript", "jsx", "tsx", "php", "dart", "scala", "css", "scss",
        ],
        line: &["//"],
        block: Some(("/*", "*/")),
        quotes: "\"'`",
        words: "abstract as async await auto bool boolean break byte case catch char class const \
                constexpr continue default defer delete do double echo else enum export extends extern \
                false final finally float for foreach from fun func function get if implements import in \
                include instanceof int interface internal is let long map namespace new nil null nullptr \
                object of operator override package private protected public range return set short \
                signed sizeof static string struct super switch template this throw throws true try type \
                typedef typename typeof undefined union unsigned using val var virtual void when while yield",
    },
    Family {
        names: &["python", "py"],
        line: &["#"],
        block: None,
        quotes: "\"'",
        words: "and as assert async await break class continue def del elif else except False finally for \
                from global if import in is lambda None nonlocal not or pass raise return self True try \
                while with yield match case",
    },
    Family {
        names: &["bash", "sh", "shell", "zsh", "powershell", "ps1", "ruby", "rb", "perl", "r", "docker", "dockerfile", "makefile"],
        line: &["#"],
        block: None,
        quotes: "\"'",
        words: "begin case class def do done elif else elseif end esac export false fi for foreach function if \
                in local module nil param require return self source then true unless until while \
                FROM RUN CMD COPY ENV WORKDIR",
    },
    Family {
        names: &["yaml", "yml", "toml", "ini", "json", "conf"],
        line: &["#", ";"],
        block: None,
        quotes: "\"'",
        words: "true false null yes no",
    },
    Family {
        names: &["sql", "lua", "haskell", "hs"],
        line: &["--"],
        block: None,
        quotes: "\"'",
        words: "add all alter and as asc between by case create delete desc distinct do drop else elseif end \
                exists false for from function group having if in index inner insert into is join key left \
                let like limit local nil not null on or order outer primary repeat return right select \
                set table then true union until update values when where while \
                ADD ALL ALTER AND AS ASC BETWEEN BY CASE CREATE DELETE DESC DISTINCT DROP ELSE END EXISTS \
                FROM GROUP HAVING IF IN INDEX INNER INSERT INTO IS JOIN KEY LEFT LIKE LIMIT NOT NULL ON OR \
                ORDER OUTER PRIMARY RIGHT SELECT SET TABLE THEN UNION UPDATE VALUES WHEN WHERE",
    },
    Family {
        names: &["html", "xml", "svg", "vue"],
        line: &[],
        block: Some(("<!--", "-->")),
        quotes: "\"",
        words: "",
    },
];

/// The coloured parts of a code, in order. Nothing for unknown languages.
pub fn tokens(code: &str, language: &str) -> Vec<(Range<usize>, Token)> {
    let language = language.trim().to_lowercase();
    let Some(family) = FAMILIES.iter().find(|family| family.names.contains(&language.as_str())) else {
        return Vec::new();
    };
    let part = |ch: char| ch.is_alphanumeric() || ch == '_';
    let mut found = Vec::new();
    let mut at = 0;
    while let Some(ch) = code[at..].chars().next() {
        let rest = &code[at..];
        let line = rest.find('\n').unwrap_or(rest.len());
        let (len, token) = if family.line.iter().any(|mark| rest.starts_with(mark)) {
            (line, Some(Token::Comment))
        } else if let Some((from, to)) = family.block.filter(|(from, _)| rest.starts_with(from)) {
            let len = rest[from.len()..].find(to).map_or(rest.len(), |end| from.len() + end + to.len());
            (len, Some(Token::Comment))
        } else if family.quotes.contains(ch) {
            (quoted(rest, ch), Some(Token::Text))
        } else if part(ch) {
            let len = rest.find(|ch| !part(ch)).unwrap_or(rest.len());
            let token = if ch.is_ascii_digit() {
                Some(Token::Number)
            } else {
                family.words.split_whitespace().any(|word| word == &rest[..len]).then_some(Token::Word)
            };
            (len, token)
        } else {
            (ch.len_utf8(), None)
        };
        if let Some(token) = token {
            found.push((at..at + len, token));
        }
        at += len;
    }
    found
}

/// The length of a string with its quotes; one that never ends takes its line.
fn quoted(rest: &str, quote: char) -> usize {
    let mut escaped = false;
    for (at, ch) in rest.char_indices().skip(1) {
        match ch {
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            '\n' if quote != '`' => return at,
            _ if ch == quote => return at + 1,
            _ => {}
        }
    }
    rest.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parts(code: &'static str, language: &str) -> Vec<(&'static str, Token)> {
        tokens(code, language).into_iter().map(|(range, token)| (&code[range], token)).collect()
    }

    #[test]
    fn code_is_taken_apart() {
        assert_eq!(
            parts("let x = 42; // ой\nprint(\"а\\\"б\")", "Rust"),
            [
                ("let", Token::Word),
                ("42", Token::Number),
                ("// ой", Token::Comment),
                ("\"а\\\"б\"", Token::Text),
            ]
        );
        assert_eq!(parts("letter = 'a", "python"), [("'a", Token::Text)]);
        assert_eq!(parts("a /* b", "c"), [("/* b", Token::Comment)]);
        assert!(parts("let 1", "").is_empty());
        assert!(parts("let 1", "klingon").is_empty());
    }
}
