// Phrases come from lang/language.toml: the server serves /lang.js in the language chosen in
// its settings (window.LANG; window.LANGS lists them, window.LANG_CUR is the one in use).
if (window.LANG_CUR) document.documentElement.lang = window.LANG_CUR;
// L('key') returns a phrase; L('key', {n: 3}) fills its {n}. A missing key shows itself.
function L(k, p) {
  let s = (window.LANG || {})[k];
  if (s == null) { console.warn('missing lang key', k); s = k; }
  if (p) for (const x in p) s = s.split('{' + x + '}').join(p[x]);
  return s;
}
// Static page text: data-l (text), data-lh (HTML), data-lt (title), data-la (aria-label),
// data-lp (placeholder).
function applyLang(root) {
  const set = (attr, f) => (root || document).querySelectorAll('[' + attr + ']').forEach(e => f(e, L(e.getAttribute(attr))));
  set('data-l', (e, v) => { e.textContent = v; });
  set('data-lh', (e, v) => { e.innerHTML = v; });
  set('data-lt', (e, v) => { e.title = v; });
  set('data-la', (e, v) => { e.setAttribute('aria-label', v); });
  set('data-lp', (e, v) => { e.placeholder = v; });
}
applyLang();
