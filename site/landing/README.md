# Jeeta public home page

What a visitor who is not signed in sees at `/` (Turkish) and `/en/` (English). All words are in static HTML. One script draws a 3D mug behind the first six sections: it takes shape, the visitor picks its glaze, and scrolling takes it through photo, post, message, order and parcel. No analytics, no request to another host.

## Files

- `content.tr.mjs`, `content.en.mjs`: every word of the two pages. Edit here.
- `build.mjs`: the one template. `node site/landing/build.mjs` writes `index.html` and `en/index.html`; commit them with the source. The deploy rebuilds them and refuses if they differ.
- `story/`: the 3D part. `mug.mjs` is the mug and its glaze, `scene.mjs` the light, the box and the camera for each section, `main.mjs` reads the scroll and runs the cards. After a change run `node site/landing/bundle.mjs` (three.js and esbuild come from `rust/panel`), then `build.mjs`, and commit `assets/story.js`. The deploy does not bundle; it only sends what is committed.
- Without JavaScript or WebGL, with reduced motion, or on a phone lying on its side, the page is still: the same words and cards with `poster.webp`. A content security policy that blocks the script has the same effect.
- `assets/landing.css`: the look. Same type and blue as the panel, amber only for work that waits. The address of the CSS and of the script carries a hash of its content, because Cloudflare keeps it.
- `preview.mjs`: `node site/landing/preview.mjs`, then http://127.0.0.1:4173/ and http://127.0.0.1:4173/en/. Links to `/login`, `/register` and the legal pages are 404 there; the application serves them.
- `rust/panel/public/robots.txt` and `sitemap.xml`: served by the panel at the root. When the page's text changes, change `updated` and `updatedISO` in both content files and `lastmod` in the sitemap.

## Publishing

The `Landing pages` step of `.github/workflows/rust.yml` sends `index.html`, `en/index.html` and `assets/` to the host's `landing-pages` command (`rust/deploy/ci-deploy.sh`), which writes them into the directory nginx already serves them from. New assets go first, the pages last, and old assets stay.

## Pictures

`{inbox,studio,social,sales,results}-{tr,en}[-phone].webp` are the real panel, rendered on 25 December 2026 with the sample data of an invented pottery workshop. Nothing in them is a customer or a measured result, and the page says so above them. The cards in the story use the same invented workshop, and the page labels them as an example. `poster.webp`, `photo.webp` and `parcel.webp` are renders of `story/scene.mjs`. `share-{tr,en}.png` is what a shared link shows. `mark-*.png` come from `rust/panel/public/brand/jeeta-mark.png`; the fonts from `rust/panel/public/fonts/` (SIL OFL, license beside them). The line icons are Lucide's (ISC), as in the panel.

## What the page may say

Only what the running product does. Where the claims come from:

| Claim | Evidence |
| --- | --- |
| The fourteen modules, each working alone | `rust/crates/jt_app/src/usecases/modules.rs` |
| Which work waits for a person: posts and comment replies when the account asks for it, an agent's new ad campaign always, ordinary DM and email replies never | `inbox/replies.rs`, `ads/mod.rs`; rust/README.md, Onay (S18, B35) |
| An order cannot skip a stage whose rule is not met | `usecases/sales.rs`, templates and `needs_payment`, `needs_full_payment` |
| No winner under 20 results | `usecases/results.rs`, `DEFAULT_MIN_SAMPLE` |
| A campaign ends when its budget is spent, and is bound by the general ad budget | `usecases/ads/watch.rs`, `usecases/ads/mod.rs` |
| The WhatsApp Business app keeps working beside Jeeta | `usecases/whatsapp_app.rs` |
| Claude, Codex and Gemini connected and did work | tried by hand in December 2026 |
| Paid once by transfer, opened with a code; no amount on the page | registration and payment pages |

Left out on purpose, until each has worked once with a real account: Telegram, live phone calls, LinkedIn, Google and X ads, reporting sales back to Meta. Also no customer names, quotes, ratings or results.

## Search engines and AI assistants

The first paragraph and "Jeeta nedir?" say plainly what the product is, headings use the words people search with, both languages point at each other, and the structured data (Organization, WebSite, WebPage, SoftwareApplication) repeats only what the page shows. There is no `llms.txt` and no FAQ markup: Google does not use the first and no longer shows the second.
