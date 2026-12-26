// The launch film plays silently by itself. Only a click on the film, the sound button or the slider turns sound on.
// A manual pause stays across visibility changes, also while the film loads.
window.heroFilm = box => {
  const play = box.querySelector('.film-play'), v = box.querySelector('video');
  const pill = box.querySelector('.film-s'), b = pill.querySelector('button'), label = b.querySelector('span'), vol = pill.querySelector('input');
  const LABEL_MS = 1600, SLIDER_MS = 3000;
  // With Reduce Motion or Data Saver on, the picture stays until the visitor plays the film
  const calm = matchMedia('(prefers-reduced-motion: reduce)').matches || !!navigator.connection?.saveData;
  // iPhones ignore v.volume, so touch screens get no slider and a file whose own sound is already low
  const touch = matchMedia('(hover: none)').matches;
  let seen = false, held = false, started = false, chosen = false, open = false, small = true, raf = 0, labelTimer = 0, sliderTimer = 0;
  const show = () => {
    const on = !v.muted, still = calm && !started;
    box.classList.toggle('still', still);
    pill.classList.toggle('loud', on);
    pill.classList.toggle('end', !!v.ended);
    pill.classList.toggle('open', open && !v.ended);
    pill.classList.toggle('small', small && !still);
    label.textContent = v.ended ? 'Play again' : still ? 'Play with sound' : !on ? (touch ? 'Sound' : 'Click for sound') : open || touch ? 'Mute' : 'Volume';
    b.setAttribute('aria-label', label.textContent);
    play.setAttribute('aria-label', v.ended ? 'Replay film' : !chosen ? 'Play film with sound' : v.paused ? 'Play film' : 'Pause film');
    vol.style.setProperty('--v', vol.value + '%');
    vol.setAttribute('aria-valuetext', vol.value + '%' + (on ? '' : ', muted'));
  };
  // The words show for a moment, then only the icon is left
  const flash = () => { small = false; show(); clearTimeout(labelTimer); labelTimer = setTimeout(() => { small = true; show(); }, LABEL_MS); };
  // The slider goes once nobody has used it for a while
  const slider = () => {
    open = !touch; clearTimeout(sliderTimer);
    sliderTimer = setTimeout(() => { if (pill.matches(':hover, :active, :has(:focus-visible)')) return slider(); open = false; show(); }, SLIDER_MS);
  };
  const mute = on => { cancelAnimationFrame(raf); v.muted = on; show(); };
  const level = () => touch ? 1 : vol.value / 100;
  const start = () => { started = true; held = false; v.play().catch(show); };
  const run = () => { if (started && seen && !held && !v.ended && !document.hidden) start(); else v.pause(); };
  // Sound comes up over most of a second, so it never jumps at the listener. A refusal goes back to the silent film.
  // It starts just above 0: at 0 the browser lets the film run, then stops it with no error once the sound is audible
  const loud = () => {
    const t0 = performance.now();
    started = chosen = true; held = false;
    if (vol.value === '0') vol.value = 50;
    v.volume = .01; mute(false); slider(); flash();
    const up = t => { const p = Math.max(.04, Math.min(1, (t - t0) / 800)); v.volume = level() * p; if (p < 1) raf = requestAnimationFrame(up); };
    raf = requestAnimationFrame(up);
    v.play().catch(() => { chosen = open = false; mute(true); run(); });
  };
  const press = () => {
    if (!chosen) return loud();
    if (v.paused || v.ended) return start();
    held = true;
    v.pause();
  };
  play.addEventListener('click', press);
  b.addEventListener('click', () => {
    if (v.ended) press();
    else if (v.muted) loud();
    else if (open || touch) { chosen = true; open = false; mute(true); }
    else slider();
    flash();
  });
  vol.addEventListener('input', () => { chosen = true; mute(vol.value === '0'); v.volume = level(); slider(); });
  vol.addEventListener('focus', () => { if (vol.matches(':focus-visible')) { slider(); show(); } });
  b.addEventListener('focus', () => { if (b.matches(':focus-visible')) flash(); });
  for (const el of [box, pill]) el.addEventListener('pointerenter', e => { if (e.pointerType === 'mouse') flash(); });
  for (const n of ['play', 'pause', 'ended', 'playing', 'seeked']) v.addEventListener(n, show);
  v.addEventListener('playing', () => box.classList.add('on'));
  v.volume = level();
  show();
  let ready = false;
  const begin = () => { if (ready && seen && !started && !document.hidden) start(); else run(); };
  const go = () => { ready = true; begin(); };
  // Phones load nothing before play, so there the film starts as soon as the page is in
  const fetchFilm = () => { if (calm) return; if (touch) return go(); v.addEventListener('canplaythrough', go, { once: true }); v.preload = 'auto'; };
  document.addEventListener('visibilitychange', begin);
  if (document.readyState === 'complete') fetchFilm(); else addEventListener('load', fetchFilm);
  new IntersectionObserver(([e]) => { seen = e.isIntersecting; begin(); }, { threshold: .1 }).observe(v);
};
document.querySelectorAll('[data-hero-film]').forEach(window.heroFilm);
