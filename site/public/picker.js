// "Which model should you use?" on the home page and the Benchmarks page. Three answers pick one Hushpen model, and a click on the chart picks one by hand.
// D.picker(el, params, helpers), the same contract as demos.js. The numbers come from bench.js.
(() => {
  const D = window.DEMOS ??= {}, LEN = [5, 15, 30, 60, 120, 300, 600, 1800];
  const EU = ['English', 'German', 'Spanish', 'French'], LANG = [...EU, 'Japanese'];
  // Languages each model knows, the side of its label, and words right in % for the other languages on the Benchmarks page.
  const MORE = {
    'P Mini': { knows: ['English'], side: 'r' },
    P: { knows: EU, side: 'r', right: { German: 96.6, Spanish: 97.2, French: 91.1 } },
    TinyASR: { knows: ['English'], side: 'r' },
    'C Nano': { knows: LANG, side: 'r', right: { German: 97.9, Spanish: 97.8, French: 92.9, Japanese: 93.7 } },
    N: { knows: EU, side: 'l' },
    C: { knows: LANG, side: 'l' },
    Turbo: { knows: LANG, side: 'r', right: { German: 91.8, Spanish: 88.5, French: 88.6, Japanese: 84.9 } },
    Small: { knows: LANG, side: 'r' },
    Base: { knows: LANG, side: 'r' },
  };
  // t: seconds for each length we timed. right: words right in %, by language. ram: the most memory in MB for 1 minute of talk. All from bench.js.
  const M = () => window.BENCH.apps.filter((a) => a.us).map((a) => ({ id: a.id, by: a.m, t: Object.fromEntries(a.t.map((t, i) => [LEN[i], t])), ram: a.ram, ...MORE[a.id], right: { English: a.acc, ...MORE[a.id].right } }));
  // The bar runs from 10 seconds to 30 minutes, and equal steps multiply the time, so short talk has room too.
  // The bar itself is smooth, the time beside it moves in round steps. Both ends are open: about 10 seconds, and 30 minutes or more.
  const STEPS = [10, 15, 20, 30, 45, 60, 120, 180, 300, 600, 900, 1200, 1800], secs = (v) => { const s = 10 * 180 ** (v / 100); return STEPS.reduce((a, b) => Math.abs(Math.log(b / s)) < Math.abs(Math.log(a / s)) ? b : a); };
  const short = (s) => s < 60 ? s + 's' : s / 60 + 'm', step = (s) => s === 1800 ? '30m+' : '~' + short(s), aloud = (s) => (s === 1800 ? '30 minutes or more' : `about ${s < 60 ? s + ' seconds' : s === 60 ? '1 minute' : s / 60 + ' minutes'}`);
  const say = (s) => s < 60 ? s + ' s' : s / 60 + ' min';
  // Between two timed lengths the time is a guess. It only orders the models and is never shown.
  const guess = (m, s) => {
    const k = Object.keys(m.t).map(Number); if (s <= k[0]) return m.t[k[0]] * s / k[0];
    let i = 0; while (i < k.length - 2 && k[i + 1] < s) i++; return m.t[k[i]] * (m.t[k[i + 1]] / m.t[k[i]]) ** (Math.log(s / k[i]) / Math.log(k[i + 1] / k[i]));
  };
  const timed = (m, s) => Object.keys(m.t).map(Number).reduce((a, b) => Math.abs(Math.log(b / s)) < Math.abs(Math.log(a / s)) ? b : a); // the timed length closest to yours
  const LOW = 700; // MB a model may use when you worry about RAM

  D.picker = (el) => {
    const models = M(), acc = models.map((m) => m.right.English), t1 = models.map((m) => m.t[60]), up = acc.filter((a) => a > 90), down = acc.filter((a) => a <= 90);
    const hi = [Math.max(...up), Math.max(...down)], lo = [Math.min(...up), Math.min(...down, hi[1] - 1)], fast = Math.min(...t1), slow = Math.max(...t1); // the edges of the chart
    const S ={ goal: 1, ram: 0, v: 28, lang: 'English', own: null }, calm = matchMedia('(prefers-reduced-motion: reduce)').matches;
    const seg = (k, label, items) => `<div><h3 id="pk-${k}">${label}</h3><div class="seg" role="group" aria-labelledby="pk-${k}" data-k="${k}">${items.map((t, i) => `<button type="button" data-v="${i}">${t}</button>`).join('')}</div></div>`;
    const tick = [10, 30, 60, 300, 600, 1800].map((s) => `<span style="left:${(Math.log(s / 10) / Math.log(180) * 100).toFixed(1)}%">${s === 10 || s === 1800 ? step(s) : short(s)}</span>`).join('');
    el.innerHTML = `<div class="pk-q">${seg('goal', 'What matters more?', ['Speed', 'Balanced', 'Accuracy'])}${seg('ram', 'Do you worry about RAM?', ['No', 'Yes'])}
      <div class="pk-t"><div class="pk-th"><h3 id="pk-time">On average, how long do you talk?</h3><b></b></div><div class="lq"><i class="lq-2"></i><i class="lq-f"></i><i class="lq-1"></i><i class="lq-a lq-l"></i><i class="lq-a lq-r"></i><input type="range" min="0" max="100" step="any" aria-labelledby="pk-time"></div><div class="lq-k" aria-hidden="true">${tick}</div></div></div>
      <div class="pk-b"><div class="pk-c"><canvas aria-hidden="true"></canvas><span class="pk-y">Accuracy</span><span class="pk-x">Speed</span>${[94, 92, Math.floor(hi[1])].map((y) => `<span class="pk-g" data-y="${y}">${y}%</span>`).join('')}${models.map((m, i) => `<button type="button" class="pk-m pk-${m.side}" data-i="${i}" aria-label="Hushpen ${m.id}"><i></i><span>${m.id}</span></button>`).join('')}</div>
      <div class="pk-a"><label>For <select aria-label="Language you dictate in">${LANG.map((l) => `<option>${l}</option>`).join('')}</select></label><div aria-live="polite"><h3></h3><p class="pk-by"></p></div>
        <dl><div><dt>Words right</dt><dd></dd></div><div><dt></dt><dd></dd></div><div><dt>Speech memory for 1 minute</dt><dd></dd></div></dl><p class="pk-2"></p></div></div>`;
    const $ = (q) => el.querySelector(q), $$ = (q) => [...el.querySelectorAll(q)], box = $('.pk-c'), cv = $('canvas'), bar = $('.lq'), range = $('input'), dots = $$('.pk-m'), dd = $$('dd'), dt = $$('dt');

    // Speed counts more for long talk, because there you wait longer. Models far below the best score come last.
    const rank = () => {
      let c = models.filter((m) => m.right[S.lang]); const s = secs(S.v), measured = c.filter((m) => m.ram != null), low = measured.filter((m) => m.ram < LOW);
      if (S.ram && measured.length) c = low.length ? low : measured.sort((a, b) => a.ram - b.ram).slice(0, 1);
      const top = Math.max(...c.map((m) => m.right[S.lang])), main = c.filter((m) => m.right[S.lang] > top - 8), t = main.map((m) => guess(m, s)), a = main.map((m) => m.right[S.lang]);
      const t0 = Math.min(...t), t1 = Math.max(...t), a0 = Math.min(...a), w = [.8, .45, .1][S.goal] + S.v / 400;
      return main.map((m, i) => ({ m, v: w * (t1 > t0 ? 1 - Math.log(t[i] / t0) / Math.log(t1 / t0) : 1) + (1 - w) * (top > a0 ? (a[i] - a0) / (top - a0) : 1) })).sort((x, y) => y.v - x.v).map((x) => x.m);
    };

    // The models never move: right is quicker (1 minute of talk), up is more accurate. Small and Base sit under a cut, far below the rest.
    let G = null, now = null, tone = calm ? 1 : 0;
    const place = () => {
      const W = box.clientWidth, H = box.clientHeight; if (!W) return; const slim = W < 460, L = 50, R = slim ? 58 : 84, cut = H - 116, X = (m) => L + 44 + (W - L - 44 - R) * (1 - Math.log(m.t[60] / fast) / Math.log(slow / fast));
      const Y = (a) => a > 90 ? 48 + (hi[0] - a) / (hi[0] - lo[0]) * (cut - 100) : cut + 24 + (hi[1] - a) / (hi[1] - lo[1]) * 38;
      G = { W, H, L, cut, rx: slim ? 74 : 104, ry: slim ? 60 : 76, p: models.map((m) => [X(m), Y(m.right.English)]) };
      dots.forEach((b, i) => { b.style.left = G.p[i][0] + 'px'; b.style.top = G.p[i][1] + 'px'; }); $$('.pk-g').forEach((g) => { g.style.top = Y(+g.dataset.y) + 'px'; });
      // A name goes to its usual side, or to the first side where it touches no dot and no other name.
      const used = G.p.map(([x, y]) => [x - 11, y - 11, x + 11, y + 11]);
      dots.forEach((b, i) => {
        const [x, y] = G.p[i], w = b.querySelector('span').offsetWidth + 4, side = { r: [x + 12, y - 10, x + w, y + 10], l: [x - w, y - 10, x - 12, y + 10], up: [x - w / 2 + 10, y - 32, x + w / 2 - 10, y - 12], dn: [x - w / 2 + 10, y + 12, x + w / 2 - 10, y + 32] };
        const open = [models[i].side, 'r', 'l', 'up', 'dn'].find((k) => side[k][0] > L && side[k][2] <= W && !used.some((u) => side[k][0] < u[2] && side[k][2] > u[0] && side[k][1] < u[3] && side[k][3] > u[1])) ?? models[i].side;
        used.push(side[open]); for (const k in side) b.classList.toggle('pk-' + k, k === open);
      });
      const d = Math.min(2, devicePixelRatio); cv.width = Math.round(W * d); cv.height = Math.round(H * d); cv.getContext('2d').setTransform(d, 0, 0, d, 0, 0);
    };
    // The dots behind the models: one green region that travels to your model.
    const paint = (ms) => {
      if (!G) return; const { W, H, L, cut, rx, ry, p } = G, c = cv.getContext('2d'), t = ms / 1000, [x1, y1] = p[models.indexOf(shown)]; now ??= [x1, y1]; const e = calm ? 1 : .075; now[0] += (x1 - now[0]) * e; now[1] += (y1 - now[1]) * e; tone += (1 - tone) * .06;
      c.clearRect(0, 0, W, H); c.lineWidth = 1; c.strokeStyle = 'rgba(66, 52, 30, .16)'; c.beginPath(); c.moveTo(L, 8); c.lineTo(L, cut - 5); c.moveTo(L, cut + 5); c.lineTo(L, H - 36); c.lineTo(W, H - 36); c.stroke(); c.setLineDash([2, 5]); c.beginPath(); c.moveTo(L, cut); c.lineTo(W, cut); c.stroke(); c.setLineDash([]);
      const near = [new Path2D(), new Path2D(), new Path2D(), new Path2D()], dot = (q, x, y, r) => { q.moveTo(x + r, y); q.arc(x, y, r, 0, 6.2832); };
      for (let y = 14; y < H - 40; y += 11) for (let x = L + 11; x < W - 2; x += 11) {
        if (Math.abs(y - cut) < 5) continue; const w = Math.sin(t * 1.1 + x * .022 - y * .031) * Math.sin(t * .6 + x * .009 + y * .017), dx = (x - now[0]) / rx, dy = (y - now[1]) / ry, an = Math.atan2(dy, dx), v = tone * (1 - Math.hypot(dx, dy) / (1 + .08 * Math.sin(an * 2 + t * .8) + .06 * Math.sin(an * 3 - t * .6)));
        if (v > .03) dot(near[Math.min(3, Math.floor(v * 5))], x, y, .9 + 2.1 * Math.min(1, v * 1.9) * (.8 + .2 * w));
      }
      near.forEach((q, i) => { c.fillStyle = `rgba(16, 185, 129, ${.22 + .09 * i})`; c.fill(q); });
    };

    let shown = null;
    const draw = () => {
      const s = secs(S.v), r = rank(), m = S.own && S.own.knows.includes(S.lang) ? S.own : r[0], next = r.find((x) => x !== m), len = timed(m, s);
      $$('[data-k]').forEach((g) => [...g.children].forEach((b) => b.setAttribute('aria-pressed', String(+b.dataset.v === S[g.dataset.k]))));
      bar.style.setProperty('--l', S.v / 100); range.value = S.v; range.setAttribute('aria-valuetext', aloud(s)); $('.pk-th b').textContent = step(s);
      dots.forEach((b, i) => { const x = models[i], no = !x.knows.includes(S.lang); b.disabled = no; b.setAttribute('aria-pressed', String(x === m)); b.classList.toggle('dim', no || (!!S.ram && x.ram >= LOW && x !== m)); });
      if (m !== shown) { const first = !shown; shown = m; $('.pk-a h3').textContent = 'Hushpen ' + m.id; $('.pk-by').textContent = m.by; if (!first && !calm) $('.pk-a h3').parentElement.animate([{ opacity: 0, transform: 'translateY(4px)' }, { opacity: 1, transform: 'none' }], { duration: 200, easing: 'cubic-bezier(.22,.8,.24,1)' }); }
      $('.pk-y').textContent = S.lang === 'English' ? 'Accuracy' : 'Accuracy in English'; // the models keep their place, so the axis says which test it shows
      const t = m.t[len]; dd[0].textContent = m.right[S.lang] ? m.right[S.lang].toFixed(1) + '%' : 'Not tested'; dt[1].textContent = `Time for ${say(len)} of talk`; dd[1].textContent = (t < 10 ? t.toFixed(2) : t.toFixed(1)) + ' s'; dd[2].textContent = m.ram == null ? "Not measured" : m.ram < 995 ? Math.round(m.ram / 10) * 10 + ' MB' : (m.ram / 1000).toFixed(1) + ' GB';
      $('.pk-2').textContent = !next ? '' : m === r[0] ? `Second choice: Hushpen ${next.id}` : `Best for your answers: Hushpen ${r[0].id}`;
      if (calm) paint(0);
    };
    el.addEventListener('click', (e) => { const b = e.target.closest('button'); if (!b) return; if (b.dataset.i) S.own = models[b.dataset.i]; else { S[b.parentElement.dataset.k] = +b.dataset.v; S.own = null; } draw(); });
    range.addEventListener('input', () => { bar.classList.remove('hint'); hint.disconnect(); S.v = +range.value; S.own = null; draw(); }); $('select').addEventListener('change', (e) => { S.lang = e.target.value; draw(); });
    // Arrows beside the edge, twice, the first time you see the bar, to show that you can drag it. With Reduce Motion they stand still until you touch it.
    const hint = new IntersectionObserver(([e]) => { if (!e.isIntersecting) return; hint.disconnect(); bar.classList.add('hint'); }, { threshold: 1, rootMargin: '0px 0px -12% 0px' }); hint.observe(bar);
    draw(); new ResizeObserver(() => { place(); if (calm) paint(0); }).observe(box); if (calm) return;

    // It moves only while you can see it.
    let on = false, f = 0; const loop = (ms) => { if (!on) return; if (++f % 2) paint(ms); requestAnimationFrame(loop); };
    new IntersectionObserver(([e]) => { const was = on; on = e.isIntersecting; el.classList.toggle('live', on); if (on && !was) requestAnimationFrame(loop); }).observe(el);
  };
})();
