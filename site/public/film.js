// The launch film under the headline. It asks for quiet sound at once. Browsers refuse sound until the visitor clicks
// or presses a key somewhere on the page, so then it starts silent, and the first click, or a hover after any click,
// turns the sound on and keeps it on. A hover before that says "Click for sound".
// The film stops at its end. A click pauses, plays, or replays it.
// A picture of the app shows first. The film loads after the page and replaces it once it can play without a stop.
// The pill shrinks to an icon: mute and volume while the film runs, replay once it has ended.
(() => {
  const box = document.querySelector('[data-film]');
  if (!box) return;
  const v = box.querySelector('video'), pill = box.querySelector('.film-s'), b = pill.querySelector('button'), label = b.querySelector('span'), vol = pill.querySelector('input');
  // With Reduce Motion or Data Saver on, the picture stays until the visitor plays the film
  const calm = matchMedia('(prefers-reduced-motion: reduce)').matches || !!navigator.connection?.saveData;
  // iPhones ignore v.volume, so touch screens get a file whose sound is already at a quarter (index.html, same query)
  const touch = matchMedia('(hover: none)').matches;
  // chosen: the sound is on, or the visitor turned it off. held: the visitor paused the film
  let seen = false, chosen = false, held = false, started = false, hint = false, small = false, raf = 0;
  const show = () => {
    const on = !v.muted;
    pill.classList.toggle('loud', on);
    pill.classList.toggle('end', v.ended);
    pill.classList.toggle('small', small && !hint);
    label.textContent = v.ended ? 'Play again' : on ? 'Mute' : hint ? 'Click for sound' : 'Play with sound';
    b.setAttribute('aria-label', label.textContent);
    vol.style.setProperty('--v', (on ? vol.value : 0) + '%');
  };
  const mute = on => { cancelAnimationFrame(raf); v.muted = on; show(); };
  const level = () => touch ? 1 : vol.value / 100;
  const run = () => { if (started && seen && !held && !v.ended && !document.hidden) v.play().catch(() => {}); else v.pause(); };
  // Sound comes up over most of a second, so it never jumps at the listener. A refusal goes back to the silent film.
  // It starts just above 0: at 0 the browser lets the film run, then stops it with no error once the sound is audible
  const loud = () => {
    const t0 = performance.now();
    chosen = started = true; held = hint = false;
    v.volume = .01; mute(false);
    const up = t => { const p = Math.max(.04, Math.min(1, (t - t0) / 800)); v.volume = level() * p; if (p < 1) raf = requestAnimationFrame(up); };
    raf = requestAnimationFrame(up);
    v.play().catch(() => { chosen = false; mute(true); run(); });
  };
  // The pill stays wide for its first 4 seconds on screen, once the film runs
  let wide = 0, pillSeen = false;
  const shrink = () => { if (pillSeen && box.classList.contains('on')) wide ||= setTimeout(() => { small = true; show(); }, 4000); };
  const press = () => {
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
    loud();
  });
  vol.addEventListener('input', () => { chosen = true; mute(vol.value === '0'); v.volume = level(); });
  // A tap also enters: on a touchscreen laptop the sound would come on here, and the click right after would pause it
  box.addEventListener('pointerenter', e => {
    if (chosen || v.paused || e.pointerType !== 'mouse') return;
    if (navigator.userActivation?.hasBeenActive) return loud();
    hint = true; show();
  });
  box.addEventListener('pointerleave', () => { hint = false; show(); });
  for (const n of ['click', 'keydown']) document.addEventListener(n, e => { if (!chosen && !v.paused && !box.contains(e.target) && !e.target.closest?.('a, button')) loud(); });
  for (const n of ['ended', 'playing', 'seeked']) v.addEventListener(n, show);
  v.addEventListener('playing', () => { box.classList.add('on'); shrink(); });
  show();
  let ready = false;
  const begin = () => { if (ready && seen && !started && !document.hidden) loud(); else run(); };
  const go = () => { ready = true; begin(); };
  // Phones load nothing before play, so there the film starts as soon as the page is in
  const fetchFilm = () => { if (calm) return; if (touch) return go(); v.addEventListener('canplaythrough', go, { once: true }); v.preload = 'auto'; };
  document.addEventListener('visibilitychange', begin);
  if (document.readyState === 'complete') fetchFilm(); else addEventListener('load', fetchFilm);
  new IntersectionObserver(([e]) => { seen = e.isIntersecting; begin(); }, { threshold: .1 }).observe(v);
  new IntersectionObserver(([e]) => { pillSeen = e.isIntersecting; shrink(); }).observe(pill);
})();
