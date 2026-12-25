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
  flow: '<rect width="8" height="8" x="3" y="3" rx="2"/><path d="M7 11v4a2 2 0 0 0 2 2h4"/><rect width="8" height="8" x="13" y="13" rx="2"/>',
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

const agentName = c => `<b class="agent-name" data-agent style="--dot:${c.agents[0].color}">${c.agents[0].name}</b>`;
const picker = (c, name, legend) => `<fieldset class="pick"><legend>${legend}</legend>${c.agents.map((a, i) => `<label><input type="radio" name="${name}" value="${i}"${i ? '' : ' checked'}><i style="background:${a.color}"></i><span>${a.name}</span></label>`).join('')}</fieldset>`;
// The cards beside the stage. data-at is how far into the chapter a part appears; without the stage all of it is there.
const cards = {
  reads: k => `<div class="body"><h3>${k.head}</h3></div><dl class="facts">${k.rows.map(([a, b], i) => `<div data-at="${(0.06 + i * 0.13).toFixed(2)}"><dt>${a}</dt><dd>${b}</dd></div>`).join('')}</dl>`,
  swap: (k, c) => `<p class="body sum"><span>${k.now}</span>${agentName(c)}</p><dl class="facts same">${k.rows.map(([a, b]) => `<div><dt>${a}</dt><dd>${b}</dd><dd class="done">${k.same}</dd></div>`).join('')}</dl>${picker(c, 'agent-2', c.pickAgain)}`,
  flow: k => `<ol class="links">${k.rows.map(([a, b, what], i) => `<li data-at="${(0.06 + i * 0.13).toFixed(2)}"><b>${a}</b><span>${what}</span><b>${b}</b></li>`).join('')}</ol>`,
  gate: (k, c) => `<div class="body"><h3>${k.head}</h3><p>${k.when}</p><p class="by">${k.by} ${agentName(c)}</p></div><div class="foot"><span class="wait">${k.wait}</span><button type="button" class="ok">${k.button}</button><span class="done">${k.done}</span></div>`,
  far: (k, c) => `<div class="body"><h3>${k.now}</h3></div><dl class="facts now">${k.today.map(([a, b]) => `<div><dt>${a}</dt><dd>${b}</dd></div>`).join('')}</dl><div class="then"><h3>${k.then}</h3><ul>${c.words.far.map(x => `<li>${x}</li>`).join('')}</ul></div>`,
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
  <div class="story" data-agents='${JSON.stringify(c.agents)}' data-words='${JSON.stringify(c.words)}'>
    <div class="ground" aria-hidden="true"><div class="stage"><img class="poster" src="${A}poster.webp" width="1200" height="1043" alt=""><canvas></canvas></div></div>
    <section class="chapter hero"><div class="pin wrap">
      <div class="say">
        <h1>${c.h1}</h1>
        <p class="lead">${c.lead}</p>
        <p class="actions"><a class="button light" href="/register">${c.registerLong}</a><a href="#${c.nav[0][0]}">${c.see}</a></p>
      </div>
      ${picker(c, 'agent-1', c.pick)}
    </div></section>
${c.story.map(s => `    <section class="chapter${['flow', 'gate', 'far'].includes(s.kind) ? ' wide' : ''}" id="${s.id}"><div class="pin wrap">
      <div class="say"><h2>${nb(s.title)}</h2><p>${s.text}</p></div>
      <div class="card c-${s.kind}">${s.card.icon ? `<p class="module">${icon(s.card.icon)}${s.card.name}</p>` : ''}${cards[s.kind](s.card, c)}</div>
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
    <img src="${A}plugged.webp" width="1200" height="711" alt="" loading="lazy" decoding="async">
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
