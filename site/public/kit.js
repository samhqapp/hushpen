// The page scroll bar, on every page: a thin knob drawn over the page (.sbar in site.css, where the native bar is hidden).
// It fades in while you scroll or point at the right edge, fades out 1.8 s later, and you can drag it. A page that fits on the screen has none.
(() => {
  const root = document.documentElement, bar = document.createElement('div'), knob = bar.appendChild(document.createElement('i'));
  bar.className = 'sbar'; bar.setAttribute('aria-hidden', 'true'); document.body.append(bar);
  let kh = 0, near = false, drag = null, idle = 0, queued = 0;
  const room = () => root.scrollHeight - innerHeight; // how far the page scrolls
  const place = () => {
    queued = 0; bar.hidden = room() < 1; if (bar.hidden) return;
    kh = Math.max(48, innerHeight * innerHeight / root.scrollHeight);
    knob.style.height = kh + 'px'; knob.style.transform = `translateY(${scrollY / room() * (innerHeight - kh)}px)`;
  };
  const show = () => { bar.classList.add('on'); clearTimeout(idle); if (!near && !drag) idle = setTimeout(() => bar.classList.remove('on'), 1800); };
  const jump = (top) => scrollTo({ top, behavior: 'instant' }), per = () => room() / (innerHeight - kh); // page px for each px the knob moves
  bar.addEventListener('pointerenter', () => { near = true; show(); }); bar.addEventListener('pointerleave', () => { near = false; show(); });
  bar.addEventListener('pointerdown', (e) => {
    const t = knob.getBoundingClientRect().top; if (e.clientY < t || e.clientY > t + kh) jump((e.clientY - kh / 2) * per()); // a press beside the knob brings the knob there
    drag = { y: e.clientY, s: scrollY }; bar.classList.add('drag'); bar.setPointerCapture(e.pointerId); e.preventDefault(); // no text selection while you drag
  });
  bar.addEventListener('pointermove', (e) => drag && jump(drag.s + (e.clientY - drag.y) * per()));
  const drop = () => { drag = null; bar.classList.remove('drag'); show(); };
  bar.addEventListener('pointerup', drop); bar.addEventListener('pointercancel', drop);
  addEventListener('scroll', () => { queued ||= requestAnimationFrame(place); show(); }, { passive: true });
  addEventListener('resize', place); new ResizeObserver(place).observe(document.body); place(); // the page also grows when a question opens
})();

// The color of a result. 1 = first, 2 = second, 3 = third or lower, x = no result, or behind every result of the other side.
// "us" marks Hushpen. A tie shares its place. "high" is for scores, where more is better.
window.PLACE = (rows, high) => {
  const s = rows.map((r) => r.v == null ? null : high ? -r.v : r.v), all = [...new Set(s.filter((v) => v != null))].sort((a, b) => a - b);
  return rows.map((r, i) => {
    if (s[i] == null) return 'x';
    const others = s.filter((v, k) => v != null && !rows[k].us !== !r.us);
    if (others.length && s[i] > Math.max(...others)) return 'x';
    return String(Math.min(3, all.indexOf(s[i]) + 1));
  });
};
window.PLACES = '<p class="pl note"><span data-p="1">First</span><span data-p="2">Second</span><span data-p="3">Third or lower</span><span data-p="x">Behind every model on the other side, or no result</span><span class="pl-s">Strong colors are Hushpen, soft colors are other apps.</span></p>';
// Every table with bars, column by column. In a table of one app per column, row by row.
document.querySelectorAll('.bd table, .cp-tbl:has(.br) table').forEach((t) => {
  const across = !!t.closest('.cp-tbl'), rows = [...t.tBodies[0].rows], cells = rows.map((r) => [...r.querySelectorAll('td')]);
  const num = (c) => { const n = c.dataset.v ?? (c.querySelector('b') ?? c).textContent.replace(/[^0-9.]/g, ''); return n === '' ? null : +n; };
  const mine = (c) => across ? /^Hushpen/.test(c.dataset.l) : c.parentNode.classList.contains('us');
  const paint = (list) => {
    const l = list.filter((c) => c?.querySelector('i')); if (l.length < 2) return;
    const live = l.filter((c) => !/live/i.test(c.textContent)), p = window.PLACE(live.map((c) => ({ v: num(c), us: mine(c) })), /right/i.test(l[0].dataset.l));
    live.forEach((c, i) => { c.dataset.p = p[i]; if (!mine(c)) c.dataset.soft = ''; });
  };
  if (across) cells.forEach((r) => { for (let i = 0; i < r.length; i += 2) paint(r.slice(i, i + 2)); }); else cells[0].forEach((_, i) => paint(cells.map((r) => r[i])));
  const box = t.closest('.cp-tbl, .panel'); if (!box.parentNode.querySelector('.pl')) (across ? box : t).insertAdjacentHTML('afterend', across ? '<p class="pl note"><span data-p="1">Quicker</span><span data-p="x">Slower</span><span class="pl-s">Strong colors are Hushpen, soft colors are the other app.</span></p>' : window.PLACES);
});

// Parts come in once, when you first reach them: a fade and a small rise, one after the other. Then the bars and charts draw themselves (.hold, .go).
// What is on the screen while the page loads never hides again. Nobody who asked for less motion sees any of it.
document.addEventListener('DOMContentLoaded', () => {
  if (matchMedia('(prefers-reduced-motion: reduce)').matches) return;
  const all = (s, el = document) => [...el.querySelectorAll(s)], below = (el) => el.getBoundingClientRect().top > innerHeight * .92;
  const LISTS = '.sh, .stats, .bento, .trust, .plats, .setup, .faq, .steps, .closing, .cp-two, .cp-steps, .cp-list';
  const parts = all('main .sec > .in > *').flatMap((el) => el.matches(LISTS) ? [...el.children] : el.matches('.flow') ? [...el.children].flatMap((c) => [...c.children]) : [el]).filter(below);
  const reach = new IntersectionObserver((es) => es.filter((e) => e.isIntersecting).forEach((e, i) => {
    const el = e.target, wait = Math.min(i, 7) * 70; reach.unobserve(el);
    el.style.setProperty('--wait', wait + 'ms'); el.classList.add('rv-on');
    setTimeout(() => { el.classList.remove('rv', 'rv-on'); el.style.removeProperty('--wait'); }, wait + 1500);
  }), { rootMargin: '0px 0px -8% 0px' });
  parts.forEach((el) => { el.classList.add('rv'); reach.observe(el); });

  const charts = all('.bd table, .cp-tbl:has(.br) table, .panel:has(.pr), [data-demo]');
  const draw = (el) => { el.classList.replace('hold', 'go') || el.classList.add('go'); el.dispatchEvent(new Event('seen')); setTimeout(() => el.classList.remove('go'), 3200); }; // later a sort or a switch must not draw it again
  const see = new IntersectionObserver((es) => es.forEach((e) => { if (e.isIntersecting) { see.unobserve(e.target); draw(e.target); } }), { rootMargin: '0px 0px -22% 0px' });
  charts.forEach((el) => {
    all('tbody tr, .bar, .pr', el).forEach((r, i) => r.style.setProperty('--i', Math.min(i, 14)));
    if (below(el)) { el.classList.add('hold'); see.observe(el); } else draw(el);
  });
  // The light on the path runs only while you can see it.
  const live = new IntersectionObserver((es) => es.forEach((e) => e.target.classList.toggle('live', e.isIntersecting))); all('.pth').forEach((el) => live.observe(el));
});
