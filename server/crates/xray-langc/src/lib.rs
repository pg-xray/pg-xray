//! Build-time compiler of the phrase files (lang/*.toml) shared by the server and its addons.
//!
//! A phrase file lists `languages` (the first is the default) and each phrase as
//! `key.<code> = "…"` per language (or a plain string, the same in all). `compile` flattens every
//! language to "section.key", a missing translation filled with the default's text, as the JSON
//! the server embeds: {"languages": [{code, name}], "text": {code: {key: text}}}.

use std::collections::BTreeMap;
use std::path::Path;

pub struct Compiled {
    /// The JSON the server embeds.
    pub json: String,
    /// The default language's list, code and phrases, as web/lang.js writes them.
    pub languages: serde_json::Value,
    pub default: String,
    pub default_text: serde_json::Value,
}

/// Compiles one phrase file; prints cargo directives (rerun, missing translations).
pub fn compile(file: &Path) -> Compiled {
    println!("cargo:rerun-if-changed={}", file.display());
    let text = std::fs::read_to_string(&file).unwrap_or_else(|e| panic!("{}: {e}", file.display()));
    let mut doc: toml::Table = toml::from_str(&text).unwrap_or_else(|e| panic!("{}: {e}", file.display()));
    let langs: Vec<(String, String)> = match doc.remove("languages") {
        Some(toml::Value::Array(a)) if !a.is_empty() => a
            .iter()
            .map(|l| {
                let get = |k: &str| l.get(k).and_then(|v| v.as_str()).map(str::to_string);
                match (get("code"), get("name")) {
                    (Some(c), Some(n)) if !c.is_empty() && c.chars().all(|x| x.is_ascii_alphanumeric() || x == '-') => (c, n),
                    _ => panic!("languages: each entry is {{ code = \"ko\", name = \"한국어\" }}"),
                }
            })
            .collect(),
        _ => panic!("{}: `languages = [{{ code = \"ko\", name = \"한국어\" }}, …]` must come first", file.display()),
    };
    let codes: Vec<&str> = langs.iter().map(|(c, _)| c.as_str()).collect();
    // key -> code -> text
    let mut phrases: BTreeMap<String, BTreeMap<String, String>> = Default::default();
    fn walk(
        prefix: &str,
        t: &toml::Table,
        codes: &[&str],
        out: &mut BTreeMap<String, BTreeMap<String, String>>,
    ) {
        let is_lang = |k: &str, v: &toml::Value| codes.contains(&k) && v.is_str();
        if !t.is_empty() && t.iter().all(|(k, v)| is_lang(k, v)) {
            out.insert(prefix.to_string(), t.iter().map(|(k, v)| (k.clone(), v.as_str().unwrap().to_string())).collect());
            return;
        }
        for (k, v) in t {
            let key = if prefix.is_empty() { k.clone() } else { format!("{prefix}.{k}") };
            match v {
                toml::Value::String(s) => {
                    if codes.contains(&k.as_str()) {
                        panic!("lang key {prefix}: has both translations and sub-keys");
                    }
                    out.insert(key, codes.iter().map(|c| (c.to_string(), s.clone())).collect());
                }
                toml::Value::Table(t) => walk(&key, t, codes, out),
                other => panic!("lang key {key}: only strings and tables are allowed, found {}", other.type_str()),
            }
        }
    }
    walk("", &doc, &codes, &mut phrases);
    let def = codes[0];
    let mut text_by_lang = serde_json::Map::new();
    for code in &codes {
        let mut m = serde_json::Map::new();
        let mut missing = 0;
        for (key, tr) in &phrases {
            let s = match (tr.get(*code), tr.get(def)) {
                (Some(s), _) => s,
                (None, Some(d)) => {
                    missing += 1;
                    d
                }
                (None, None) => panic!("lang key {key}: no text in the default language {def}"),
            };
            m.insert(key.clone(), serde_json::Value::String(s.clone()));
        }
        if missing > 0 {
            println!("cargo:warning=lang: {missing} of {} phrases have no `{code}` text yet (the `{def}` text is used)", phrases.len());
        }
        text_by_lang.insert(code.to_string(), serde_json::Value::Object(m));
    }
    let list: Vec<serde_json::Value> = langs.iter().map(|(c, n)| serde_json::json!({"code": c, "name": n})).collect();
    let all = serde_json::json!({"languages": list.clone(), "text": text_by_lang});
    Compiled {
        json: all.to_string(),
        languages: serde_json::Value::Array(list),
        default: def.to_string(),
        default_text: text_by_lang[def].clone(),
    }
}
