// The launch film under the headline. It asks for quiet sound at once. Browsers refuse sound until the visitor clicks
// or presses a key somewhere on the page, so then it starts silent, and the first click, or a hover after any click,
// turns the sound on and keeps it on. It stops at its end. A click pauses, plays, or replays it.
// The pill shrinks to an icon: mute and volume while the film runs, replay once it has ended.
(() => {
  const box = document.querySelector('[data-film]');
  if (!box) return;
  const v = box.querySelector('video'), pill = box.querySelector('.film-s'), b = pill.querySelector('button'), label = b.querySelector('span'), vol = pill.querySelector('input');
  const calm = matchMedia('(prefers-reduced-motion: reduce)').matches;
  // iPhones ignore v.volume, so touch screens get a file whose sound is already at a quarter (index.html, same query)
  const touch = matchMedia('(hover: none)').matches;
  // chosen: the sound is on, or the visitor turned it off. held: the visitor paused the film
  let seen = false, chosen = false, held = false, started = !calm, raf = 0;
  const show = () => {
    const on = !v.muted;
    pill.classList.toggle('loud', on);
    pill.classList.toggle('end', v.ended);
    label.textContent = v.ended ? 'Play again' : on ? 'Mute' : 'Play with sound';
    b.setAttribute('aria-label', label.textContent);
    vol.style.setProperty('--v', (on ? vol.value : 0) + '%');
  };
  const mute = on => { cancelAnimationFrame(raf); v.muted = on; show(); };
  const level = () => touch ? 1 : vol.value / 100;
  const run = () => { if (started && seen && !held && !v.ended && !document.hidden) v.play().catch(() => {}); else v.pause(); };
  // Sound comes up over most of a second, so it never jumps at the listener. A refusal goes back to the silent film
  const loud = () => {
    const t0 = performance.now();
    chosen = true; held = false;
    v.volume = 0; mute(false);
    const up = t => { const p = Math.max(0, Math.min(1, (t - t0) / 800)); v.volume = level() * p; if (p < 1) raf = requestAnimationFrame(up); };
    raf = requestAnimationFrame(up);
    v.play().catch(() => { chosen = false; mute(true); run(); });
  };
  // The pill stays wide for its first 4 seconds on screen, once the film runs
  let wide = 0, pillSeen = false;
  const shrink = () => { if (pillSeen && started) wide ||= setTimeout(() => pill.classList.add('small'), 4000); };
  const press = () => {
    started = true; shrink();
    if (!chosen) return loud();
    held = !v.paused;
    if (held) v.pause(); else v.play(); // after the end, play starts over
  };
  v.addEventListener('click', press);
  v.addEventListener('keydown', e => { if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); press(); } });
  b.addEventListener('click', () => {
    if (v.ended) return press();
    if (!v.muted) { chosen = true; return mute(true); }
    if (!chosen) v.currentTime = 0;
    if (vol.value === '0') vol.value = 25;
    started = true; shrink(); loud();
  });
  vol.addEventListener('input', () => { chosen = true; mute(vol.value === '0'); v.volume = level(); });
  box.addEventListener('pointerenter', () => { if (!chosen && !v.paused && navigator.userActivation?.hasBeenActive) loud(); });
  for (const n of ['click', 'keydown']) document.addEventListener(n, e => { if (!chosen && !v.paused && !box.contains(e.target) && !e.target.closest?.('a, button')) loud(); });
  for (const n of ['ended', 'playing', 'seeked']) v.addEventListener(n, show);
  document.addEventListener('visibilitychange', run);
  if (calm) { v.autoplay = false; v.pause(); }
  show();
  let asked = false;
  new IntersectionObserver(([e]) => {
    seen = e.isIntersecting;
    if (seen && started && !asked) { asked = true; loud(); } else run();
  }, { threshold: .1 }).observe(v);
  new IntersectionObserver(([e]) => { pillSeen = e.isIntersecting; shrink(); }).observe(pill);
})();
