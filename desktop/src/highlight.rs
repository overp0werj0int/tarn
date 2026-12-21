//! Code colours for the reader (PAGE-49 to PAGE-53): `limn-hl` zero-dependency synchronous
//! lexers mapped onto the KSyntaxHighlighting style names omarky colours (`roles::Style`).
//! Results are cached per language and code, so a redraw lexes nothing.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;

use limn::{Grammar, TokenKind};

use crate::roles::Style;

/// A fence's language name to a `limn` grammar, by omarky's aliases (PAGE-52) and then limn's own
/// registry. Plain text returns `None`.
pub fn lang(name: &str) -> Option<&'static Grammar> {
    let n = name.trim().to_ascii_lowercase();
    if n.is_empty() {
        return None;
    }
    let n = match n.as_str() {
        "sh" | "shell" | "console" => "bash",
        "math" | "tex" => "tex",
        "latex" => "tex",
        "jsonc" => "json",
        "patch" => "diff",
        other => other,
    };
    limn::lang::all().lookup(n).filter(|g| g.name() != "plain")
}

/// One `limn` semantic token kind to a Tarn style (PAGE-50).
pub fn style(kind: TokenKind) -> Style {
    use Style::*;
    match kind {
        TokenKind::Plain => Normal,
        TokenKind::Keyword => Keyword,
        TokenKind::Type => DataType,
        TokenKind::Constant => Constant,
        TokenKind::Number => DecVal,
        TokenKind::String => String,
        TokenKind::Escape => SpecialChar,
        TokenKind::Comment => Comment,
        TokenKind::Func => Function,
        TokenKind::Variable => Normal,
        TokenKind::Property => Attribute,
        TokenKind::Operator => Operator,
        TokenKind::Punctuation => Normal,
        TokenKind::Section => Preprocessor,
        TokenKind::Inserted => VerbatimString,
        TokenKind::Deleted => Error,
        TokenKind::Error => Error,
    }
}

type Spans = Rc<[(Range<usize>, Style)]>;
type CacheMap = HashMap<&'static str, HashMap<String, Spans>>;
type Cache = (usize, CacheMap);

thread_local! {
    static CACHE: RefCell<Cache> = RefCell::new((0, HashMap::new()));
}

/// The styled ranges of `code` in fence language `name`, or none when no grammar knows it
/// (PAGE-53): such code is plain text in the text colour.
pub fn highlight(name: &str, code: &str) -> Spans {
    let Some(g) = lang(name) else { return Rc::from(Vec::new()) };
    let lname = g.name();
    if let Some(hit) = CACHE.with(|c| c.borrow().1.get(lname).and_then(|m| m.get(code)).cloned()) {
        return hit;
    }
    let reg = limn::lang::all();
    let mut out = Vec::new();
    limn::each_token(code, Some(g), Some(reg), |tok| {
        let st = style(tok.kind);
        if st != Style::Normal && tok.start < tok.end {
            out.push((tok.start as usize..tok.end as usize, st));
        }
    });
    let out: Spans = Rc::from(out);
    CACHE.with(|c| {
        let mut c = c.borrow_mut();
        // Notes come and go; a bounded cache is enough to keep redraws free.
        if c.0 > 512 {
            c.1.clear();
            c.0 = 0;
        }
        c.1.entry(lname).or_default().insert(code.to_string(), out.clone());
        c.0 += 1;
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_52_aliases() {
        for (alias, name) in [
            ("sh", "bash"),
            ("console", "bash"),
            ("js", "javascript"),
            ("ts", "typescript"),
            ("py", "python"),
            ("rs", "rust"),
            ("yml", "yaml"),
            ("jsonc", "json"),
            ("cpp", "c++"),
            ("tex", "latex"),
        ] {
            assert_eq!(lang(alias).map(Grammar::name), lang(name).map(Grammar::name), "{alias}");
            assert!(lang(alias).is_some(), "{alias} has a lexer");
        }
        assert!(lang("klingon").is_none() && lang("").is_none());
    }

    #[test]
    fn page_50_rust_tokens_get_ksh_styles() {
        let code = "// note\nfn main() { let x = \"s\"; return 42; }";
        let got = highlight("rust", code);
        let at = |s: &str| got.iter().find(|(r, _)| code[r.clone()].trim_end() == s).map(|x| x.1);
        assert_eq!(at("// note"), Some(Style::Comment));
        assert_eq!(at("\"s\""), Some(Style::String));
        assert_eq!(at("42"), Some(Style::DecVal));
        assert!(matches!(at("fn"), Some(Style::Keyword | Style::ControlFlow)));
        assert!(matches!(at("return"), Some(Style::Keyword | Style::ControlFlow)));
        assert!(highlight("klingon", code).is_empty());
    }
}
