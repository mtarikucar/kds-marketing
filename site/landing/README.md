# Jeeta public home page

What a visitor who is not signed in sees: the home page at `/`, how to use Jeeta at `/how-to-use/`, and the blog at `/blog/`. English only, like all of Jeeta (owner, 29 December 2026). `/en/` serves the home page for links made before, with its canonical address at `/`. All words are in static HTML. On the home page one script draws the Store in 3D: the visitor takes a module off the shelf, seats an agent in it, joins modules into a line of work and puts a module of their own on the shelf. No analytics, no request to another host.

## Files

- `content.mjs`: every word of the home page. Edit here.
- `layout.mjs`: head, top bar and foot of every page. `icons.mjs`: the line icons.
- `build.mjs`: the home page's template. `node site/landing/build.mjs` writes `index.html` and the same page as `en/index.html`; commit them with the source. The deploy rebuilds them and refuses if they differ.
- `story/`: the 3D part. `parts.mjs` makes the modules, agents, roads, carriers and the models of the last section, `scene.mjs` the hall, the light and the camera for each section, `main.mjs` reads the scroll and the visitor's choices. After a change run `node site/landing/bundle.mjs` (three.js and esbuild come from `rust/panel`), then `build.mjs`, and commit `assets/story.js`. The deploy does not bundle; it only sends what is committed.
- Without JavaScript or WebGL, with reduced motion, or on a phone lying on its side, the page is still: the same words and cards with `poster.webp`. A content security policy that blocks the script has the same effect.
- `how-to.mjs`: every word of `/how-to-use/`. `guides.mjs`: the articles of the blog; a new article is a new entry there.
- `pages.mjs`: the template of the pages of text and the sitemap. Nothing it makes is committed: the panel's build writes it (`rust/panel/vite.config.ts`), so every deploy brings its own news.
- `assets/landing.css`: the look, in the panel's own language: white boxes with a hairline on light grey, IBM Plex Sans, one blue for what is chosen, the dots of the Flow page. Orange is only the visitor's own place, amber only work that waits. The solid things in `story/parts.mjs` are a white model, like an architect's: one matte white, shape from light and soft shade (`contact()` is the dark where a thing meets the floor), colour only as a thin strip on what is chosen, on an agent and on the visitor's own. The address of the CSS and of the script carries a hash of its content, because Cloudflare keeps it.
- `preview.mjs`: build the panel (`pnpm --dir rust/panel build`), then `node site/landing/preview.mjs` and http://127.0.0.1:4173/. Links to `/login`, `/register` and the legal pages are 404 there; the application serves them.

When the words of the home page or the how-to page change, change their `updated` and `updatedISO`; an article has `updated`.

## The blog

- A day's news: one page per day, from the panel's release notes and the day each was merged. Nobody writes it by hand, and a release note is public the moment it is merged.
- `/blog/modules/`: the modules businesses offer in the Store. The build writes the frame; the application puts the offers on show between its two marks each time the page is read (`rust/crates/adapters/jt_panel_http/src/routes/public_modules.rs`). Only the title, the summary, the seller's name and the price leave the Store.
- Articles: answers to what people search for. Each claim follows the table below.

## Publishing

The `Landing pages` step of `.github/workflows/rust.yml` sends `index.html`, `en/index.html` and `assets/` to the host's `landing-pages` command (`rust/deploy/ci-deploy.sh`), which writes them into the directory nginx already serves them from. New assets go first, the pages last, and old assets stay. The pages of text travel inside the release with the panel.

## Pictures

`{inbox,studio,store}-en[-phone].webp` are the real panel, rendered on 25 December (Inbox, Studio) and 31 December 2026 (Store) with sample data. Nothing in them is a customer or a measured result, and the page says so above them. The work and the numbers on the story's cards are invented and the page says so. `poster.webp` and `plugged.webp` are renders of `story/scene.mjs`. `share-en.png` is what a shared link shows. `mark-*.png` come from `rust/panel/public/brand/jeeta-mark.png`; the fonts from `rust/panel/public/fonts/` (SIL OFL, license beside them). The line icons are Lucide's (ISC), as in the panel.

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
| Businesses offer modules they built, free, by quote or, once the payment company is connected, at a price; Jeeta takes 20% of a price and nothing else; every version is looked at first | `usecases/showcase.rs`, `usecases/showcase_sales.rs` |
| The links drawn between modules | `builtin_flow` in `usecases/modules.rs` |
| Paid once by transfer, opened with a code; no amount on the page | registration and payment pages |

Design tools, machines, robots, ports, transport and brokers are the owner's direction (25 December 2026). They are drawn as outlines and the card says they are not here yet; keep it that way until one works.

Left out on purpose, until each has worked once with a real account: Telegram, live phone calls, LinkedIn, Google and X ads, reporting sales back to Meta. Also no customer names, quotes, ratings or results.

## Length

The owner asked on 27 December 2026 for a short lower part: a visitor should not tire. Below the story there are only the screens, the module names, four folded questions and the start. Do not add explanations there: they belong on `/how-to-use/` or in the blog.

## Search engines and AI assistants

The first paragraph and "What is Jeeta?" say plainly what the product is, headings use the words people search with, and the structured data (Organization, WebSite, WebPage, SoftwareApplication) repeats only what the page shows. There is no `llms.txt` and no FAQ markup: Google does not use the first and no longer shows the second.
