// The launch film under the headline: it loops, rests while off screen, and starts with quiet sound. Browsers refuse
// sound before the visitor's first click or key, so then it starts silent and the first one turns the sound on.
// The pill shrinks to an icon; hover shows the volume.
(() => {
  const box = document.querySelector('[data-film]');
  if (!box) return;
  const v = box.querySelector('video'), pill = box.querySelector('.film-s'), b = pill.querySelector('button'), label = b.querySelector('span'), vol = pill.querySelector('input');
  const calm = matchMedia('(prefers-reduced-motion: reduce)').matches;
  // iPhones ignore v.volume, so touch screens get a file whose sound is already at a quarter (index.html, same query)
  const touch = matchMedia('(hover: none)').matches;
  let seen = false, chosen = false, started = !calm, raf = 0;
  const show = () => {
    const on = !v.muted;
    pill.classList.toggle('loud', on);
    label.textContent = on ? 'Mute' : 'Play with sound';
    b.setAttribute('aria-label', label.textContent);
    vol.style.setProperty('--v', (on ? vol.value : 0) + '%');
  };
  const mute = on => { cancelAnimationFrame(raf); v.muted = on; show(); };
  const level = () => touch ? 1 : vol.value / 100;
  // Sound comes up over most of a second, so it never jumps at the listener
  const loud = () => {
    const t0 = performance.now();
    v.volume = 0; mute(false);
    const up = t => { const p = Math.max(0, Math.min(1, (t - t0) / 800)); v.volume = level() * p; if (p < 1) raf = requestAnimationFrame(up); };
    raf = requestAnimationFrame(up);
    return v.play();
  };
  const run = () => { if (started && seen && !document.hidden) v.play().catch(() => {}); else v.pause(); };
  const first = e => {
    if (chosen || pill.contains(e.target) || e.target.closest?.('a, button') || !seen || !started) return;
    chosen = true; loud().catch(() => mute(true));
  };
  // The pill stays wide for its first 4 seconds on screen, once the film runs
  let wide = 0, pillSeen = false;
  const shrink = () => { if (pillSeen && started) wide ||= setTimeout(() => pill.classList.add('small'), 4000); };
  b.addEventListener('click', () => {
    if (!v.muted) { chosen = true; return mute(true); }
    if (!chosen) v.currentTime = 0;
    if (vol.value === '0') vol.value = 25;
    chosen = started = true; shrink(); loud().catch(() => mute(true));
  });
  vol.addEventListener('input', () => { chosen = true; mute(vol.value === '0'); v.volume = level(); });
  for (const n of ['click', 'keydown']) document.addEventListener(n, first);
  document.addEventListener('visibilitychange', run);
  if (calm) { v.autoplay = false; v.pause(); }
  show();
  new IntersectionObserver(([e]) => {
    const was = seen; seen = e.isIntersecting;
    if (seen && !was && !chosen && started && v.muted) loud().then(() => { chosen = true; }, () => { if (!chosen) { mute(true); run(); } });
    else run();
  }, { threshold: .1 }).observe(v);
  new IntersectionObserver(([e]) => { pillSeen = e.isIntersecting; shrink(); }).observe(pill);
})();
