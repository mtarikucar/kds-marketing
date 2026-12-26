(function () {
  var me = document.currentScript, ua = navigator.userAgent, key = 'jeeta-visit', here;
  if (!me || navigator.webdriver) return;
  function read() { try { return JSON.parse(sessionStorage.getItem(key)); } catch (e) { return null; } }
  function keep() { try { sessionStorage.setItem(key, JSON.stringify(here)); } catch (e) {} }
  function say(what) {
    var text = [what, here.u, here.r].join('\n');
    try {
      if (navigator.sendBeacon && navigator.sendBeacon(me.src, text)) return;
      fetch(me.src, { method: 'POST', body: text, mode: 'no-cors', keepalive: true, credentials: 'omit' });
    } catch (e) {}
  }
  function host(url) { var a = document.createElement('a'); a.href = url; return a.hostname; }
  here = read();
  if (!here) {
    var utm = /[?&]utm_source=([^&#]*)/.exec(location.search);
    var from = document.referrer ? host(document.referrer) : '';
    // An app's own browser often names no page before this one.
    if (!from) from = /Instagram/.test(ua) ? 'instagram.com' : /FBA[NV]/.test(ua) ? 'facebook.com' : /TikTok|BytedanceWebview|musical_ly/.test(ua) ? 'tiktok.com' : '';
    here = { u: '', r: '' };
    try { here.u = utm ? decodeURIComponent(utm[1]).replace(/\s+/g, ' ').slice(0, 60) : ''; } catch (e) {}
    // Without a place to remember the visit, a page of the site itself starts no new one.
    var inside = from === location.hostname;
    here.r = inside ? '' : from.slice(0, 100);
    keep();
    if (!inside) say('visit');
  }
  function cart() { if (here.c) return; here.c = 1; keep(); say('cart'); }
  window.jeeta = function (what) { if (what === 'cart') cart(); };
  document.addEventListener('submit', function (e) {
    if (/\/cart\/add/.test(String(e.target && e.target.getAttribute && e.target.getAttribute('action')))) cart();
  }, true);
  document.addEventListener('click', function (e) {
    var b = e.target && e.target.closest && e.target.closest('button,a,input[type=submit],[data-jeeta-cart]');
    if (!b || b.disabled) return;
    if (b.matches('[data-jeeta-cart],.add_to_cart_button,.single_add_to_cart_button') ||
      /^(sepete ekle|sepete at|add to (cart|bag|basket))$/i.test(String(b.value || b.textContent).replace(/\s+/g, ' ').trim())) cart();
  }, true);
})();
