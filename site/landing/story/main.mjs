// Runs the stage behind the first chapters. The words are all in the page already; without WebGL, or
// when the visitor asked for less motion, the page stays as it is, with a still picture.
import { createStage } from './scene.mjs';

const $ = (q, from = document) => from.querySelector(q);
const $$ = (q, from = document) => [...from.querySelectorAll(q)];
const clamp = t => Math.min(1, Math.max(0, t));
const smooth = (t, a = 0, b = 1) => { const x = clamp((t - a) / (b - a)); return x * x * (3 - 2 * x); };
const story = $('.story');
const chapters = $$('.chapter');
const lang = document.documentElement.lang;

// The switches and the row of screens work with or without the stage.
for (const box of $$('.switch input')) {
  const show = () => { $('.says', box.closest('li')).textContent = box.checked ? box.dataset.asks : box.dataset.free; };
  box.checked = box.dataset.start === '1'; box.addEventListener('change', show); show();
}
{
  const reel = $('.reel'); const [prev, next] = $$('.turn button');
  const go = by => reel.scrollBy({ left: by * $('figure', reel).offsetWidth, behavior: matchMedia('(prefers-reduced-motion: reduce)').matches ? 'auto' : 'smooth' });
  const ends = () => { prev.disabled = reel.scrollLeft < 8; next.disabled = reel.scrollLeft > reel.scrollWidth - reel.clientWidth - 8; };
  prev.addEventListener('click', () => go(-1)); next.addEventListener('click', () => go(1)); reel.addEventListener('scroll', ends, { passive: true }); ends();
}

// Three layouts: side by side, words above and card below, and the still page for a phone on its side.
const mode = () => (innerHeight < 480 ? 'still' : innerWidth < 901 ? 'phone' : 'desk');
const began = mode();
addEventListener('resize', () => { if (mode() !== began && (began === 'still' || mode() === 'still' || matchMedia('(pointer: coarse)').matches)) location.reload(); });

function start() {
  const canvas = $('.stage canvas'); const radios = $$('.glaze input');
  const phone = mode() === 'phone';
  const label = g => story.dataset.label.replace('{g}', g).split('|');
  const stage = createStage(canvas, { phone, label: label(radios[0].value) });
  const { set, glaze } = stage;
  document.documentElement.classList.add('live');
  $('.poster').remove();

  let width = 0; let height = 0; let seen = true; let shotDue = true;
  const place = () => stage.fit(chapters.map(c => {
    const pin = $('.pin', c).getBoundingClientRect().top;
    return [$('.say', c).getBoundingClientRect().bottom - pin, $('.glaze, .card', c).getBoundingClientRect().top - pin];
  }));
  const size = () => {
    const box = canvas.parentElement.getBoundingClientRect();
    if (box.width === width && box.height === height) return;
    width = box.width; height = box.height; stage.resize(width, height, Math.min(devicePixelRatio, phone ? 2 : 1.75));
    if (phone) place();
  };
  size(); addEventListener('resize', size);
  new IntersectionObserver(([e]) => { seen = e.isIntersecting; if (seen) requestAnimationFrame(frame); }).observe($('.stage'));

  // The glaze the visitor picked follows the mug into every card.
  let pour = 0; const pick = radios.find(r => r.checked);
  glaze.uNew.value.set(pick.dataset.hex); glaze.uWet.value = 1;
  const rename = r => {
    for (const s of $$('[data-g]')) s.textContent = s.dataset.g ? r.value[0].toLocaleUpperCase(lang) + r.value.slice(1) : r.value;
    stage.box.userData.write(label(r.value));
  };
  document.fonts?.ready.then(() => { rename(radios.find(r => r.checked)); if (phone) place(); });
  for (const r of radios) r.addEventListener('change', () => {
    glaze.uOld.value.copy(glaze.uNew.value); glaze.uOldGlazed.value = born < 3.6 ? 0 : 1; glaze.uNew.value.set(r.dataset.hex);
    if (born >= 2.2) { pour = 0.001; glaze.uFlow.value = 0; }
    rename(r); shotDue = true;
  });

  // Turning the mug by hand.
  let angle = 0; let push = 0; let held = null; const hero = chapters[0];
  hero.addEventListener('pointerdown', e => { if (!e.target.closest('a,button,label,input,h1,p')) held = e.clientX; });
  addEventListener('pointermove', e => { if (held === null) return; push = (e.clientX - held) * 0.009; angle += push; held = e.clientX; });
  for (const n of ['pointerup', 'pointercancel']) addEventListener(n, () => { held = null; });

  const ok = $('.c-studio .ok'); const studio = $('.c-studio');
  ok.addEventListener('click', () => studio.classList.add('approved', 'by-hand'));

  const steps = $$('.chapter [data-at]').map(el => ({ el, chapter: chapters.indexOf(el.closest('.chapter')), at: +el.dataset.at }));
  const q = chapters.map(() => 0); const soft = { at: 0, q: chapters.map(() => 0) };
  let born = 0; let last = 0; let flashed = false; let lastQ = 0;

  function read(dt) {
    const vh = innerHeight; let at = 0;
    chapters.forEach((c, i) => { const r = c.getBoundingClientRect(); q[i] = clamp(-r.top / Math.max(1, r.height - vh)); if (i) at += clamp((vh - r.top) / vh); });
    const k = 1 - Math.exp(-dt * 9);
    soft.at += (at - soft.at) * k; q.forEach((v, i) => { soft.q[i] += (v - soft.q[i]) * k; });
    for (const s of steps) s.el.classList.toggle('on', q[s.chapter] >= s.at || at > s.chapter + 0.02);
    if (!studio.classList.contains('by-hand')) studio.classList.toggle('approved', q[1] > 0.8 || at > 1.05);
    if (lastQ < 0.24 && q[1] >= 0.24 && q[1] < 0.8 && !flashed) { story.classList.add('snap'); flashed = true; setTimeout(() => story.classList.remove('snap'), 700); }
    if (q[1] < 0.1) flashed = false;
    lastQ = q[1];
    story.classList.toggle('framing', at > 0.75 && at < 1.4 && q[1] < 0.55);
    studio.classList.toggle('shot', q[1] >= 0.24 || at > 1.02);
    story.style.setProperty('--paid', q[4] >= 0.5 || at > 4.02 ? 1 : q[4] >= 0.16 ? 0.5 : 0);
  }

  function frame(now) {
    if (!seen) { last = 0; return; }
    const dt = last ? Math.min(0.05, (now - last) / 1000) : 0.016; last = now;
    read(dt); size();
    born += dt;
    set.form = smooth(born, 0.25, 2.5);
    glaze.uWet.value = 1 - smooth(born, 2.1, 2.7);
    if (born < 4.2 && !pour) glaze.uFlow.value = smooth(born, 2.5, 4);
    if (pour) { pour = Math.min(1, pour + dt / 1.3); glaze.uFlow.value = pour * (2 - pour); if (pour === 1) { pour = 0; born = Math.max(born, 5); } }
    if (held === null) { push *= Math.exp(-dt * 3); angle += push * dt * 20; }
    angle += dt * (0.22 + 8.5 * (1 - smooth(born, 1.6, 3.2)));
    const s = soft.q; const rest = Math.round((angle + 0.5) / (Math.PI * 2)) * Math.PI * 2 - 0.5;
    const still = smooth(soft.at, 0.2, 0.9);
    set.again = smooth(s[5], 0.42, 0.98);
    set.spin = set.again > 0 ? now / 1000 * 6 : angle + (rest - angle) * still;
    set.at = soft.at; set.second = clamp((s[3] - 0.38) / 0.4); if (soft.at > 3.05) set.second = 1;
    set.pack = clamp((s[4] - 0.06) / 0.46); set.close = clamp((s[4] - 0.54) / 0.38); if (soft.at > 4.05) { set.pack = 1; set.close = 1; }
    set.ship = clamp(s[5] / 0.42);
    // The new lump is wet clay again, whatever colour came before.
    const glazeNow = glaze.uFlow.value; const oldNow = glaze.uOldGlazed.value; const wetNow = glaze.uWet.value;
    if (set.again > 0) { glaze.uFlow.value = 0; glaze.uOldGlazed.value = 0; glaze.uWet.value = 1; }
    stage.render();
    glaze.uFlow.value = glazeNow; glaze.uOldGlazed.value = oldNow; glaze.uWet.value = wetNow;
    if (shotDue && !pour && born > 4.2) { shotDue = false; const src = stage.photo(phone ? 360 : 480); for (const i of $$('[data-photo]')) i.src = src; }
    requestAnimationFrame(frame);
  }
  if (location.hostname === '127.0.0.1') window.stageForTests = { stage, skip() { born = 9; glaze.uFlow.value = 1; } };
}

if (began !== 'still' && !matchMedia('(prefers-reduced-motion: reduce)').matches) {
  try { start(); } catch (e) { document.documentElement.classList.remove('live'); console.warn('Stage not shown:', e.message); }
}
