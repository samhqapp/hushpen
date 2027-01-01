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

// The color of a result. us = Hushpen, always. Another app is b1, b2 or b3 when it is behind the best Hushpen model (b3 is the furthest behind),
// up when it is level or ahead, and no when it gave no result. "high" is for scores, where more is better.
window.PLACE = (rows, high) => {
  const s = rows.map((r) => r.v == null ? null : high ? -r.v : r.v), ours = s.filter((v, i) => v != null && rows[i].us), best = ours.length ? Math.min(...ours) : Infinity;
  const behind = [...new Set(s.filter((v, i) => v != null && !rows[i].us && v > best))].sort((a, b) => a - b), n = behind.length - 1;
  return rows.map((r, i) => r.us ? 'us' : s[i] == null ? 'no' : s[i] <= best ? 'up' : 'b' + (n ? 1 + Math.round(behind.indexOf(s[i]) / n * 2) : 2));
};
window.PLACES = '<p class="pl note"><span data-p="us">Hushpen</span><span data-p="b2" class="pl-g">Behind our best model, darker is further behind</span><span data-p="up">Level with it, or ahead</span><span data-p="b3" class="pl-c">Cut bar: longer than this chart</span></p>';
// The longest bar of a chart. When one result is more than 2.5 times the next one, the scale follows the next one and that bar is cut.
window.SCALE = (values) => { const [a = 0, b = 0] = values.filter((v) => v != null).sort((x, y) => y - x); return b && a > b * 2.5 ? b * 1.15 : a; };
// Every table with bars, column by column. In a table of one app per column, row by row.
document.querySelectorAll('.bd table, .cp-tbl:has(.br) table').forEach((t) => {
  const across = !!t.closest('.cp-tbl'), rows = [...t.tBodies[0].rows], cells = rows.map((r) => [...r.querySelectorAll('td')]);
  const num = (c) => { const n = c.dataset.v ?? (c.querySelector('b') ?? c).textContent.replace(/[^0-9.]/g, ''); return n === '' ? null : +n; };
  const mine = (c) => across ? /^Hushpen/.test(c.dataset.l) : c.parentNode.classList.contains('us');
  const paint = (list) => {
    const l = list.filter((c) => c?.querySelector('i')); if (l.length < 2) return;
    const live = l.filter((c) => !/live/i.test(c.textContent)), p = window.PLACE(live.map((c) => ({ v: num(c), us: mine(c) })), /right/i.test(l[0].dataset.l));
    live.forEach((c, i) => { c.dataset.p = p[i]; });
    const v = live.map(num), max = window.SCALE(v);
    if (max < Math.max(...v)) live.forEach((c, i) => { if (v[i] != null) { c.querySelector('u').style.width = Math.min(100, v[i] / max * 100) + '%'; c.classList.toggle('cut', v[i] > max); } });
  };
  if (across) cells.forEach((r) => { for (let i = 0; i < r.length; i += 2) paint(r.slice(i, i + 2)); }); else cells[0].forEach((_, i) => paint(cells.map((r) => r[i])));
  if (!across && !t.querySelector('tr.us')) return; // a table without Hushpen stays gray and needs no legend
  const box = t.closest('.cp-tbl, .panel'); if (!box.parentNode.querySelector('.pl')) (across ? box : t.parentNode.querySelector('.bd-more') ?? t).insertAdjacentHTML('afterend', across ? '<p class="pl note"><span data-p="us">Hushpen</span><span data-p="b2">Other app, behind</span><span data-p="up">Other app, level or ahead</span></p>' : window.PLACES);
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
  const live = new IntersectionObserver((es) => es.forEach((e) => e.target.classList.toggle('live', e.isIntersecting))); all('.pth, .demo-pareto').forEach((el) => live.observe(el));
});
