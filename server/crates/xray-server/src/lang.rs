//! User-facing phrases, from lang/language.toml (every language, embedded at build time by
//! build.rs).
//!
//! `t("verdict.title.lock")` returns a phrase in the current language; `tf!("key", n = 3, who =
//! name)` fills its `{n}` and `{who}` placeholders. Format numbers before passing them
//! (`format!("{x:.1}")`). The language is one for the whole server (Settings › Display, kept in the
//! server settings file); a change applies to every phrase made after it. A key missing from the
//! file is a bug: the unit test below finds every key the code uses.

use std::collections::HashMap;
use std::sync::LazyLock;
use std::sync::atomic::{AtomicUsize, Ordering};

#[derive(serde::Deserialize)]
struct Embedded {
    languages: Vec<Language>,
    text: HashMap<String, HashMap<String, String>>,
}

#[derive(serde::Deserialize, serde::Serialize, Clone, Debug)]
pub struct Language {
    pub code: String,
    pub name: String,
}

static ALL: LazyLock<Embedded> = LazyLock::new(|| {
    let mut all: Embedded = serde_json::from_str(include_str!(concat!(env!("OUT_DIR"), "/lang.json"))).expect("lang.json");
    if let Some(extra) = EXTRA.get() {
        let more: Embedded = serde_json::from_str(extra).expect("addon lang.json");
        for (code, text) in more.text {
            all.text.entry(code).or_default().extend(text);
        }
    }
    all
});
/// An addon's phrases (the same layout), merged over the server's.
static EXTRA: std::sync::OnceLock<&'static str> = std::sync::OnceLock::new();

/// Adds an addon's phrases; call before any phrase is used.
pub fn extend(json: &'static str) {
    let _ = EXTRA.set(json);
}
/// Index into ALL.languages of the language in use.
static CUR: AtomicUsize = AtomicUsize::new(0);

fn map() -> &'static HashMap<String, String> {
    let l = &ALL.languages[CUR.load(Ordering::Relaxed).min(ALL.languages.len() - 1)];
    &ALL.text[&l.code]
}

pub fn t(key: &str) -> &'static str {
    match map().get(key) {
        Some(s) => s.as_str(),
        None => {
            debug_assert!(false, "missing lang key {key}");
            Box::leak(key.to_string().into_boxed_str())
        }
    }
}

/// The languages in the file, the default first.
pub fn languages() -> &'static [Language] {
    &ALL.languages
}

/// The code of the language in use.
pub fn current() -> &'static str {
    &ALL.languages[CUR.load(Ordering::Relaxed).min(ALL.languages.len() - 1)].code
}

/// Switches every phrase made from now on to `code`; false when the file has no such language.
pub fn set(code: &str) -> bool {
    match ALL.languages.iter().position(|l| l.code == code) {
        Some(i) => {
            CUR.store(i, Ordering::Relaxed);
            true
        }
        None => false,
    }
}

/// /lang.js: the language list, the current code and its phrases.
pub fn script() -> String {
    format!(
        "window.LANGS={};window.LANG_CUR={};window.LANG={};\n",
        serde_json::to_string(&ALL.languages).unwrap(),
        serde_json::to_string(current()).unwrap(),
        serde_json::to_string(map()).unwrap()
    )
}

/// Whether a phrase exists (tests of the server and its addons).
pub fn has(key: &str) -> bool {
    map().contains_key(key)
}

pub fn fill(key: &str, args: &[(&str, &dyn std::fmt::Display)]) -> String {
    let mut s = t(key).to_string();
    for (name, v) in args {
        s = s.replace(&format!("{{{name}}}"), &v.to_string());
    }
    s
}

#[macro_export]
macro_rules! tf {
    ($key:expr $(, $name:ident = $val:expr)* $(,)?) => {
        $crate::lang::fill($key, &[$((stringify!($name), &$val as &dyn std::fmt::Display)),*])
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Literal keys in the server and the web scripts.
    fn used_keys() -> Vec<(String, String)> {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let mut files = Vec::new();
        fn rs(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
            for e in std::fs::read_dir(dir).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    rs(&p, out);
                } else if p.extension().is_some_and(|x| x == "rs") {
                    out.push(p);
                }
            }
        }
        rs(&root.join("src"), &mut files);
        files.retain(|f| !f.ends_with("lang.rs"));
        for f in ["app.js", "sess.js", "login.js", "index.html", "login.html"] {
            files.push(root.join("../../web").join(f));
        }
        let mut keys = Vec::new();
        for f in files {
            let text = std::fs::read_to_string(&f).unwrap();
            for pat in ["t(\"", "tf!(\"", "L('", "L(\"", "data-l=\"", "data-lh=\"", "data-lt=\"", "data-la=\"", "data-lp=\""] {
                let mut rest = text.as_str();
                while let Some(i) = rest.find(pat) {
                    let prev = rest[..i].chars().next_back();
                    rest = &rest[i + pat.len()..];
                    if prev.is_some_and(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.') {
                        continue;
                    }
                    let end = rest.find(['"', '\'']).unwrap_or(0);
                    let k = &rest[..end];
                    if !k.is_empty() && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_') && k.contains('.') && !k.ends_with('_') {
                        keys.push((f.display().to_string(), k.to_string()));
                    }
                }
            }
        }
        keys
    }

    #[test]
    fn every_used_key_exists() {
        let missing: Vec<_> = used_keys().into_iter().filter(|(_, k)| !has(k)).collect();
        assert!(missing.is_empty(), "keys missing from lang/language.toml: {missing:#?}");
    }

    #[test]
    fn languages_switch_and_script() {
        assert!(!languages().is_empty());
        let d = languages()[0].code.clone();
        assert!(!set("no-such-language"));
        assert!(set(&d));
        assert_eq!(current(), d);
        let js = script();
        assert!(js.contains("window.LANGS=") && js.contains("window.LANG_CUR=") && js.contains("\"cov.sampler\""));
    }

    #[test]
    fn fill_replaces_placeholders() {
        assert!(fill("cov.sampler", &[("ms", &50)]).contains("50ms"));
    }

    /// Every `name = …` passed to tf! appears as {name} in the phrase, and the phrase has no
    /// placeholder left unfilled.
    #[test]
    fn tf_placeholders_match() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut files = Vec::new();
        fn rs(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
            for e in std::fs::read_dir(dir).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    rs(&p, out);
                } else if p.extension().is_some_and(|x| x == "rs") && !p.ends_with("lang.rs") {
                    out.push(p);
                }
            }
        }
        rs(&root, &mut files);
        let mut bad = Vec::new();
        for f in files {
            let text = std::fs::read_to_string(&f).unwrap();
            let mut rest = text.as_str();
            while let Some(i) = rest.find("tf!(\"") {
                rest = &rest[i + 5..];
                let key = &rest[..rest.find('"').unwrap()];
                // The macro's arguments: up to the matching ')'.
                let (mut depth, mut end) = (1, 0);
                for (j, c) in rest.char_indices() {
                    match c {
                        '(' | '[' | '{' => depth += 1,
                        ')' | ']' | '}' => {
                            depth -= 1;
                            if depth == 0 {
                                end = j;
                                break;
                            }
                        }
                        _ => {}
                    }
                }
                let args = &rest[..end];
                let phrase = t(key);
                let mut names = Vec::new();
                let (mut d, mut start) = (0, 0);
                for (j, c) in args.char_indices() {
                    match c {
                        '(' | '[' | '{' => d += 1,
                        ')' | ']' | '}' => d -= 1,
                        ',' if d == 0 => {
                            names.push(args[start..j].trim().to_string());
                            start = j + 1;
                        }
                        _ => {}
                    }
                }
                names.push(args[start..].trim().to_string());
                let names: Vec<String> =
                    names.iter().skip(1).filter_map(|a| a.split_once('=').map(|(n, _)| n.trim().to_string())).collect();
                for n in &names {
                    if !phrase.contains(&format!("{{{n}}}")) {
                        bad.push(format!("{key}: {{{n}}} not in phrase"));
                    }
                }
                let mut p = phrase;
                while let Some(i) = p.find('{') {
                    let Some(j) = p[i..].find('}') else { break };
                    let n = &p[i + 1..i + j];
                    if !n.is_empty() && n.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') && !names.iter().any(|x| x == n) {
                        bad.push(format!("{key}: {{{n}}} is never filled"));
                    }
                    p = &p[i + j..];
                }
            }
        }
        assert!(bad.is_empty(), "{bad:#?}");
    }
}
