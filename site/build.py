#!/usr/bin/env python3
"""Build the PG X-Ray website: one page per language from template.html and strings.toml.

    python3 site/build.py                       # writes _site/
    python3 site/build.py --out /tmp/site --base-url https://example.org/

Only the Python standard library is needed (3.11 or newer). The build fails when a phrase is
missing in a language, the template names a phrase that does not exist, or a page links to a
local file that is not there.
"""

import argparse
import html
import json
import re
import shutil
import sys
import tomllib
from pathlib import Path

SITE = Path(__file__).resolve().parent
REPO = SITE.parent
LANGS = ["en", "ko"]  # the first is the default and lives at the top of the site
DEFAULT_BASE_URL = "https://pg-xray.github.io/pg-xray/"
OG_IMAGE_EN = REPO / ".github" / "social-preview.png"
OG_LOCALE = {"en": "en_US", "ko": "ko_KR"}


def fail(msg):
    print(f"build.py: {msg}", file=sys.stderr)
    sys.exit(1)


def load_strings():
    data = tomllib.loads((SITE / "strings.toml").read_text(encoding="utf-8"))
    out = {lang: {} for lang in LANGS}

    def walk(node, prefix):
        if isinstance(node, dict) and node and set(node) <= set(LANGS) and all(isinstance(v, str) for v in node.values()):
            for lang in LANGS:
                if lang not in node:
                    fail(f"phrase {prefix} has no .{lang} text")
                out[lang][prefix] = node[lang]
            return
        if not isinstance(node, dict):
            fail(f"phrase {prefix} needs one line per language ({', '.join(LANGS)})")
        for key, value in node.items():
            walk(value, f"{prefix}.{key}" if prefix else key)

    walk(data, "")
    return out


def page_path(lang):
    return "" if lang == LANGS[0] else f"{lang}/"


def render(template, strings, lang, base_url):
    root = "" if lang == LANGS[0] else "../"
    other = LANGS[1] if lang == LANGS[0] else LANGS[0]
    url = base_url + page_path(lang)
    jsonld = {
        "@context": "https://schema.org",
        "@type": "SoftwareApplication",
        "name": "PG X-Ray",
        "description": strings["meta.description"],
        "url": url,
        "inLanguage": lang,
        "applicationCategory": "DeveloperApplication",
        "operatingSystem": "Linux",
        "license": "https://www.apache.org/licenses/LICENSE-2.0",
        "offers": {"@type": "Offer", "price": "0", "priceCurrency": "USD"},
        "sameAs": ["https://github.com/pg-xray/pg-xray"],
        "image": base_url + f"assets/og-{lang}.png",
    }
    page_vars = {
        "lang": lang,
        "root": root,
        "root_lang": "./",
        "url": url,
        "url_en": base_url + page_path("en"),
        "url_ko": base_url + page_path("ko"),
        "other_lang": other,
        "other_lang_href": root + page_path(other) if other != LANGS[0] else root or "./",
        "og_locale": OG_LOCALE[lang],
        "og_locale_alt": OG_LOCALE[other],
        "og_image": base_url + f"assets/og-{lang}.png",
        "jsonld": json.dumps(jsonld, ensure_ascii=False).replace("</", "<\\/"),
    }
    in_attribute = set(re.findall(r'="\{\{([\w.]+)\}\}"', template))

    def sub(m):
        key = m.group(1)
        if key in page_vars:
            value = page_vars[key]
        elif key in strings:
            value = strings[key]
        else:
            fail(f"template.html names {{{{{key}}}}}, which strings.toml does not have")
        if key in in_attribute and key != "jsonld":
            if "<" in value:
                fail(f"phrase {key} is used in an attribute and must not hold HTML")
            value = html.escape(value, quote=True)
        return value

    return re.sub(r"\{\{([\w.]+)\}\}", sub, template)


def check_links(out):
    bad = []
    for page in out.rglob("*.html"):
        text = page.read_text(encoding="utf-8")
        for ref in re.findall(r'(?:href|src|poster)="([^"]+)"', text):
            if re.match(r"^(https?:|mailto:|#)", ref):
                continue
            target = (page.parent / ref.split("#")[0]).resolve()
            if target.is_dir():
                target = target / "index.html"
            if not target.is_file():
                bad.append(f"{page.relative_to(out)}: {ref}")
    if bad:
        fail("links to missing files:\n  " + "\n  ".join(bad))


def main():
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--out", default=str(REPO / "_site"))
    ap.add_argument("--base-url", default=DEFAULT_BASE_URL, help="the site's public address")
    args = ap.parse_args()
    base_url = args.base_url.rstrip("/") + "/"
    out = Path(args.out)

    strings = load_strings()
    keys = {lang: set(s) for lang, s in strings.items()}
    template = (SITE / "template.html").read_text(encoding="utf-8")
    used = set(re.findall(r"\{\{([\w.]+)\}\}", template))
    unused = sorted(keys[LANGS[0]] - used)
    if unused:
        fail("strings.toml has phrases the template does not use: " + ", ".join(unused))

    if out.exists():
        shutil.rmtree(out)
    shutil.copytree(SITE / "assets", out / "assets")
    shutil.copyfile(OG_IMAGE_EN, out / "assets" / "og-en.png")

    for lang in LANGS:
        page = out / page_path(lang) / "index.html"
        page.parent.mkdir(parents=True, exist_ok=True)
        page.write_text(render(template, strings[lang], lang, base_url), encoding="utf-8")

    alternates = "".join(
        f'\n    <xhtml:link rel="alternate" hreflang="{lang}" href="{base_url}{page_path(lang)}"/>' for lang in LANGS
    )
    urls = "".join(f"\n  <url>\n    <loc>{base_url}{page_path(lang)}</loc>{alternates}\n  </url>" for lang in LANGS)
    (out / "sitemap.xml").write_text(
        '<?xml version="1.0" encoding="UTF-8"?>\n'
        '<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9" xmlns:xhtml="http://www.w3.org/1999/xhtml">'
        f"{urls}\n</urlset>\n",
        encoding="utf-8",
    )
    (out / "robots.txt").write_text(f"User-agent: *\nAllow: /\nSitemap: {base_url}sitemap.xml\n", encoding="utf-8")

    check_links(out)
    print(f"built {', '.join(page_path(l) or '/' for l in LANGS)} into {out} for {base_url}")


if __name__ == "__main__":
    main()
