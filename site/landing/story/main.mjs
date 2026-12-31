// Runs the stage behind the first chapters. The words are all in the page already; without WebGL, or
// when the visitor asked for less motion, the page stays as it is, with a still picture.
import { createStage } from './scene.mjs';
import { ease, follow, spring } from './parts.mjs';

const $ = (q, from = document) => from.querySelector(q);
const $$ = (q, from = document) => [...from.querySelectorAll(q)];
const clamp = t => Math.min(1, Math.max(0, t));
const smooth = (t, a = 0, b = 1) => { const x = clamp((t - a) / (b - a)); return x * x * (3 - 2 * x); };
const story = $('.story');
const chapters = $$('.chapter');

// The row of screens and the names work with or without the stage.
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

const { modules, shelf, agents, words, first } = JSON.parse(story.dataset.hall);
function start() {
  const canvas = $('.stage canvas'); const jobs = $$('input[name=job]'); const seats = $$('input[name=agent]');
  const phone = began === 'phone';
  const stage = createStage(canvas, { phone, agents, words, modules, shelf, pick: first });
  const { set } = stage;
  document.documentElement.classList.add('live');
  $('.poster').remove();

  // One module and one agent, the same in the pickers, in the cards and on the stage.
  const links = $('.links'); const blank = links.firstElementChild.cloneNode(true);
  const take = id => {
    const m = modules[id]; stage.take(id);
    for (const r of jobs) r.checked = r.value === id;
    for (const s of $$('[data-m]')) s.textContent = s.dataset.m === 'name' ? m.full || m.name : m[s.dataset.m];
    for (const s of $$('[data-icon]')) s.setAttribute('href', `#i-${id}`);
    links.replaceChildren(...m.line.slice(2).flatMap((_, i) => { if (i % 2) return []; const li = blank.cloneNode(true); [modules[m.line[i]].name, m.line[i + 1], modules[m.line[i + 2]].name].forEach((t, k) => { li.children[k].textContent = t; }); return [li]; }));
  };
  const seat = i => {
    stage.seat(i); for (const r of seats) r.checked = +r.value === i;
    for (const s of $$('[data-agent]')) { s.textContent = agents[i].name; s.style.setProperty('--dot', agents[i].color); }
  };
  let byHand = false;
  for (const r of jobs) r.addEventListener('change', () => take(r.value));
  for (const r of seats) r.addEventListener('change', () => { byHand = true; seat(+r.value); });
  const name = $('#own'); const call = () => { const t = name.value.trim() || name.placeholder; stage.name(t); for (const s of $$('[data-own]')) s.textContent = t; };
  name.addEventListener('input', call); name.addEventListener('keydown', e => { if (e.key === 'Enter') name.blur(); }); call();
  $$('input[name=way]').forEach((r, i) => r.addEventListener('change', () => stage.way(i)));

  let width = 0; let height = 0; let seen = true;
  // A slow graphics card gets fewer pixels, not fewer pictures a second.
  let less = 1; let slow = 0; const ratio = () => Math.max(0.8, Math.min(devicePixelRatio, phone ? 2 : 1.75) * less);
  const pace = ms => { slow = slow * 0.95 + (ms > 21 ? 0.05 : 0); if (slow > 0.6 && less > 0.5) { less *= 0.82; slow = 0; stage.resize(width, height, ratio()); } };
  const place = () => stage.fit(chapters.map(c => {
    const pin = $('.pin', c).getBoundingClientRect().top;
    return [$('.say', c).getBoundingClientRect().bottom - pin, $(':scope > .pick, :scope > .card', $('.pin', c)).getBoundingClientRect().top - pin];
  }));
  const size = () => {
    const box = canvas.parentElement.getBoundingClientRect();
    if (box.width === width && box.height === height) return;
    width = box.width; height = box.height; stage.resize(width, height, ratio());
    if (phone) place();
  };
  size(); stage.warm(); addEventListener('resize', size);
  document.fonts?.load('600 60px "IBM Plex Sans"').then(() => { stage.letter(); if (phone) place(); });
  new IntersectionObserver(([e]) => { seen = e.isIntersecting; if (seen) requestAnimationFrame(frame); }).observe($('.stage'));

  // A module can be picked from the shelf and an agent from the rack; a drag turns the hall a little.
  let angle = 0; let held = null; let moved = 0;
  const free = e => !e.target.closest('a,button,label,input,h1,h2,p,.card');
  const under = e => (soft.at < 0.4 ? stage.module(e.clientX, e.clientY) : Math.abs(soft.at - 1) < 0.5 ? stage.cart(e.clientX, e.clientY) : -1);
  story.addEventListener('pointerdown', e => { if (free(e)) { held = e.clientX; moved = 0; } });
  addEventListener('pointermove', e => {
    if (held !== null) { const by = e.clientX - held; moved += Math.abs(by); angle = Math.max(-26, Math.min(26, angle - by * 0.1)); held = e.clientX; }
    else if (e.pointerType === 'mouse' && soft.at < 1.5) { const what = free(e) ? under(e) : null; stage.over(typeof what === 'string' ? what : null); story.classList.toggle('over', typeof what === 'string' || what >= 0 && what !== null); }
  });
  addEventListener('pointerup', e => {
    if (held !== null && moved < 6) { const what = under(e); if (what === 'yours') $('#build').scrollIntoView({ behavior: 'smooth' }); else if (typeof what === 'string') take(what); else if (what !== null && what >= 0) { byHand = true; seat(what); } }
    held = null;
  });
  addEventListener('pointercancel', () => { held = null; });

  const steps = $$('.chapter [data-at]').map(el => ({ el, chapter: chapters.indexOf(el.closest('.chapter')), at: +el.dataset.at }));
  const q = chapters.map(() => 0); const soft = { at: 0, q: chapters.map(() => 0) }; const goes = { at: spring(), q: chapters.map(() => spring()), turn: spring() };
  let last = 0; let swapped = false; let still = 0;

  function read(dt) {
    const vh = innerHeight; let at = 0;
    chapters.forEach((c, i) => { const r = c.getBoundingClientRect(); q[i] = clamp(-r.top / Math.max(1, r.height - vh)); if (i) at += clamp((vh - r.top) / vh); });
    // The stage follows the scroll like a weight on a spring, so the notches of a wheel do not show.
    soft.at = follow(goes.at, at, dt, 9); q.forEach((v, i) => { soft.q[i] = follow(goes.q[i], v, dt, 9); });
    for (const s of steps) s.el.classList.toggle('on', q[s.chapter] >= s.at || at > s.chapter + 0.02);
    // The swap happens by itself once, unless the visitor has been swapping already.
    if (q[1] > 0.5 && !swapped) { swapped = true; if (!byHand) seat((stage.agent + 1) % agents.length); }
  }

  function step(dt) {
    read(dt); size();
    const a = soft.at; const s = soft.q;
    set.at = a;
    set.line = clamp(clamp((a - 1.25) / 0.75) * 0.6 + s[2] * 0.9) * (1 - clamp((a - 2) / 0.85));
    set.drift = s.reduce((sum, v, i) => sum + (v - 0.5) * 9 * Math.max(0, 1 - Math.abs(a - i)), 0);
    set.open = clamp((ease(a, 2.7, 3) * 0.35 + (a > 2.7 ? s[3] : 0) * 0.65) * 1.15) * (1 - ease(a, 3.02, 3.45));
    set.price = smooth(a, 3.85, 4);
    set.far = clamp((a - 4.7) * 0.8 + s[5] * 1.3);
    if (held === null) angle *= Math.exp(-dt * 0.9);
    still += dt; stage.turn(follow(goes.turn, angle, dt, 12) + Math.sin(still * 0.28) * (1.2 + 0.8 * clamp(a)));
    stage.step(dt);
  }
  let watched = false;
  function frame(now) {
    if (!seen || watched) { last = 0; return; }
    const dt = last ? Math.min(0.05, (now - last) / 1000) : 0.016; if (last) pace(now - last); last = now;
    step(dt); stage.draw(); requestAnimationFrame(frame);
  }
  // For a look without a graphics card: time passes without drawing, then one picture is drawn.
  if (location.hostname === '127.0.0.1') window.stageForTests = { stage, take, seat, soft, pass(n, dt = 0.05) { watched = true; for (let i = 0; i < n; i++) step(dt); stage.draw(); } };
}

if (began !== 'still' && !matchMedia('(prefers-reduced-motion: reduce)').matches) {
  try { start(); } catch (e) { document.documentElement.classList.remove('live'); console.warn('Stage not shown:', e.message); }
}
