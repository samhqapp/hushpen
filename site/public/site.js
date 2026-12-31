// What moves on the home page and on Benchmarks. The text itself is in the HTML; demos.js and charts.js fill the [data-demo] boxes.
(() => {
  const $ = (s, el = document) => el.querySelector(s), $$ = (s, el = document) => [...el.querySelectorAll(s)];
  const ic = (n) => `<svg class="ic" aria-hidden="true"><use href="#i-${n}"/></svg>`; // the sprite is at the top of each page
  const calm = matchMedia('(prefers-reduced-motion: reduce)').matches;

  $$('[data-demo]').forEach((el) => window.DEMOS[el.dataset.demo](el, el.dataset.p ? JSON.parse(el.dataset.p) : {}, { ic, $, $$ }));

  // The comparison table: buttons that move it sideways, and a fade while more apps are off screen
  const sizes = new ResizeObserver((es) => es.forEach((e) => e.target.onfit()));
  $$('.cx-w').forEach((w) => {
    const s = $('.cx-s', w), [l, r] = $$('.cx-nav button', w), end = () => s.scrollWidth - s.clientWidth;
    const show = () => { l.disabled = s.scrollLeft < 4; r.disabled = s.scrollLeft > end() - 4; w.classList.toggle('fits', end() < 4); w.classList.toggle('cx-more', !r.disabled); };
    const col = () => $('thead th:not(.us)', w).offsetWidth, go = (d) => s.scrollBy({ left: d * col() * Math.max(1, Math.floor(s.clientWidth / col()) - 3), behavior: calm ? 'auto' : 'smooth' });
    l.addEventListener('click', () => go(-1)); r.addEventListener('click', () => go(1)); s.addEventListener('scroll', show, { passive: true });
    s.onfit = show; sizes.observe(s); show();
  });

  // Benchmarks: sort the big table by the column picked in the switch. Rows with no number go last.
  $$('[data-board]').forEach((el) => {
    const bs = $$('.seg button', el), body = $('tbody', el);
    const pick = (b) => {
      const c = b.dataset.col, up = c === '0' ? -1 : 1, v = (r) => { const x = $(`[data-c="${c}"]`, r).dataset.v; return x === '' ? Infinity : x * up; };
      bs.forEach((x) => x.setAttribute('aria-pressed', x === b)); el.dataset.on = c;
      body.append(...[...body.rows].sort((x, y) => v(x) - v(y)));
    };
    bs.forEach((b) => b.addEventListener('click', () => pick(b)));
    const more = $('.bd-more button', el); more.addEventListener('click', () => { const all = el.classList.toggle('all'); more.setAttribute('aria-expanded', all); more.textContent = all ? 'Show the best Hushpen models only' : 'Show 3 more Hushpen models'; });
  });
  $$('[data-heat]').forEach((el) => {
    const hs = $$('thead th', el), body = $('tbody', el);
    hs.forEach((h, i) => $('button', h).addEventListener('click', () => {
      const down = h.getAttribute('aria-sort') ? h.getAttribute('aria-sort') === 'ascending' : i > 0, k = (r) => i ? +(r.cells[i].dataset.v ?? -1) : r.cells[0].textContent;
      hs.forEach((x) => x.removeAttribute('aria-sort')); h.setAttribute('aria-sort', down ? 'descending' : 'ascending');
      body.append(...[...body.rows].sort((x, y) => (k(x) > k(y) ? 1 : k(x) < k(y) ? -1 : 0) * (down ? -1 : 1)));
    }));
  });

  // The menu on small screens
  const nav = $('.nav'), m = $('.nav-m'), panel = $('.nav-p');
  const menu = (open) => { panel.hidden = !open; m.setAttribute('aria-expanded', open); };
  m.addEventListener('click', () => menu(panel.hidden));
  panel.addEventListener('click', () => menu(false));
  document.addEventListener('click', (e) => { if (!panel.hidden && !e.target.closest('.nav')) menu(false); });
  document.addEventListener('keydown', (e) => { if (e.key === 'Escape' && !panel.hidden) { menu(false); m.focus(); } });

  // The tick on the header line sits under the nav link you point at, else under the link of the section on screen, as wide as its text.
  // With no such link it fades out where it is: at the page top, and on small screens, where the links are hidden. It never sits under the name.
  const links = $$('nav a', nav), here = links.find((a) => a.getAttribute('aria-current') === 'page'), bar = $('nav', nav), u = $('.hairline u', nav);
  let over = null;
  const tick = () => {
    const seen = (id) => document.getElementById(id)?.getBoundingClientRect().top <= innerHeight * .4;
    const at = here || (seen('faq') ? undefined : links.findLast((a) => a.hash && seen(a.hash.slice(1)))); // the questions have no link
    if (!here) links.forEach((a) => { if (a === at) a.setAttribute('aria-current', 'true'); else a.removeAttribute('aria-current'); });
    const to = over || at, on = !!to?.offsetWidth;
    if (on) {
      const r = document.createRange(); r.selectNodeContents(to);
      const b = r.getBoundingClientRect(), jump = getComputedStyle(u).opacity < .1; // from hidden it appears in place, from link to link it glides
      if (jump) u.style.transition = 'none';
      u.style.transform = `translateX(${b.left - nav.getBoundingClientRect().left}px) scaleX(${b.width / 100})`; // the tick is 100 px wide in the CSS
      if (jump) { u.getBoundingClientRect(); u.style.transition = ''; }
    }
    nav.classList.toggle('tick', on);
  };
  const point = (a) => { if (a !== over) { over = a; tick(); } };
  bar.addEventListener('pointerover', (e) => point(e.target.closest('a') || over)); bar.addEventListener('pointerleave', () => point(null));
  bar.addEventListener('focusin', (e) => { if (e.target.matches(':focus-visible')) point(e.target); }); bar.addEventListener('focusout', () => point(null));

  // The floating bar (site.css): .scrolled draws the header in, .nav-up lifts it on the way up, and --in-l and --in-r say how far
  // the name and the buttons move in to stand inside it. 912 is the width of the bar, as in --cap.
  const root = document.documentElement; let last = scrollY;
  const fit = () => {
    const w = nav.clientWidth, side = (w - $('.in', nav).offsetWidth) / 2, cap = Math.max(12, (w - 912) / 2), px = (n) => Math.max(0, n) + 'px';
    nav.style.setProperty('--in-l', px(cap + (w > 760 ? 18 : 14) - side)); nav.style.setProperty('--in-r', px(cap + 9 - side)); tick();
  };
  const onScroll = () => {
    const y = Math.max(0, Math.min(scrollY, root.scrollHeight - innerHeight)); // no bounce past the ends
    if (y !== last) root.classList.toggle('nav-up', y < last);
    last = y; root.classList.toggle('scrolled', scrollY > 12); tick();
  };
  addEventListener('scroll', onScroll, { passive: true }); addEventListener('resize', fit); document.fonts.ready.then(fit); fit(); onScroll();
})();
