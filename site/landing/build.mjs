// Writes index.html and en/index.html, the same page: /en/ is an address already shared and found,
// and its canonical link points at /. No dependencies: node site/landing/build.mjs
// The how-to page and the blog are written with the panel (pages.mjs, called by rust/panel/vite.config.ts).
import { mkdirSync, writeFileSync } from 'node:fs';
import c, { front, modules, order } from './content.mjs';
import how from './how-to.mjs';
import { A, SITE, document, esc } from './layout.mjs';

const here = new URL('.', import.meta.url);
const P = `${A}modules/`;
const full = m => m.full || m.name;
const pic = (id, lazy = true) => `<img src="${P}${id}.webp" width="960" height="720" alt=""${lazy ? ' loading="lazy"' : ''} decoding="async">`;
const first = modules[front[0]];
const screens = { content: 'studio', inbox: 'inbox' };
const price = id => (id === 'strategy' ? c.always : { price: c.price, priceLong: c.priceLong, add: c.add });
const sheet = ([id, m]) => [id, { name: full(m), job: m.job, takes: m.takes, gives: m.gives, say: how.say[id], ...price(id), with: m.with, screen: screens[id] && [screens[id], c.screens.find(s => s[0] === screens[id])[2]] }];
const data = JSON.stringify({ pictures: P, front, modules: Object.fromEntries(Object.entries(modules).map(sheet)) }).replaceAll('&', '&amp;').replaceAll("'", '&#39;');
const card = id => { const m = modules[id]; return `<li data-id="${id}" data-kind="${m.kind}" data-words="${esc(`${full(m)} ${m.job} ${m.words}`)}" style="view-transition-name:m-${id}"><a href="/how-to-use/#${id}" data-open="${id}"><span class="pic">${pic(id, order.indexOf(id) > 3)}</span><b>${full(m)}</b><span class="job">${m.job}</span><small>${c.by}<i>${price(id).price}</i></small></a></li>`; };

const html = document({
  path: '/', title: c.title, description: c.description, script: 'story.js', shareAlt: c.shareAlt,
  graph: [
    { '@type': 'WebPage', '@id': `${SITE}/#page`, url: `${SITE}/`, name: c.title, description: c.description, inLanguage: 'en', dateModified: c.updatedISO, isPartOf: { '@id': `${SITE}/#website` }, about: { '@id': `${SITE}/#app` }, primaryImageOfPage: `${SITE}${A}share-en.png` },
    { '@type': 'SoftwareApplication', '@id': `${SITE}/#app`, name: 'Jeeta', url: `${SITE}/`, applicationCategory: 'BusinessApplication', operatingSystem: 'Web', inLanguage: 'en', description: c.description, featureList: order.map(id => `${full(modules[id])}: ${modules[id].job}`), screenshot: Object.values(screens).map(k => `${SITE}${A}${k}-en.webp`), publisher: { '@id': `${SITE}/#organization` } },
  ],
  body: `<main id="main" class="store" data-store='${data}'>
  <div class="bar wrap"><div><h1>${c.h1}</h1><p>${c.lead}</p></div>
    <form class="find" role="search"><svg class="icon" viewBox="0 0 24 24" aria-hidden="true"><circle cx="11" cy="11" r="7"/><path d="m20 20-4-4"/></svg><input id="find" type="search" placeholder="${c.find}" aria-label="${c.find}" autocomplete="off" spellcheck="false"></form>
  </div>

  <section class="front" aria-label="${c.front}"><div class="wrap">
    <div class="stand">${pic(front[0], false)}<canvas aria-hidden="true"></canvas></div>
    <div class="about">
      <p class="by">${c.by}</p>
      <h2 data-f="name">${full(first)}</h2>
      <p class="lead" data-f="job">${first.job}</p>
      <dl class="ports"><div><dt>${c.takes}</dt><dd data-f="takes">${first.takes}</dd></div><div><dt>${c.gives}</dt><dd data-f="gives">${first.gives}</dd></div></dl>
      <p class="actions"><a class="button" href="/register">${c.add}</a><a class="more" href="/how-to-use/#${front[0]}">${c.more}</a></p>
      <p class="price">${c.priceLong}</p>
    </div>
    <div class="thumbs">${front.map((id, i) => `<a href="/how-to-use/#${id}"${i ? '' : ' aria-current="true"'}>${pic(id, false)}<span>${modules[id].name}</span></a>`).join('')}</div>
    <button class="hold" type="button" aria-pressed="false" aria-label="${c.pause}"></button>
  </div></section>

  <section class="modules wrap" id="modules">
    <div class="head"><h2>${c.modulesTitle}</h2>
      <fieldset class="kinds"><legend class="hid">${c.kind}</legend>${c.kinds.map(([k, t], i) => `<label><input type="radio" name="kind" value="${k}"${i ? '' : ' checked'}><span>${t}</span></label>`).join('')}</fieldset>
      <p id="found" role="status"></p></div>
    <ul class="cards">
${order.map(id => `      ${card(id)}`).join('\n')}
      <li class="yours" style="view-transition-name:m-yours"><a href="/blog/build-and-offer-a-module/"><span class="pic">${pic('yours')}</span><b><span>${c.free[0]}</span><span>${c.none[0]}</span></b><span class="job"><span>${c.free[1]}</span><span>${c.none[1]}</span></span></a></li>
    </ul>
  </section>

  <section class="sets"><div class="wrap">
    <h2>${c.setsTitle}</h2>
    <ul>
${c.sets.map(([name, ids]) => `      <li><h3>${name}</h3><ol>${ids.map(id => `<li><a href="/how-to-use/#${id}" data-open="${id}">${pic(id)}<span>${modules[id].name}</span></a></li>`).join('')}</ol></li>`).join('\n')}
    </ul>
  </div></section>

  <section class="sell wrap" id="sell">
    ${pic('yours')}
    <div><h2>${c.sell.title}</h2><p class="lead">${c.sell.text}</p>
    <p class="actions"><a class="button" href="${c.sell.go[0]}">${c.sell.go[1]}</a><a href="${c.sell.see[0]}">${c.sell.see[1]}</a></p></div>
  </section>

  <dl class="connect wrap">${c.connect.map(([a, b]) => `<div><dt>${a}</dt><dd>${b}</dd></div>`).join('')}</dl>

  <dialog class="sheet" aria-labelledby="sheet-name"><div>
    <button class="close" type="button" aria-label="${c.close}"><svg class="icon" viewBox="0 0 24 24" aria-hidden="true"><path d="M5 5l14 14M19 5 5 19"/></svg></button>
    <div class="pic"><img alt="" width="960" height="720"></div>
    <div class="about">
      <p class="by">${c.by}</p>
      <h2 id="sheet-name" data-s="name" tabindex="-1"></h2>
      <p class="lead" data-s="job"></p>
      <p class="actions"><a class="button" href="/register" data-s="add"></a><span class="price" data-s="priceLong"></span></p>
      <h3>${c.say}</h3><blockquote data-s="say"></blockquote>
      <dl class="ports"><div><dt>${c.takes}</dt><dd data-s="takes"></dd></div><div><dt>${c.gives}</dt><dd data-s="gives"></dd></div></dl>
      <h3 class="withs">${c.with}</h3><div class="with"></div>
    </div>
    <figure class="screen" hidden><img alt="" width="2238" height="1600"><figcaption>${c.screen}</figcaption></figure>
  </div></dialog>
</main>`,
});
mkdirSync(new URL('en/', here), { recursive: true });
writeFileSync(new URL('index.html', here), html);
writeFileSync(new URL('en/index.html', here), html);
