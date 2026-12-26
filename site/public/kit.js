// The page scroll bar, on every page: a thin knob drawn over the page (.sbar in kit.css and site.css, where the native bar is hidden).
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
