// The store front at work: finding a module, the featured one, and a module's own sheet. Everything is a plain link
// in the page already; where WebGL or motion is not wanted, the still pictures stay.
import { createStage } from './stage.mjs';

const $ = (q, from = document) => from.querySelector(q);
const $$ = (q, from = document) => [...from.querySelectorAll(q)];
const calm = matchMedia('(prefers-reduced-motion: reduce)').matches;
const store = JSON.parse($('#main').dataset.store);
const stage = (canvas, how) => { if (calm) return null; try { return createStage(canvas, how); } catch (e) { console.warn('Model not shown:', e.message); return null; } };
const morph = f => (calm || !document.startViewTransition ? f() : document.startViewTransition(f));
document.documentElement.classList.add('live');

// Finding: words and kind narrow the cards; while there are words the cards are the page. People type a job
// ("answer customers"), so the cards that hold the most of its words stay, small words aside.
const cards = $$('.cards > li[data-id]'); const search = $('#find'); let kind = 'all';
const plain = t => t.toLowerCase().normalize('NFD').replace(/[\u0300-\u036f]/g, '');
const FILL = new Set('a an the and or for of on in to with my our your we i need want do make have get how'.split(' '));
const stem = w => (w.length > 4 ? w.replace(/(ing|ies|es|s|y)$/, '') : w);
function find() {
  const words = plain(search.value).split(/[^\p{L}\p{N}]+/u).filter(w => w && !FILL.has(w)).map(stem); let n = 0;
  const held = cards.map(c => words.filter(w => c.dataset.words.includes(w)).length); const best = Math.max(...held);
  cards.forEach((c, i) => { const hit = (kind === 'all' || c.dataset.kind === kind) && (!words.length || (best > 0 && held[i] === best)); c.hidden = !hit; n += hit; });
  $('#main').classList.toggle('finding', words.length > 0); $('.cards').classList.toggle('few', words.length > 0 || kind !== 'all');
  $('.cards').classList.toggle('empty', !n); $('#found').textContent = words.length || kind !== 'all' ? `${n} of ${cards.length}` : '';
}
search.addEventListener('input', () => { if (search.value && kind !== 'all') { kind = 'all'; $('input[name=kind]').checked = true; } find(); });
$('.find').addEventListener('submit', e => { e.preventDefault(); search.blur(); $('#modules').scrollIntoView(); });
for (const r of $$('input[name=kind]')) r.addEventListener('change', () => { kind = r.value; morph(find); });
for (const c of cards) c.dataset.words = plain(c.dataset.words);
// A link to a part of the page that finding has hidden brings the page back first.
document.addEventListener('click', e => { if (search.value && e.target.closest('a[href="#sell"]')) { search.value = ''; find(); } });

// The featured module. It moves on by itself until the visitor chooses, points at it or presses pause.
const front = $('.front'); const box = $('.stand'); const thumbs = $$('.thumbs a'); const hold = $('.hold'); let now = 0; let byHand = calm; let since = 0;
const big = stage($('canvas', box));
const TURNS = 7000;
if (big) { big.show(store.front[0]); big.ready(() => box.classList.add('alive')); }
function feature(i, from = Math.sign(i - now) || 1) {
  if (i === now) return; now = i; since = 0; const id = store.front[i]; const m = store.modules[id];
  if (big) big.show(id, from); $('img', box).src = `${store.assets}module-${id}.webp`;
  const words = $('.about'); const fill = () => { for (const el of $$('[data-f]', words)) el.textContent = m[el.dataset.f]; $('.more', words).href = `#${id}`; };
  if (calm) fill(); else { words.getAnimations().forEach(a => a.cancel()); words.animate([{ opacity: 1 }, { opacity: 0, transform: `translateX(${-from * 12}px)` }], { duration: 130, fill: 'forwards' }).finished.then(a => { fill(); a.cancel(); words.animate([{ opacity: 0, transform: `translateX(${from * 24}px)` }, { opacity: 1, transform: 'none' }], { duration: 420, easing: 'cubic-bezier(.2,.8,.2,1)' }); }, () => {}); }
  thumbs.forEach((t, k) => { if (k === i) t.setAttribute('aria-current', 'true'); else t.removeAttribute('aria-current'); });
  const strip = $('.thumbs'); strip.scrollTo({ left: thumbs[i].offsetLeft - strip.clientWidth / 2 + thumbs[i].clientWidth / 2, behavior: calm ? 'auto' : 'smooth' });
}
const stop = on => { byHand = on; since = 0; front.classList.toggle('held', on); hold.setAttribute('aria-pressed', on); };
stop(calm);
thumbs.forEach((t, i) => t.addEventListener('click', e => { e.preventDefault(); stop(true); feature(i); }));
hold.addEventListener('click', () => stop(!byHand));
{
  let x = null; // a swipe turns to the next one
  box.addEventListener('pointerdown', e => { x = e.clientX; });
  addEventListener('pointerup', e => { if (x === null) return; const by = e.clientX - x; x = null; if (Math.abs(by) > 48) { stop(true); feature((now + (by < 0 ? 1 : -1) + thumbs.length) % thumbs.length, by < 0 ? 1 : -1); } });
  addEventListener('pointercancel', () => { x = null; });
  front.addEventListener('pointermove', e => { if (e.pointerType === 'mouse') big?.lean(e.clientX / innerWidth - 0.35, e.clientY / innerHeight - 0.4); });
  front.addEventListener('pointerleave', () => big?.lean(0, 0));
}
let seen = true; const sheet = $('.sheet');
const busy = () => !seen || document.hidden || sheet.open;
const play = () => { if (busy()) big?.rest(); else big?.play(); };
new IntersectionObserver(([e]) => { seen = e.isIntersecting; play(); }).observe(box); document.addEventListener('visibilitychange', play);
setInterval(() => { if (byHand || busy() || front.matches(':hover, :focus-within')) return; since += 100; front.style.setProperty('--gone', since / TURNS); if (since >= TURNS) feature((now + 1) % thumbs.length, 1); }, 100);

// A card under the mouse comes alive, and so does the picture on the sheet: one small stage, wherever it is needed.
let small; let host = null;
function enliven(place, id) {
  if (small === undefined) { const c = document.createElement('canvas'); place.append(c); small = stage(c, { shadow: 1024 }); if (small) small.canvas = c; else c.remove(); }
  if (!small) return; host?.classList.remove('alive'); host = place; place.append(small.canvas); small.lean(0, 0); small.show(id); small.ready(() => host === place && place.classList.add('alive')); small.play();
}
const settle = place => { if (host !== place) return; host.classList.remove('alive'); host = null; small?.rest(); };
if (matchMedia('(hover: hover) and (pointer: fine)').matches) for (const c of cards) {
  const pic = $('.pic', c); let wait;
  c.addEventListener('pointerenter', () => { wait = setTimeout(() => { if (!sheet.open) enliven(pic, c.dataset.id); }, 60); });
  c.addEventListener('pointerleave', () => { clearTimeout(wait); settle(pic); });
  c.addEventListener('pointermove', e => { if (host !== pic) return; const r = c.getBoundingClientRect(); small.lean((e.clientX - r.left) / r.width - 0.5, (e.clientY - r.top) / r.height - 0.5); });
}

// A module's sheet has an address of its own (/#inbox), so it can be shared and Back closes it.
const asked = () => { const id = location.hash.slice(1); return Object.hasOwn(store.modules, id) ? id : null; };
let open = null; let pushed = false;
function fillSheet(id) {
  const m = store.modules[id]; for (const el of $$('[data-s]', sheet)) el.textContent = m[el.dataset.s]; if (sheet.open) $('h2', sheet).focus();
  const pic = $('.pic', sheet); settle(pic); $('img', pic).src = `${store.assets}module-${id}.webp`;
  $('.with', sheet).replaceChildren(...m.with.map(k => { const a = document.createElement('a'); a.href = `#${k}`; const i = new Image(96, 72); i.src = `${store.assets}module-${k}.webp`; i.alt = ''; a.append(i, store.modules[k].name); return a; }));
  const shot = $('.screen', sheet); shot.hidden = !m.screen; if (m.screen) { $('img', shot).src = `${store.assets}${m.screen[0]}-en.webp`; $('img', shot).alt = m.screen[1]; }
  sheet.scrollTop = 0; enliven(pic, id);
}
function sync() {
  const id = asked(); if (id === open) return; const from = id && !open && $(`.cards [data-id="${id}"] .pic`); const pic = $('.pic', sheet); open = id;
  const change = () => { if (from) from.style.viewTransitionName = ''; if (open !== id) return; if (!id) { settle(pic); if (sheet.open) sheet.close(); } else { fillSheet(id); if (!sheet.open) sheet.showModal(); pic.style.viewTransitionName = from ? 'picture' : ''; } play(); };
  if (from && !from.closest('[hidden]') && from.getBoundingClientRect().top < innerHeight && !calm && document.startViewTransition) { from.style.viewTransitionName = 'picture'; morph(change).finished.finally(() => { pic.style.viewTransitionName = ''; }); } else change();
}
document.addEventListener('click', e => {
  const a = e.target.closest('a[data-open], .with a, .more'); if (!a || e.metaKey || e.ctrlKey || e.shiftKey || e.button) return;
  e.preventDefault(); const id = a.dataset.open || a.hash.slice(1); if (open) history.replaceState(history.state, '', `#${id}`); else { history.pushState(null, '', `#${id}`); pushed = true; } sync();
});
const shut = () => { if (!open) return; if (pushed) { pushed = false; history.back(); } else { history.replaceState(null, '', location.pathname + location.search); sync(); } };
sheet.addEventListener('cancel', e => { e.preventDefault(); shut(); });
sheet.addEventListener('click', e => { if (e.target === sheet || e.target.closest('.close')) shut(); });
sheet.addEventListener('pointermove', e => { if (host === $('.pic', sheet) && e.pointerType === 'mouse') small.lean(e.clientX / innerWidth - 0.35, e.clientY / innerHeight - 0.4); });
addEventListener('popstate', () => { if (!asked()) pushed = false; sync(); }); addEventListener('hashchange', sync); sync();

if (location.hostname === '127.0.0.1') window.storeForTests = { big, feature, stop, small: () => small };
