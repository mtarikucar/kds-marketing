// Runs the stage behind the first chapters. The words are all in the page already; without WebGL, or
// when the visitor asked for less motion, the page stays as it is, with a still picture.
import { createStage } from './scene.mjs';

const $ = (q, from = document) => from.querySelector(q);
const $$ = (q, from = document) => [...from.querySelectorAll(q)];
const clamp = t => Math.min(1, Math.max(0, t));
const smooth = (t, a = 0, b = 1) => { const x = clamp((t - a) / (b - a)); return x * x * (3 - 2 * x); };
const story = $('.story');
const chapters = $$('.chapter');
const agents = JSON.parse(story.dataset.agents);

// The switches, the row of screens and the names work with or without the stage.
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
  const canvas = $('.stage canvas'); const radios = $$('.pick input');
  const phone = began === 'phone';
  const stage = createStage(canvas, { phone, agents, words: JSON.parse(story.dataset.words), pick: 0 });
  const { set } = stage;
  document.documentElement.classList.add('live');
  $('.poster').remove();

  // One choice, shown in every picker, in the cards and in the module itself.
  const choose = i => {
    stage.choose(i);
    for (const r of radios) r.checked = +r.value === i;
    for (const s of $$('[data-agent]')) { s.textContent = agents[i].name; s.style.setProperty('--dot', agents[i].color); }
  };
  let byHand = false;
  for (const r of radios) r.addEventListener('change', () => { byHand = true; choose(+r.value); });

  let width = 0; let height = 0; let seen = true;
  const place = () => stage.fit(chapters.map(c => {
    const pin = $('.pin', c).getBoundingClientRect().top;
    return [$('.say', c).getBoundingClientRect().bottom - pin, $(':scope > .pick, .card', $('.pin', c)).getBoundingClientRect().top - pin];
  }));
  const size = () => {
    const box = canvas.parentElement.getBoundingClientRect();
    if (box.width === width && box.height === height) return;
    width = box.width; height = box.height; stage.resize(width, height, Math.min(devicePixelRatio, phone ? 2 : 1.75));
    if (phone) place();
  };
  size(); addEventListener('resize', size);
  document.fonts?.load('600 60px "IBM Plex Sans"').then(() => { stage.letter(); if (phone) place(); });
  new IntersectionObserver(([e]) => { seen = e.isIntersecting; if (seen) requestAnimationFrame(frame); }).observe($('.stage'));

  // An agent can be picked from the rack; elsewhere a drag turns the stage a little.
  let angle = 0; let held = null; let moved = 0;
  const free = e => !e.target.closest('a,button,label,input,h1,h2,p,.card');
  story.addEventListener('pointerdown', e => { if (free(e)) { held = e.clientX; moved = 0; } });
  addEventListener('pointermove', e => {
    if (held !== null) { const by = e.clientX - held; moved += Math.abs(by); angle = Math.max(-32, Math.min(32, angle - by * 0.12)); held = e.clientX; }
    else if (e.pointerType === 'mouse' && soft.at < 0.4) story.classList.toggle('over', free(e) && stage.hit(e.clientX, e.clientY) >= 0);
  });
  addEventListener('pointerup', e => { if (held !== null && moved < 6 && (soft.at < 0.4 || Math.abs(soft.at - 2) < 0.5)) { const i = stage.hit(e.clientX, e.clientY); if (i >= 0) { byHand = true; choose(i); } } held = null; });
  addEventListener('pointercancel', () => { held = null; });

  const door = $('.c-gate'); let opened = false;
  $('.ok', door).addEventListener('click', () => { opened = true; });

  const steps = $$('.chapter [data-at]').map(el => ({ el, chapter: chapters.indexOf(el.closest('.chapter')), at: +el.dataset.at }));
  const q = chapters.map(() => 0); const soft = { at: 0, q: chapters.map(() => 0) };
  let last = 0; let swapped = false; let still = 0;

  function read(dt) {
    const vh = innerHeight; let at = 0;
    chapters.forEach((c, i) => { const r = c.getBoundingClientRect(); q[i] = clamp(-r.top / Math.max(1, r.height - vh)); if (i) at += clamp((vh - r.top) / vh); });
    const k = 1 - Math.exp(-dt * 8);
    soft.at += (at - soft.at) * k; q.forEach((v, i) => { soft.q[i] += (v - soft.q[i]) * k; });
    for (const s of steps) s.el.classList.toggle('on', q[s.chapter] >= s.at || at > s.chapter + 0.02);
    // The swap happens by itself once, unless the visitor has been swapping already.
    if (q[2] > 0.34 && !swapped) { swapped = true; if (!byHand) choose((stage.chosen + 1) % agents.length); }
    if (at < 3.4) opened = false;
    const pass = opened || q[4] > 0.82 || at > 4.05;
    set.approved = pass; door.classList.toggle('approved', pass);
  }

  function frame(now) {
    if (!seen) { last = 0; return; }
    const dt = last ? Math.min(0.05, (now - last) / 1000) : 0.016; last = now;
    read(dt); size();
    const a = soft.at; const s = soft.q;
    set.at = a;
    set.open = Math.max(0, smooth(a, 0.55, 1) - smooth(a, 1.3, 1.85));
    set.rack = Math.max(1 - smooth(a, 0.15, 0.6), Math.min(smooth(a, 1.5, 1.95), 1 - smooth(a, 2.05, 2.5)));
    set.line = a > 3 ? 1 : clamp(smooth(a, 2.35, 3) * 0.5 + s[3] * 0.9);
    set.gate = smooth(a, 3.45, 3.95) * (1 - smooth(a, 4.5, 4.9));
    // At the gate the rest of the line steps back.
    set.alone = smooth(a, 3.35, 3.9) * (1 - smooth(a, 4.3, 4.95));
    set.far = clamp((a - 4.7) * 0.8 + s[5] * 1.3);
    if (held === null) angle *= Math.exp(-dt * 0.9);
    still += dt; stage.turn(angle + Math.sin(still * 0.28) * 2.2);
    stage.render(dt);
    requestAnimationFrame(frame);
  }
  if (location.hostname === '127.0.0.1') window.stageForTests = { stage, choose, soft, run(n) { for (let i = 0; i < n; i++) { last = 0; stage.render(0.05); } } };
}

if (began !== 'still' && !matchMedia('(prefers-reduced-motion: reduce)').matches) {
  try { start(); } catch (e) { document.documentElement.classList.remove('live'); console.warn('Stage not shown:', e.message); }
}
