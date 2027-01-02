// The pages of text: /how-to-use/, /blog/ with its articles, one page per day of news from the
// panel's release notes, and the frame of /blog/modules/, which the server fills with the modules
// businesses offer (rust/crates/adapters/jt_panel_http/src/routes/public_modules.rs).
// The panel's build writes them, so every deploy adds its own news: rust/panel/vite.config.ts.
import home, { modules, order } from './content.mjs';
import guides from './guides.mjs';
import how from './how-to.mjs';
import { A, SITE, day, document, esc, icon } from './layout.mjs';

const full = m => m.full || m.name;
const crumbs = (...list) => ({ '@type': 'BreadcrumbList', itemListElement: list.map(([name, path], i) => ({ '@type': 'ListItem', position: i + 1, name, item: SITE + path })) });
const article = (path, g) => ({ '@type': 'BlogPosting', '@id': `${SITE + path}#post`, headline: g.title, description: g.description, datePublished: g.date, dateModified: g.updated || g.date, inLanguage: 'en', mainEntityOfPage: SITE + path, author: { '@id': `${SITE}/#organization` }, publisher: { '@id': `${SITE}/#organization` } });
const cut = (t, n) => (t.length <= n ? t : `${t.slice(0, n).replace(/\s+\S*$/, '')}…`);
const button = ([href, text]) => `<a class="more" href="${href}">${text}</a>`;
const shut = `<section class="end wrap"><h2>${how.end[0]}</h2><p><a class="button" href="/register">${how.end[1]}</a></p></section>`;

function howTo() {
  const path = '/how-to-use/';
  return document({
    path, title: how.title, description: how.description, plain: true, type: 'article',
    graph: [{ '@type': 'WebPage', '@id': `${SITE + path}#page`, url: SITE + path, name: how.title, description: how.description, inLanguage: 'en', dateModified: how.updatedISO, isPartOf: { '@id': `${SITE}/#website` } }],
    body: `<main id="main" class="page">
  <header class="intro wrap"><h1>${how.h1}</h1><p class="lead">${how.lead}</p></header>
  <ol class="steps wrap">
${how.steps.map(([title, text, link, shot]) => `    <li${shot ? ' class="shown"' : ''}><div><h2>${title}</h2><p>${text}</p>${link ? button(link) : ''}</div>${shot ? `<picture><source media="(max-width: 700px)" srcset="${A}${shot}-en-phone.webp"><img src="${A}${shot}-en.webp" width="2238" height="1600" loading="lazy" decoding="async" alt="${home.screens.find(s => s[0] === shot)[2]}"></picture>` : ''}</li>`).join('\n')}
  </ol>
  <section class="grow"><div class="wrap"><h2>${how.grow[0]}</h2><p>${how.grow[1]}</p></div></section>
  <section class="firsts wrap" id="modules"><h2>${how.modulesTitle}</h2><p>${how.modulesText}</p>
    <div>
${order.map(id => { const m = modules[id]; return `      <article id="${id}"><h3>${icon(id)}${full(m)}</h3><p>${m.job}.</p><blockquote>${how.say[id]}</blockquote><p class="ports"><b>Takes</b> ${m.takes}<br><b>Gives</b> ${m.gives}</p></article>`; }).join('\n')}
    </div>
  </section>
  <section class="own"><div class="wrap"><h2>${how.own.title}</h2><p>${how.own.text}</p>${button(how.own.link)}</div></section>
  <section class="faq wrap" id="questions"><h2>${home.faqTitle}</h2>
    <div>
${home.faq.map(([q, text]) => `      <details><summary><h3>${q}</h3></summary><p>${text}</p></details>`).join('\n')}
    </div>
  </section>
  ${shut}
</main>` });
}

const guidePath = g => `/blog/${g.slug}/`;
const guide = g => {
  const path = guidePath(g); const others = guides.filter(o => o !== g);
  const part = p => (Array.isArray(p) ? `<ul>${p.map(x => `<li>${esc(x)}</li>`).join('')}</ul>` : p && `<p>${esc(p)}</p>`);
  return document({ path, title: `${g.title} | Jeeta`, description: g.description, plain: true, type: 'article', graph: [article(path, g), crumbs(['Blog', '/blog/'], [g.title, path])],
    body: `<main id="main" class="page"><article class="post wrap"><p class="when"><a href="/blog/">Blog</a> <time datetime="${g.date}">${day(g.date)}</time></p><h1>${esc(g.title)}</h1>
${g.parts.map(([head, ...rest]) => `${head ? `<h2>${esc(head)}</h2>` : ''}${rest.map(part).join('')}`).join('\n')}
<aside><h2>Read next</h2><ul>${others.map(o => `<li><a href="${guidePath(o)}">${esc(o.title)}</a></li>`).join('')}</ul></aside></article>${shut}</main>` });
};

// A day's first few pieces of news are open, the others folded: some days bring dozens.
const OPEN = 5;
const dayPath = d => `/blog/${d.date}/`;
const dayTitle = d => cut(d.notes[0].title, 70);
const daily = (d, before, after) => {
  const path = dayPath(d); const many = d.notes.length;
  const title = `${dayTitle(d)}: Jeeta on ${day(d.date)}`; const description = cut(many > 1 ? d.notes.map(n => n.title).join('. ') : d.notes[0].body, 155);
  return document({ path, title, description, plain: true, type: 'article', graph: [article(path, { title, description, date: d.date }), crumbs(['Blog', '/blog/'], [day(d.date), path])],
    body: `<main id="main" class="page"><article class="post wrap"><p class="when"><a href="/blog/">Blog</a> New in Jeeta</p><h1><time datetime="${d.date}">${day(d.date)}</time></h1>
${d.notes.slice(0, OPEN).map(n => `<section class="note"><h2>${esc(n.title)}</h2><p>${esc(n.body)}</p><p class="tag">${n.version}</p></section>`).join('\n')}
${many > OPEN ? `<section class="rest"><h2>Also that day</h2>\n${d.notes.slice(OPEN).map(n => `<details><summary>${esc(n.title)}</summary><p>${esc(n.body)}</p></details>`).join('\n')}\n</section>` : ''}
<nav class="turns" aria-label="Other days">${before ? `<a rel="prev" href="${dayPath(before)}">← ${day(before.date)}</a>` : ''}${after ? `<a rel="next" href="${dayPath(after)}">${day(after.date)} →</a>` : ''}</nav></article></main>` });
};

function blog(days) {
  const path = '/blog/'; const title = 'Jeeta blog: AI agents at work, and what is new'; const description = 'Guides to putting AI agents to work in a business, the modules businesses offer each other, and what changed in Jeeta, day by day.';
  return document({ path, title, description, plain: true, graph: [{ '@type': 'Blog', '@id': `${SITE + path}#blog`, url: SITE + path, name: 'Jeeta blog', description, inLanguage: 'en', publisher: { '@id': `${SITE}/#organization` } }],
    body: `<main id="main" class="page">
  <header class="intro wrap"><h1>Blog</h1></header>
  <div class="guides wrap">${guides.map(g => `<a href="${guidePath(g)}"><h2>${esc(g.title)}</h2><p>${esc(g.description)}</p></a>`).join('')}</div>
  <p class="wrap"><a class="strip" href="/blog/modules/"><b>Modules made by businesses</b><span>What others built and put in the Store</span></a></p>
  <section class="days wrap"><h2>New in Jeeta, day by day</h2><ol>
${days.map(d => `    <li><a href="${dayPath(d)}"><time datetime="${d.date}">${day(d.date)}</time><span>${d.notes.slice(0, 3).map(n => `<b>${esc(n.title)}</b>`).join('')}${d.notes.length > 3 ? `<i>and ${d.notes.length - 3} more</i>` : ''}</span></a></li>`).join('\n')}
  </ol></section>
</main>` });
}

// The server puts the offers between the two marks; without any, what stands there stays.
const offered = () => {
  const path = '/blog/modules/'; const title = 'Modules made by businesses | Jeeta'; const description = 'The modules businesses built for their own work and offer to others in the Jeeta Store: what each one does, who made it and how it is given.';
  return document({ path, title, description, plain: true, graph: [crumbs(['Blog', '/blog/'], ['Modules made by businesses', path])],
    body: `<main id="main" class="page"><header class="intro wrap"><p class="when"><a href="/blog/">Blog</a></p><h1>Modules made by businesses</h1><p class="lead">Built by a business for its own work, looked at by Jeeta, and in the Store for everyone.</p></header>
  <section class="offers wrap"><!--offers--><p class="none"><b>The first place is free.</b> No business has put a module in the Store yet. ${button(['/blog/build-and-offer-a-module/', 'Be the first'])}</p><!--/offers--></section>
  ${shut}</main>` });
};

/** Every page and file, by the name it has in the panel's build. `notes` are all release notes, newest first. */
export function render(notes) {
  const by = Map.groupBy(notes, n => n.date); const days = [...by].map(([date, list]) => ({ date, notes: list })).sort((a, b) => (a.date < b.date ? 1 : -1));
  const latest = days[0]?.date || guides[0].date;
  const dated = [['/', home.updatedISO], ['/how-to-use/', how.updatedISO], ['/blog/', latest], ['/blog/modules/', null], ...guides.map(g => [guidePath(g), g.updated || g.date]), ...days.map(d => [dayPath(d), d.date])];
  const item = (title, path, date, text) => `<item><title>${esc(title)}</title><link>${SITE + path}</link><guid>${SITE + path}</guid><pubDate>${new Date(`${date}T12:00:00Z`).toUTCString()}</pubDate><description>${esc(text)}</description></item>`;
  return {
    'how-to-use/index.html': howTo(),
    'blog/index.html': blog(days),
    'blog/modules/index.html': offered(),
    ...Object.fromEntries(guides.map(g => [`blog/${g.slug}/index.html`, guide(g)])),
    ...Object.fromEntries(days.map((d, i) => [`blog/${d.date}/index.html`, daily(d, days[i + 1], days[i - 1])])),
    'blog/feed.xml': `<?xml version="1.0" encoding="UTF-8"?>\n<rss version="2.0"><channel><title>Jeeta blog</title><link>${SITE}/blog/</link><description>AI agents at work, and what is new in Jeeta</description><language>en</language>\n${[...guides.map(g => [g.title, guidePath(g), g.date, g.description]), ...days.slice(0, 30).map(d => [dayTitle(d), dayPath(d), d.date, d.notes.map(n => n.title).join('. ')])].sort((a, b) => (a[2] < b[2] ? 1 : -1)).map(x => item(...x)).join('\n')}\n</channel></rss>\n`,
    'sitemap.xml': `<?xml version="1.0" encoding="UTF-8"?>\n<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">\n${dated.map(([p, d]) => `  <url><loc>${SITE + p}</loc>${d ? `<lastmod>${d}</lastmod>` : ''}</url>`).join('\n')}\n</urlset>\n`,
  };
}
