# blob.locker website

Static HTML, CSS and JavaScript in `site/`, deployed to <https://blob.locker>.
Fonts are self-hosted; their licenses are in `fonts/`.

## Preview

From the repository root:

```sh
preview=$(mktemp -d)
python3 scripts/build-site.py --output "$preview" --site-url https://blob.locker
python3 scripts/check-site.py "$preview"
python3 -m http.server 4173 --bind 127.0.0.1 --directory "$preview"
```

Open `http://127.0.0.1:4173`. Rebuild into a fresh directory after edits; the
builder refuses nonempty output. Serve the generated site, not `site/` directly.

## GitHub Pages

In **Settings → Pages**, select **GitHub Actions** and set the custom domain to
`blob.locker`. The `Website` workflow checks pull requests and deploys `main`.
Run it manually after changing the domain.

| Type | Host | Value |
|---|---|---|
| A | `@` | `185.199.108.153` |
| A | `@` | `185.199.109.153` |
| A | `@` | `185.199.110.153` |
| A | `@` | `185.199.111.153` |
| CNAME | `www` | `tarnover.github.io` |

Preserve unrelated DNS records. Enable **Enforce HTTPS** after GitHub issues the
certificate. See [GitHub's domain setup](https://docs.github.com/en/pages/configuring-a-custom-domain-for-your-github-pages-site/managing-a-custom-domain-for-your-github-pages-site).

## Content and assets

Keep claims aligned with the [quickstart](../QUICKSTART.md), [storage support](../spec/STORAGE.md)
and [verification record](../spec/VERIFICATION.md). The handoff walkthrough is illustrative.

Provider marks come from [DigitalOcean](https://www.digitalocean.com/press/brand)
and [Vultr](https://docs.vultr.com/). They remain their owners' trademarks and are
not covered by this repository's Apache-2.0 license.
