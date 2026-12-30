# Jeeta public home page

What a visitor who is not signed in sees at `/`. It is in English only, like all of Jeeta (owner, 29 December 2026). `/en/` serves the same page for links made before, with its canonical address at `/`. All words are in static HTML. One script draws the idea behind Jeeta in 3D: an agent plugs into a module, the visitor swaps it, modules join into a line of work, a gate waits for approval, and the field opens to what a module may run one day. No analytics, no request to another host.

## Files

- `content.mjs`: every word of the page. Edit here.
- `build.mjs`: the one template. `node site/landing/build.mjs` writes `index.html` and the same page as `en/index.html`; commit them with the source. The deploy rebuilds them and refuses if they differ.
- `story/`: the 3D part. `parts.mjs` makes the modules, agents, belts and outlines, `scene.mjs` the light, the line and the camera for each section, `main.mjs` reads the scroll and the visitor's choice. After a change run `node site/landing/bundle.mjs` (three.js and esbuild come from `rust/panel`), then `build.mjs`, and commit `assets/story.js`. The deploy does not bundle; it only sends what is committed.
- Without JavaScript or WebGL, with reduced motion, or on a phone lying on its side, the page is still: the same words and cards with `poster.webp`. A content security policy that blocks the script has the same effect.
- `assets/landing.css`: the look. Same type and blue as the panel, amber only for work that waits. The address of the CSS and of the script carries a hash of its content, because Cloudflare keeps it.
- `preview.mjs`: `node site/landing/preview.mjs`, then http://127.0.0.1:4173/ and http://127.0.0.1:4173/en/. Links to `/login`, `/register` and the legal pages are 404 there; the application serves them.
- `rust/panel/public/robots.txt` and `sitemap.xml`: served by the panel at the root. When the page's text changes, change `updated` and `updatedISO` in `content.mjs` and `lastmod` in the sitemap.

## Publishing

The `Landing pages` step of `.github/workflows/rust.yml` sends `index.html`, `en/index.html` and `assets/` to the host's `landing-pages` command (`rust/deploy/ci-deploy.sh`), which writes them into the directory nginx already serves them from. New assets go first, the pages last, and old assets stay.

## Pictures

`{inbox,studio,sales}-en[-phone].webp` are the real panel, rendered on 25 December 2026 with the sample data of an invented pottery workshop. Nothing in them is a customer or a measured result, and the page says so above them. The work and the numbers on the story's cards are invented and the page says so. `poster.webp` and `plugged.webp` are renders of `story/scene.mjs`. `share-en.png` is what a shared link shows. `mark-*.png` come from `rust/panel/public/brand/jeeta-mark.png`; the fonts from `rust/panel/public/fonts/` (SIL OFL, license beside them). The line icons are Lucide's (ISC), as in the panel.

## What the page may say

Only what the running product does. Where the claims come from:

| Claim | Evidence |
| --- | --- |
| The thirteen modules, each working alone | `rust/crates/jt_app/src/usecases/modules.rs` |
| Which work waits for a person: posts and comment replies when the account asks for it, an agent's new ad campaign always, ordinary DM and email replies never | `inbox/replies.rs`, `ads/mod.rs`; rust/README.md, Onay (S18, B35) |
| A campaign ends when its budget is spent, and is bound by the general ad budget | `usecases/ads/watch.rs`, `usecases/ads/mod.rs` |
| Claude, Codex and Gemini connected and did work | tried by hand in December 2026 |
| An agent learns the job from its module (job, what it takes and gives, tools), and is swapped by seating another | `usecases/seats.rs`, `jeeta_agent_seat`, `jeeta_flow_module_context` |
| A tool of the workspace's own works a module over MCP, one waiting record at a time | `usecases/flow_run.rs` |
| A workspace can add a module of its own | `usecases/modules.rs`, `Blueprint` |
| The links drawn between modules | `builtin_flow` in `usecases/modules.rs` |
| Paid once by transfer, opened with a code; no amount on the page | registration and payment pages |

Design tools, machines, robots, ports, transport and brokers are the owner's direction (25 December 2026). They are drawn as outlines and the card says they are not here yet; keep it that way until one works.

Left out on purpose, until each has worked once with a real account: Telegram, live phone calls, LinkedIn, Google and X ads, reporting sales back to Meta. Also no customer names, quotes, ratings or results.

## Length

The owner asked on 27 December 2026 for a short lower part: a visitor should not tire. Below the story there are only the screens, the module names, four folded questions and the start. Do not add explanations there; facts about a module belong in the panel.

## Search engines and AI assistants

The first paragraph and "What is Jeeta?" say plainly what the product is, headings use the words people search with, and the structured data (Organization, WebSite, WebPage, SoftwareApplication) repeats only what the page shows. There is no `llms.txt` and no FAQ markup: Google does not use the first and no longer shows the second.
