// The launch film at the top of the home page: silent and looping, and it rests while off screen. "Play with
// sound" starts it over with sound and the browser's own controls. At the end it goes back to the silent loop.
(() => {
  const box = document.querySelector('[data-film]');
  if (!box) return;
  const v = box.querySelector('video'), b = box.querySelector('button');
  const calm = matchMedia('(prefers-reduced-motion: reduce)').matches;
  let sound = false;
  const silent = () => { sound = false; v.controls = false; v.muted = v.loop = true; b.hidden = false; if (calm) v.load(); else v.play().catch(() => {}); };
  const loud = () => { sound = true; b.hidden = true; v.loop = v.muted = false; v.controls = true; v.currentTime = 0; v.play().catch(silent); };
  b.addEventListener('click', loud);
  v.addEventListener('click', e => { if (!sound) { e.preventDefault(); loud(); } });
  v.addEventListener('ended', silent);
  if (calm) { v.autoplay = false; v.pause(); }
  new IntersectionObserver(([e]) => { if (sound || calm) return; if (e.isIntersecting) v.play().catch(() => {}); else v.pause(); }, { threshold: .1 }).observe(v);
})();
