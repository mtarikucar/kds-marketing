// Writes index.html and en/index.html, the same page: /en/ is an address already shared and found,
// and its canonical link points at /. No dependencies: node site/landing/build.mjs
// The how-to page and the blog are written with the panel (pages.mjs, called by rust/panel/vite.config.ts).
import { mkdirSync, writeFileSync } from 'node:fs';
import c, { modules, shelf } from './content.mjs';
import { A, SITE, document, icon, symbols } from './layout.mjs';

const here = new URL('.', import.meta.url);
const shots = { store: [2238, 1600, 780, 1268], studio: [2238, 1600, 780, 1268], inbox: [1998, 1520, 780, 1400] };
const shot = (k, alt) => {
  const [w, h, pw, ph] = shots[k];
  return `<picture><source media="(max-width: 640px)" srcset="${A}${k}-en-phone.webp" width="${pw}" height="${ph}"><img src="${A}${k}-en.webp" width="${w}" height="${h}" loading="lazy" decoding="async" alt="${alt}"></picture>`;
};
const first = modules[c.first]; const full = m => m.full || m.name;
const said = (tag, what) => `<${tag} data-m="${what}">${what === 'name' ? full(first) : first[what]}</${tag}>`;
const agentName = `<b class="agent-name" data-agent style="--dot:${c.agents[0].color}">${c.agents[0].name}</b>`;
const jobs = Object.entries(modules).filter(([, m]) => m.ask);
const line = m => m.line.slice(2).flatMap((_, i) => (i % 2 ? [] : [[modules[m.line[i]].name, m.line[i + 1], modules[m.line[i + 2]].name]]));
// The cards beside the stage. data-at is how far into the chapter a part appears; without the stage all of it is there.
const cards = {
  plug: k => `<p class="module"><svg class="icon" viewBox="0 0 24 24" aria-hidden="true"><use href="#i-${c.first}" data-icon/></svg><span>${said('b', 'name')}<small>${k.made}</small></span></p><p class="body">${said('span', 'job')}</p><dl class="facts"><div><dt>${k.takes}</dt>${said('dd', 'takes')}</div><div><dt>${k.gives}</dt>${said('dd', 'gives')}</div><div><dt>${k.at}</dt><dd>${agentName}</dd></div></dl><fieldset class="pick seats"><legend>${k.pick}</legend>${c.agents.map((a, i) => `<label><input type="radio" name="agent" value="${i}"${i ? '' : ' checked'}><i style="background:${a.color}"></i><span>${a.name}</span></label>`).join('')}</fieldset>`,
  flow: k => `<p class="module"><b>${k.card}</b></p><ol class="links">${line(first).map(([a, what, b]) => `<li><b>${a}</b><span>${what}</span><b>${b}</b></li>`).join('')}</ol>`,
  build: k => `<p class="field"><label for="own">${k.name}</label><input id="own" maxlength="18" placeholder="${k.example}" autocomplete="off" spellcheck="false"></p><dl class="facts tall">${k.rows.map(([a, b], i) => `<div data-at="${(0.08 + i * 0.16).toFixed(2)}"><dt>${a}</dt><dd>${b}</dd></div>`).join('')}</dl>`,
  sell: k => `<p class="module"><i class="box"></i><span><b data-own>${k.own}</b><small>${c.words.yourBy}</small></span></p><fieldset class="ways"><legend>${k.ask}</legend>${k.ways.map(([a, b], i) => `<label><input type="radio" name="way"${i ? '' : ' checked'}><span><b>${a}</b><small>${b}</small></span></label>`).join('')}</fieldset><p class="foot">${k.foot}</p>`,
  far: k => `<div class="body"><h3>${k.now}</h3><p>${k.today}</p></div><div class="then"><h3>${k.then}</h3><ul>${c.words.far.map(x => `<li>${x}</li>`).join('')}</ul></div>`,
};
const hall = JSON.stringify({ first: c.first, modules, shelf, agents: c.agents, words: { ...c.words, ways: c.story.find(s => s.ways).ways.map(w => w[2]) } }).replaceAll('&', '&amp;').replaceAll("'", '&#39;');

const html = document({
  path: '/', title: c.title, description: c.description, script: 'story.js', shareAlt: c.shareAlt,
  graph: [
    { '@type': 'WebPage', '@id': `${SITE}/#page`, url: `${SITE}/`, name: c.title, description: c.description, inLanguage: 'en', dateModified: c.updatedISO, isPartOf: { '@id': `${SITE}/#website` }, about: { '@id': `${SITE}/#app` }, primaryImageOfPage: `${SITE}${A}share-en.png` },
    { '@type': 'SoftwareApplication', '@id': `${SITE}/#app`, name: 'Jeeta', url: `${SITE}/`, applicationCategory: 'BusinessApplication', operatingSystem: 'Web', inLanguage: 'en', description: c.lead, featureList: Object.values(modules).map(m => `${full(m)}: ${m.job}`), screenshot: c.screens.map(([k]) => `${SITE}${A}${k}-en.webp`), publisher: { '@id': `${SITE}/#organization` } },
  ],
  body: `${symbols(Object.keys(modules))}
<main id="main">
  <div class="story" data-hall='${hall}'>
    <div class="ground" aria-hidden="true"><div class="stage"><img class="poster" src="${A}poster.webp" width="1920" height="1080" alt=""><canvas></canvas></div></div>
    <section class="chapter hero"><div class="pin wrap">
      <div class="say">
        <h1>${c.h1}</h1>
        <p class="lead">${c.lead}</p>
        <p class="actions"><a class="button light" href="/register">Create your account</a><a href="#${c.story[0].id}">${c.see}</a></p>
      </div>
      <fieldset class="pick jobs"><legend>${c.need}</legend>${jobs.map(([id, m]) => `<label><input type="radio" name="job" value="${id}"${id === c.first ? ' checked' : ''}><span>${m.ask}</span></label>`).join('')}</fieldset>
    </div></section>
${c.story.map(s => `    <section class="chapter${s.wide ? ' wide' : ''}" id="${s.id}"><div class="pin wrap">
      <div class="say"><h2>${s.title}</h2><p>${s.text}</p></div>
      <div class="card c-${s.kind}">${cards[s.kind](s)}</div>
    </div></section>`).join('\n')}
    <p class="sample wrap">${c.sample}</p>
  </div>

  <section class="modules wrap" id="modules">
    <h2>${c.modulesTitle}</h2>
    <ul class="tiles">
${Object.entries(modules).map(([id, m]) => `      <li><a href="/how-to-use/#${id}">${icon(id)}<b>${full(m)}</b><span>${m.job}</span></a></li>`).join('\n')}
      <li class="free"><a href="#build"><b>${c.free[0]}</b><span>${c.free[1]}</span></a></li>
    </ul>
    <p class="connect"><strong>${c.connect[0]}</strong> ${c.connect[1]}</p>
  </section>

  <section class="screens">
    <div class="wrap head"><div><h2>${c.screensTitle}</h2><p>${c.screensText}</p></div><p class="turn"><button type="button" aria-label="${c.prev}">←</button><button type="button" aria-label="${c.next}">→</button></p></div>
    <div class="reel" tabindex="0" role="group" aria-label="${c.screensTitle}">
${c.screens.map(([k, name, alt]) => `      <figure>${shot(k, alt)}<figcaption><h3>${icon(k === 'studio' ? 'content' : k)}${name}</h3></figcaption></figure>`).join('\n')}
    </div>
  </section>

  <section class="faq wrap" id="questions">
    <h2>${c.faqTitle}</h2>
    <div>
${c.faq.map(([q, a], i) => `      <details${i ? '' : ' open'}><summary><h3>${q}</h3></summary><p>${a}</p></details>`).join('\n')}
    </div>
  </section>

  <section class="start">
    <img src="${A}plugged.webp" width="1200" height="711" alt="" loading="lazy" decoding="async">
    <div class="wrap">
      <h2>${c.startTitle}</h2>
      <ol>${c.start.map(t => `<li><strong>${t}</strong></li>`).join('')}</ol>
      <p class="actions"><a class="button light" href="/register">Create your account</a><a href="/how-to-use/">How to use Jeeta</a></p>
    </div>
  </section>
</main>`,
});
mkdirSync(new URL('en/', here), { recursive: true });
writeFileSync(new URL('index.html', here), html);
writeFileSync(new URL('en/index.html', here), html);
