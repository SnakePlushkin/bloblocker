# blob.locker website

The marketing site lives alongside the client in `site/`. It uses the
Blob artwork, self-hosted Outfit and JetBrains Mono fonts,
and plain HTML, CSS and JavaScript. Font licenses are included in `fonts/`.
There are no npm dependencies, analytics, remote font requests or signup backend.

Provider marks in `images/providers/` come from
[DigitalOcean's logo suite](https://www.digitalocean.com/press/brand) and the
[Vultr documentation header](https://docs.vultr.com/). The Vultr SVG includes its
original header colors as embedded styles. These marks identify compatible
services; they remain their owners' trademarks and are not covered by this
repository's Apache-2.0 license.

## Preview

From the repository root:

```sh
python3 scripts/build-site.py
python3 scripts/check-site.py dist/site
python3 -m http.server 4173 --bind 127.0.0.1 --directory dist/site
```

Open `http://127.0.0.1:4173`. After editing the source, remove only the generated
`dist/site/` directory and rebuild. The builder refuses to overwrite a nonempty
directory. Do not serve `site/` directly: the small Python build fills repository
links, canonical/share URLs and the 404 page's base path.

## GitHub Pages

Destination: <https://github.com/tarnover/bloblocker>.

In the repository's **Settings → Pages**, select **GitHub Actions** as the source.
The `Website` workflow builds and checks the site on pull requests, and deploys
changes on `main`. It uploads only the generated website, not the rest of the repo.
It can also be run manually. GitHub supplies the repository and Pages URL, so
project sites such as `/bloblocker/` and configured custom domains use the correct
asset paths, source links, canonical URL and sitemap.

Use Pages settings to configure a custom domain before deploying. The site makes
no DNS changes. See GitHub's [custom workflow documentation](https://docs.github.com/en/pages/getting-started-with-github-pages/using-custom-workflows-with-github-pages).

### blob.locker domain

The Pages custom domain is `blob.locker`. At the domain's DNS provider, use:

| Type | Host | Value |
| --- | --- | --- |
| A | `@` | `185.199.108.153` |
| A | `@` | `185.199.109.153` |
| A | `@` | `185.199.110.153` |
| A | `@` | `185.199.111.153` |
| CNAME | `www` | `tarnover.github.io` |

Use Automatic TTL or 300 seconds. Keep unrelated mail and TXT records.
These are GitHub's [documented DNS values](https://docs.github.com/en/pages/configuring-a-custom-domain-for-your-github-pages-site/managing-a-custom-domain-for-your-github-pages-site).

After DNS propagates and GitHub issues the certificate, enable **Enforce HTTPS**
in repository **Settings → Pages**. DNS propagation and certificate availability
can take up to 24 hours. The Actions deployment does not require a `CNAME` file.
Run `Website` manually after changing the Pages domain so asset paths and metadata
match the new address.

To reproduce a project-site build locally:

```sh
python3 scripts/build-site.py --output /tmp/blob-site-preview \
  --site-url https://tarnover.github.io/bloblocker
python3 scripts/check-site.py /tmp/blob-site-preview
```

## Behavior and content

- Light/dark/system choice is stored only in the visitor's local storage.
- The handoff walkthrough is illustrative, with keyboard-accessible tabs. It does
  not invoke models, connect to a real locker, or transmit data.
- Copy buttons use the clipboard API, falling back to selecting the commands if
  clipboard access is denied. Setup is split into separate steps so recovery
  prompts can be completed before client registration.
- FAQ answers use native disclosure controls. Core content and links work without
  JavaScript. Reduced-motion preferences are respected.
- Product claims follow `QUICKSTART.md`, `spec/STORAGE.md`, and
  `spec/VERIFICATION.md`. Update the site when supported platforms or release
  status change. Do not replace pre-release limitations with unverified claims.
