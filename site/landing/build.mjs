// Writes index.html (Turkish) and en/index.html (English) from one template, so that both pages
// always have the same sections. No dependencies: node site/landing/build.mjs
import { createHash } from 'node:crypto';
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import tr from './content.tr.mjs';
import en from './content.en.mjs';

const here = new URL('.', import.meta.url);
const SITE = 'https://jeetagrowth.com';
const A = '/landing/assets/';
const version = file => createHash('sha256').update(readFileSync(new URL(`assets/${file}`, here))).digest('hex').slice(0, 10);

// The panel's own module icons (lucide, ISC license).
const ICONS = {
  ideas: '<path d="M15 14c.2-1 .7-1.7 1.5-2.5 1-.9 1.5-2.2 1.5-3.5A6 6 0 0 0 6 8c0 1 .2 2.2 1.5 3.5.7.7 1.3 1.5 1.5 2.5M9 18h6M10 22h4"/>',
  studio: '<path d="M20.2 6 3 11l-.9-2.4c-.3-1.1.3-2.2 1.3-2.5l13.5-4c1.1-.3 2.2.3 2.5 1.3ZM6.2 5.3l3.1 3.9M12.4 3.4l3.1 4M3 11h18v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2Z"/>',
  social: '<rect width="18" height="18" x="3" y="4" rx="2"/><path d="M16 2v4M8 2v4M3 10h18M8 14h.01M12 14h.01M16 14h.01M8 18h.01M12 18h.01M16 18h.01"/>',
  inbox: '<path d="M22 12h-6l-2 3h-4l-2-3H2"/><path d="M5.45 5.11 2 12v6a2 2 0 0 0 2 2h16a2 2 0 0 0 2-2v-6l-3.45-6.89A2 2 0 0 0 16.76 4H7.24a2 2 0 0 0-1.79 1.11z"/>',
  sales: '<path d="M6 2 3 6v14a2 2 0 0 0 2 2h14a2 2 0 0 0 2-2V6l-3-4ZM3 6h18M16 10a4 4 0 0 1-8 0"/>',
  results: '<path d="M18 20V10M12 20V4M6 20v-6"/>',
};
const icon = k => `<svg class="icon" viewBox="0 0 24 24" aria-hidden="true">${ICONS[k]}</svg>`;
const shots = { studio: [2238, 1600, 780, 1268], social: [2478, 784, 780, 840], inbox: [1998, 1520, 780, 1400], sales: [2478, 836, 780, 1040], results: [1998, 848, 780, 940] };
const shot = (k, alt, lang) => {
  const [w, h, pw, ph] = shots[k];
  return `<picture><source media="(max-width: 640px)" srcset="${A}${k}-${lang}-phone.webp" width="${pw}" height="${ph}"><img src="${A}${k}-${lang}.webp" width="${w}" height="${h}" loading="lazy" decoding="async" alt="${alt}"></picture>`;
};

// A hyphenated word stays on one line in headings and table cells.
const nb = s => s.replace(/e-posta\S*/g, w => `<span class="nb">${w}</span>`);

const list = (title, items) => `<h3>${title}</h3><dl>${items.map(([n, d]) => `<div><dt>${n}</dt><dd>${d}</dd></div>`).join('')}</dl>`;

// {g} and {G} are the glaze the visitor picks; the first one stands until then.
const glazed = (t, c) => { const g = c.glaze.colors[0][0]; const up = g[0].toLocaleUpperCase(c.lang) + g.slice(1); return t.replace(/\{g\}/g, `<span data-g>${g}</span>`).replace(/\{G\}/g, `<span data-g="up">${up}</span>`); };
const photo = '<img class="photo" data-photo src="' + A + 'photo.webp" width="480" height="480" alt="" decoding="async">';
// The cards beside the stage. data-at is how far into the chapter a part appears; without the stage all of it is there.
const cards = {
  studio: (k, c) => `${photo}<div class="body"><h3>${glazed(k.head, c)}</h3><p class="by" data-at=".34">${k.by}</p><p data-at=".34">${glazed(k.body, c)}</p></div><div class="foot" data-at=".5"><span class="wait">${k.wait}</span><button type="button" class="ok">${k.button}</button><span class="done">${k.done}</span></div>`,
  social: (k, c) => `<ol class="week">${k.days.map((d, i) => `<li${i === 5 ? ' class="on"' : ''}><span>${d}</span><b>${k.from + i}</b>${i === 5 ? `<span class="drop" data-at=".22">${photo}</span>` : i === 1 || i === 3 ? '<i></i>' : ''}</li>`).join('')}</ol><div class="line" data-at=".36"><div><h3>${glazed(k.head, c)}</h3><p>${k.when}</p></div><span class="state swap"><span class="wait">${k.wait}</span><span class="done" data-at=".62">${k.done}</span></span></div>`,
  inbox: (k, c) => `<p class="who"><strong>${k.who}</strong> ${k.via}</p><ol class="chat">${k.items.map(([side, t, at], i) => `<li class="${side}" data-at="${[0.12, 0.36, 0.62][i]}"><p>${glazed(t, c)}</p><small>${at}</small></li>`).join('')}</ol>`,
  sales: (k, c) => `<div class="body"><h3>${glazed(k.head, c)}</h3><p class="sum"><strong>${k.sum}</strong><span class="paid">${k.paid.map((p, i) => `<span${i ? ` data-at="${i === 1 ? 0.16 : 0.5}"` : ''}>${p}</span>`).join('')}</span></p><p class="bar"><i></i></p></div><ol class="stages">${k.stages.map((x, i) => `<li data-at="${[0.05, 0.22, 0.55, 0.88][i]}">${x}</li>`).join('')}</ol>`,
  results: (k, c) => `<ol class="trail">${k.trail.map(([a, b], i) => `<li data-at="${0.12 + i * 0.14}"><strong>${glazed(a, c)}</strong><span>${b}</span></li>`).join('')}</ol><p class="line" data-at=".54"><span class="state count">${k.count}</span><span>${k.note}</span></p>`,
};

const page = c => {
  const url = SITE + c.path;
  const data = {
    '@context': 'https://schema.org',
    '@graph': [
      { '@type': 'Organization', '@id': `${SITE}/#organization`, name: 'Jeeta', alternateName: 'Jeeta Growth', url: `${SITE}/`, logo: `${SITE}${A}mark-180.png` },
      { '@type': 'WebSite', '@id': `${SITE}/#website`, url: `${SITE}/`, name: 'Jeeta', inLanguage: ['tr', 'en'], publisher: { '@id': `${SITE}/#organization` } },
      { '@type': 'WebPage', '@id': `${url}#page`, url, name: c.title, description: c.description, inLanguage: c.lang, dateModified: c.updatedISO, isPartOf: { '@id': `${SITE}/#website` }, about: { '@id': `${SITE}/#app` }, primaryImageOfPage: `${SITE}${A}share-${c.lang}.png` },
      { '@type': 'SoftwareApplication', '@id': `${SITE}/#app`, name: 'Jeeta', url: `${SITE}/`, applicationCategory: 'BusinessApplication', operatingSystem: 'Web', inLanguage: ['tr', 'en'], description: c.lead, featureList: c.modules.flatMap(g => g.items.map(([n, d]) => `${n}: ${d}`)), screenshot: ['inbox', 'studio', 'sales'].map(k => `${SITE}${A}${k}-${c.lang}.webp`), publisher: { '@id': `${SITE}/#organization` } },
    ],
  };
  return `<!doctype html>
<html lang="${c.lang}">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>${c.title}</title>
  <meta name="description" content="${c.description}">
  <link rel="canonical" href="${url}">
  <link rel="alternate" hreflang="tr" href="${SITE}/">
  <link rel="alternate" hreflang="en" href="${SITE}/en/">
  <link rel="alternate" hreflang="x-default" href="${SITE}/">
  <meta name="robots" content="index, follow, max-image-preview:large">
  <meta name="theme-color" content="#ffffff">
  <meta property="og:type" content="website">
  <meta property="og:site_name" content="Jeeta">
  <meta property="og:locale" content="${c.locale}">
  <meta property="og:url" content="${url}">
  <meta property="og:title" content="${c.title}">
  <meta property="og:description" content="${c.description}">
  <meta property="og:image" content="${SITE}${A}share-${c.lang}.png">
  <meta property="og:image:width" content="1200">
  <meta property="og:image:height" content="630">
  <meta property="og:image:alt" content="${c.shareAlt}">
  <meta name="twitter:card" content="summary_large_image">
  <link rel="icon" type="image/png" sizes="96x96" href="${A}mark-96.png">
  <link rel="apple-touch-icon" href="${A}mark-180.png">
  <link rel="preload" href="${A}ibm-plex-sans-latin.woff2" as="font" type="font/woff2" crossorigin>
  <link rel="stylesheet" href="${A}landing.css?v=${version('landing.css')}">
  <script type="module" src="${A}story.js?v=${version('story.js')}"></script>
  <script type="application/ld+json">${JSON.stringify(data)}</script>
</head>
<body>
<a class="skip" href="#main">${c.skip}</a>
<header class="top wrap">
  <a class="brand" href="${c.path}"><img src="${A}mark-96.png" width="32" height="32" alt="">Jeeta</a>
  <nav class="sections" aria-label="${c.navLabel}">${c.nav.map(([h, t]) => `<a href="#${h}">${t}</a>`).join('')}</nav>
  <nav class="account" aria-label="${c.accountLabel}"><a href="${c.other.path}" lang="${c.other.lang}" hreflang="${c.other.lang}">${c.other.label}</a><a href="/login">${c.login}</a><a class="button light small" href="/register">${c.register}</a></nav>
</header>
<main id="main">
  <div class="story" data-label="${c.label.join('|')}">
    <div class="ground" aria-hidden="true"><div class="stage"><img class="poster" src="${A}poster.webp" width="1000" height="777" alt=""><canvas></canvas><div class="finder"></div><div class="flash"></div></div></div>
    <section class="chapter hero"><div class="pin wrap">
      <div class="say">
        <h1>${c.h1}</h1>
        <p class="lead">${c.lead}</p>
        <p class="actions"><a class="button light" href="/register">${c.registerLong}</a><a href="#${c.nav[0][0]}">${c.see}</a></p>
      </div>
      <fieldset class="glaze"><legend>${c.glaze.ask}</legend>${c.glaze.colors.map(([n, hex], i) => `<label><input type="radio" name="glaze" value="${n}" data-hex="${hex}"${i ? '' : ' checked'}><i style="background:${hex}"></i><span>${n}</span></label>`).join('')}</fieldset>
    </div></section>
${c.story.map(s => `    <section class="chapter" id="${s.id}"><div class="pin wrap">
      <div class="say"><h2>${nb(s.title)}</h2><p>${s.text}</p></div>
      <div class="card c-${s.kind}"><p class="module">${icon(s.kind)}${s.card.name}</p>${cards[s.kind](s.card, c)}</div>
    </div></section>`).join('\n')}
    <p class="sample wrap">${c.sample}</p>
  </div>

  <section class="screens">
    <div class="wrap head"><div><h2>${c.screensTitle}</h2><p>${c.screensText}</p></div><p class="turn"><button type="button" aria-label="${c.prev}">←</button><button type="button" aria-label="${c.next}">→</button></p></div>
    <div class="reel" tabindex="0" role="group" aria-label="${c.screensTitle}">
${c.screens.map(([k, name, text, alt]) => `      <figure>${shot(k, alt, c.lang)}<figcaption><h3>${icon(k)}${name}</h3><p>${text}</p></figcaption></figure>`).join('\n')}
    </div>
  </section>

  <section class="agent" id="${c.agent.id}">
    <div class="wrap agent-in">
      <div>
        <h2>${c.agent.title}</h2>
        ${c.agent.text.map(p => `<p>${p}</p>`).join('\n        ')}
      </div>
      <div class="rules">
        <h3>${c.agent.caption}</h3>
        <ul>
${c.agent.rows.map(([name, mode, asks, free]) => `          <li><strong>${name}</strong><span class="says">${asks}</span>${mode === 2 ? `<span class="always">${c.agent.always}</span>` : `<label class="switch"><input type="checkbox" role="switch" checked data-asks="${asks}" data-free="${free}" data-start="${mode}"><i></i>${c.agent.ask}</label>`}</li>`).join('\n')}
        </ul>
        <p>${c.agent.note}</p>
      </div>
    </div>
  </section>

  <section class="modules wrap" id="${c.nav[2][0]}">
    <h2>${c.modulesTitle}</h2>
    <p class="intro">${c.modulesText}</p>
    <div class="groups">
${c.modules.map((g, i) => `      <div>
        ${list(g.name, g.items)}${i === c.modules.length - 1 ? list(c.connectTitle, c.connect) : ''}
      </div>`).join('\n')}
    </div>
  </section>

  <section class="fit wrap">
    <div><h2>${c.fit[0]}</h2><ul>${c.fitList.map(x => `<li>${x}</li>`).join('')}</ul></div>
    <div><h2>${c.fit[1]}</h2><ul>${c.unfitList.map(x => `<li>${x}</li>`).join('')}</ul></div>
  </section>

  <section class="faq wrap" id="${c.nav[3][0]}">
    <h2>${c.faqTitle}</h2>
    <div>
${c.faq.map(([q, a]) => `      <article><h3>${q}</h3><p>${a}</p></article>`).join('\n')}
    </div>
  </section>

  <section class="start">
    <img src="${A}parcel.webp" width="1101" height="860" alt="" loading="lazy" decoding="async">
    <div class="wrap">
      <h2>${c.startTitle}</h2>
      <ol>${c.start.map(([b, t]) => `<li><strong>${b}</strong> ${t}</li>`).join('')}</ol>
      <p class="actions"><a class="button light" href="/register">${c.registerLong}</a><a href="/login">${c.haveAccount}</a></p>
    </div>
  </section>
</main>
<footer class="wrap">
  <p><strong>Jeeta</strong> ${c.footer}</p>
  <nav aria-label="${c.legalLabel}"><a href="/privacy">${c.legal[0]}</a><a href="/terms">${c.legal[1]}</a><a href="/data-deletion">${c.legal[2]}</a></nav>
  <p>${c.updated}</p>
</footer>
</body>
</html>
`;
};

mkdirSync(new URL('en/', here), { recursive: true });
writeFileSync(new URL('index.html', here), page(tr));
writeFileSync(new URL('en/index.html', here), page(en));
