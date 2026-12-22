# The website

The PG X-Ray website, one page in English (the default) and one in Korean (`ko/`), published with GitHub Pages by [`.github/workflows/pages.yml`](../.github/workflows/pages.yml) on every push to `main` that touches this folder.

| File | What |
|---|---|
| `template.html` | The page, with `{{section.key}}` where a phrase goes |
| `strings.toml` | Every phrase, one line per language (`key.en`, `key.ko`) |
| `build.py` | Fills the template for each language and writes `_site/` with `sitemap.xml` and `robots.txt` |
| `assets/` | Stylesheet, copy buttons, icon, screenshot (`hero.webp`, a frame of `server/docs/images/demo.gif`), demo video (`demo.mp4`, the same GIF) and the Korean link-preview image (`og-ko.png`). The English one is `.github/social-preview.png`, copied in by the build |

Build and look at it locally (Python 3.11 or newer, nothing to install):

```bash
python3 site/build.py --out /tmp/pg-xray-site
python3 -m http.server -d /tmp/pg-xray-site 8000
```

The build stops when a phrase is missing in a language, the template names a phrase that does not exist, or a page links to a local file that is not there.

The pages state only what the README and the documentation say. When a feature or a number changes there, change it here too.
