// Autoplay silently. Only an explicit sound or volume action enables audio.
// Keep a manual pause across visibility changes, including while the film loads.
(() => {
  const box = document.querySelector('[data-film]');
  if (!box) return;
  const play = box.querySelector('.film-play'), action = play.querySelector('span');
  const v = box.querySelector('video'), pill = box.querySelector('.film-s'), b = pill.querySelector('button'), label = b.querySelector('span'), vol = pill.querySelector('input');
  // With Reduce Motion or Data Saver on, the picture stays until the visitor plays the film
  const calm = matchMedia('(prefers-reduced-motion: reduce)').matches || !!navigator.connection?.saveData;
  // iPhones ignore v.volume, so touch screens get a file whose sound is already at a quarter (index.html, same query)
  const touch = matchMedia('(hover: none)').matches;
  let seen = false, held = false, started = false, small = false, raf = 0;
  const show = () => {
    const on = !v.muted;
    action.textContent = v.ended ? 'Replay' : v.paused ? 'Play' : 'Pause';
    play.setAttribute('aria-label', action.textContent + ' film');
    pill.classList.toggle('loud', on);
    pill.classList.toggle('small', small);
    label.textContent = on ? 'Mute' : v.paused && !v.ended ? 'Play with sound' : 'Unmute';
    b.setAttribute('aria-label', label.textContent);
    vol.style.setProperty('--v', vol.value + '%');
    vol.setAttribute('aria-valuetext', vol.value + '%' + (on ? '' : ', muted'));
  };
  const mute = on => { cancelAnimationFrame(raf); v.muted = on; show(); };
  const level = () => touch ? 1 : vol.value / 100;
  const start = () => { started = true; held = false; v.play().catch(show); };
  const run = () => { if (started && seen && !held && !v.ended && !document.hidden) start(); else v.pause(); };
  // Sound comes up over most of a second, so it never jumps at the listener. A refusal goes back to the silent film.
  // It starts just above 0: at 0 the browser lets the film run, then stops it with no error once the sound is audible
  const loud = () => {
    const t0 = performance.now();
    started = true; held = false;
    v.volume = .01; mute(false);
    const up = t => { const p = Math.max(.04, Math.min(1, (t - t0) / 800)); v.volume = level() * p; if (p < 1) raf = requestAnimationFrame(up); };
    raf = requestAnimationFrame(up);
    v.play().catch(() => { mute(true); run(); });
  };
  // The pill stays wide for its first 4 seconds on screen, once the film runs
  let wide = 0, pillSeen = false;
  const shrink = () => { if (pillSeen && box.classList.contains('on')) wide ||= setTimeout(() => { small = true; show(); }, 4000); };
  play.addEventListener('click', () => {
    if (v.paused || v.ended) return start();
    held = true;
    v.pause();
  });
  b.addEventListener('click', () => {
    if (!v.muted) return mute(true);
    if (vol.value === '0') vol.value = 25;
    if (v.ended) { v.volume = level(); return mute(false); }
    loud();
  });
  vol.addEventListener('input', () => { mute(vol.value === '0'); v.volume = level(); });
  for (const n of ['play', 'pause', 'ended', 'playing', 'seeked']) v.addEventListener(n, show);
  v.addEventListener('playing', () => { box.classList.add('on'); shrink(); });
  show();
  let ready = false;
  const begin = () => { if (ready && seen && !started && !document.hidden) start(); else run(); };
  const go = () => { ready = true; begin(); };
  // Phones load nothing before play, so there the film starts as soon as the page is in
  const fetchFilm = () => { if (calm) return; if (touch) return go(); v.addEventListener('canplaythrough', go, { once: true }); v.preload = 'auto'; };
  document.addEventListener('visibilitychange', begin);
  if (document.readyState === 'complete') fetchFilm(); else addEventListener('load', fetchFilm);
  new IntersectionObserver(([e]) => { seen = e.isIntersecting; begin(); }, { threshold: .1 }).observe(v);
  new IntersectionObserver(([e]) => { pillSeen = e.isIntersecting; shrink(); }).observe(pill);
})();
