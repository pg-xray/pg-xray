// Phrases: lang/language.toml, every language, embedded (OUT_DIR/lang.json). The default
// language is also written to web/lang.js, so pages opened without the server work too (the
// server itself serves /lang.js in the language chosen in its settings).
fn main() {
    let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../lang/language.toml");
    let c = xray_langc::compile(&file);
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("lang.json");
    std::fs::write(&out, &c.json).unwrap();
    let js = format!(
        "// Generated from lang/language.toml by crates/xray-server/build.rs. Edit the TOML, not this file.\n\
         // The server serves /lang.js itself, in the language chosen in its settings; this copy (the\n\
         // default language) is for pages opened without it.\n\
         window.LANGS={};window.LANG_CUR={};window.LANG={};\n",
        c.languages,
        serde_json::Value::String(c.default.clone()),
        c.default_text
    );
    let web = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web/lang.js");
    if std::fs::read_to_string(&web).ok().as_deref() != Some(js.as_str()) {
        std::fs::write(&web, js).unwrap();
    }
}
