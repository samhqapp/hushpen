// The charts of the Benchmarks page. Every number is from hushpen/site/public/benchmarks.html (24 December 2026)
// and assets/models.json (file sizes). D.<name>(el, params, helpers), the same contract as demos.js.
window.BENCH = {
  x: ['5 s', '15 s', '30 s', '1 min', '2 min', '5 min', '10 min', '30 min'],
  // name, model, ours, seconds for each length above, words right out of 100, download in MB, label side [Speed, Size], label on a phone
  apps: [
    ['Hushpen C Nano', 'Cohere Transcribe 2 Nano', 1, [.1, .22, .41, .69, 1.35, 3.09, 6.21, 18.33], 94.2, 504, 'rb', 1],
    ['Hushpen C', 'Cohere Transcribe 2', 1, null, 94.6, 1250, 'bt', 0, 1.14],
    ['Hushpen N', 'Nemotron Unified', 1, [.07, .16, .33, .8, 1.62, 3.84, 7.8, 23.05], 94.5, 939, 'tb', 0],
    ['Hushpen P', 'Parakeet v3', 1, [.06, .14, .26, .57, 1.17, 2.89, 5.65, 16.99], 93.6, 416, 'bb', 0],
    ['Hushpen P Mini', 'Parakeet TDT-CTC 110M', 1, null, 93.8, 178, 'tt', 0, .42],
    ['Hushpen Turbo', 'Whisper Large v3 Turbo', 1, [1.16, 1.35, 1.96, 2.76, 5.59, 11.09, 21.13, 64.78], 95, 574, 'tt', 1],
    ['Hushpen Small', 'Whisper Small', 1, [.33, .54, .95, 1.51, 2.94, 6.29, 11.59, 34.55], 75.4, 190, 'tt', 1],
    ['Hushpen Base', 'Whisper Base', 1, null, 71.5, 60, 'tt', 1, .66],
    ['MacWhisper', 'Whisper Turbo', 0, [1.26, 1.73, 2.96, 4.95, 8.22, 17.37, 32.8, 95.49], 95, 0, 'b', 1],
    ['VoiceInk', 'Whisper Turbo', 0, [1.62, 1.76, 2.25, 4.34, 8.16, 22.34, 32.22, 94.17], 92.1, 0, 'b', 1],
    ['Buzz', 'Whisper Turbo', 0, [13.3, 13.1, 14.16, 15.36, 17.37, 22.43, 31.93, 69.03], 95.1, 0, 't', 1],
    ['FluidVoice', 'Parakeet v3', 0, [.09, .12, .21, .37, .66, 1.53, 2.82, 8.46], 93.5, 0, 'b', 1],
    ['Handy', 'Parakeet Unified English', 0, [.06, .12, .23, .5, 1.15, 4.28, 13.86, null], 94.7, 0, 't', 1],
  ].map(([n, m, us, t, acc, mb, side, phone, one]) => ({ n, m, us, t, acc, mb, side, phone, s1: one ?? t[3] })),
};
(() => {
  const D = window.DEMOS ??= {}, { x: LEN, apps: A } = window.BENCH, by = (n) => A.find((a) => a.n === n);
  // Marks another app with its name, so site.css gives it the same color in every chart and table.
  const rival = (n) => A.some((a) => !a.us && a.n === n) ? ` data-r="${n}"` : '';
  const sec = (v) => (v < 10 ? v.toFixed(2) : v.toFixed(1)) + ' s', size = (mb) => mb >= 1000 ? (mb / 1000).toFixed(2) + ' GB' : mb + ' MB';
  const seg = (label, items, on) => `<div class="seg" role="group" aria-label="${label}">${items.map(([v, t]) => `<button type="button" data-v="${v}"${rival(v)} aria-pressed="${v === on}">${t}</button>`).join('')}</div>`;
  const onSeg = (s, f) => s.addEventListener('click', (e) => { const b = e.target.closest('button'); if (!b) return; s.querySelectorAll('button').forEach((x) => x.setAttribute('aria-pressed', x === b)); f(b.dataset.v); });
  const LOWER = '<span class="coral">Lower is better.</span>';
  // Draws again when the box gets another width, so text keeps its real size on every screen.
  const fit = (box, draw) => { let w = 0; new ResizeObserver(() => { if (box.clientWidth && box.clientWidth !== w) { w = box.clientWidth; draw(); } }).observe(box); };
  const placeTip = (tip, box, x, y) => { const w = tip.offsetWidth, h = tip.offsetHeight, up = y - h - 16; tip.style.left = Math.max(0, Math.min(box.clientWidth - w, x - w / 2)) + 'px'; tip.style.top = (up < 0 ? y + 16 : up) + 'px'; };
  // A smooth curve that never goes past the measured points (monotone cubic).
  const curve = (p) => {
    const n = p.length, d = [], m = []; for (let i = 0; i < n - 1; i++) d.push((p[i + 1][1] - p[i][1]) / (p[i + 1][0] - p[i][0]));
    for (let i = 0; i < n; i++) m.push(i === 0 ? d[0] : i === n - 1 ? d[n - 2] : d[i - 1] * d[i] <= 0 ? 0 : 2 * d[i - 1] * d[i] / (d[i - 1] + d[i]));
    return p.map(([x, y], i) => { if (!i) return `M${x} ${y}`; const h = (x - p[i - 1][0]) / 3; return `C${p[i - 1][0] + h} ${p[i - 1][1] + m[i - 1] * h} ${x - h} ${y - m[i] * h} ${x} ${y}`; }).join('');
  };

  // 1. Accuracy against speed or download size. The line joins the Hushpen models that no other Hushpen model beats on both.
  D.pareto = (el) => {
    let mode = 'speed', all = true, dots = [];
    el.innerHTML = `<h3 class="vz-t">Accuracy compared with speed and download size</h3><div class="vz-h">${seg('Compare accuracy with', [['speed', 'Speed'], ['size', 'Download size']], mode)}${seg('Apps shown', [['all', 'All apps'], ['us', 'Hushpen only']], 'all')}</div>
      <p class="vz-y">Words right out of 100. Higher is better.</p><div class="vz-b"><svg></svg><div class="vz-tip" role="status" hidden></div></div><p class="vz-x"></p>
      <p class="vz-k"><span class="k-us">Hushpen model</span>${A.filter((a) => !a.us).map((a) => `<span class="k-them"${rival(a.n)}>${a.n}</span>`).join('')}<span class="k-line">The best Hushpen models for their speed or size</span><span class="k-best"></span></p><p class="note vz-n"></p>`;
    const [s1, s2] = el.querySelectorAll('.seg'), box = el.querySelector('.vz-b'), svg = el.querySelector('svg'), tip = el.querySelector('.vz-tip');
    const draw = () => {
      const W = box.clientWidth, slim = W < 620, H = slim ? 400 : 480, L = 34, Rr = 12, T = 26, B = 34, speed = mode === 'speed';
      const [x0, x1, ticks] = speed ? [.3, 20, [.5, 1, 2, 4, 8, 16]] : [48, 1700, [60, 125, 250, 500, 1000]], y0 = 91.5, y1 = 95.4;
      const X = (v) => L + Math.log(v / x0) / Math.log(x1 / x0) * (W - L - Rr), Y = (v) => H - B - (v - y0) / (y1 - y0) * (H - T - B), val = (a) => speed ? a.s1 : a.mb;
      const show = A.filter((a) => a.us || (speed && all)), low = (a) => a.acc < y0;
      let best = 0; const front = A.filter((a) => a.us).sort((a, b) => val(a) - val(b)).filter((a) => a.acc > best && (best = a.acc)), P = front.map((a) => [X(val(a)), Y(a.acc)]), end = P.at(-1);
      const line = P.map((p, i) => (i ? 'L' : 'M') + p.join(' ')).join('');
      dots = show.map((a) => ({ a, x: X(val(a)), y: low(a) ? H - B - 8 : Y(a.acc) }));
      // The best corner: 94 or more words right, in under 1 second or under 1 GB.
      const bx = L + 6, bw = X(speed ? 1 : 1000) - bx, best94 = `<g class="best"><rect x="${bx}" y="${T - 6}" width="${bw}" height="${Y(94) - T + 6}" rx="${slim ? 12 : 18}"/><text x="${bx + (slim ? 10 : 16)}" y="${T + 14}">${slim ? 'Best' : bw < 220 ? 'Best balance' : `Best balance: ${speed ? 'fast' : 'small'} &amp; accurate`}</text></g>`;
      svg.setAttribute('width', W); svg.setAttribute('height', H); svg.setAttribute('viewBox', `0 0 ${W} ${H}`);
      svg.innerHTML = `<defs><linearGradient id="vz-front" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#f0654f" stop-opacity=".34"/><stop offset=".55" stop-color="#f3a878" stop-opacity=".14"/><stop offset="1" stop-color="#f3a878" stop-opacity="0"/></linearGradient><clipPath id="vz-clip"><rect x="${L}" y="0" width="${W - L - Rr}" height="${H - B}"/></clipPath></defs>
        <g class="grid">${[92, 93, 94, 95].map((v) => `<line x1="${L}" x2="${W - Rr}" y1="${Y(v)}" y2="${Y(v)}"/><text x="0" y="${Y(v) + 5}">${v}</text>`).join('')}${ticks.map((v) => `<line x1="${X(v)}" x2="${X(v)}" y1="${T}" y2="${H - B}"/><text x="${X(v)}" y="${H - 10}" text-anchor="middle">${speed ? v + ' s' : size(v).replace('.00', '')}</text>`).join('')}</g>
        <g clip-path="url(#vz-clip)"><path d="${line}L${W - Rr} ${end[1]}L${W - Rr} ${H - B}L${P[0][0]} ${H - B}Z" fill="url(#vz-front)"/></g>${best94}
        <g clip-path="url(#vz-clip)"><path class="front" d="${line}"/><path class="front more" d="M${end.join(' ')}H${W - Rr}"/></g>
        ${dots.map(({ a, x, y }, i) => {
          const side = low(a) ? 't' : a.side[speed ? 0 : 1] || a.side[0], text = low(a) ? `${slim ? '' : a.n + ' '}${a.acc} ↓` : a.n, half = text.length * 3.7;
          const lx = side === 'r' ? x + 12 : Math.max(half, Math.min(W - half, x)), ly = side === 'r' ? y + 5 : side === 't' ? y - 13 : y + 24;
          return `<g class="pt ${a.us ? 'us' : 'them'}${low(a) ? ' low' : ''}"${rival(a.n)} data-i="${i}" tabindex="0" role="img" aria-label="${a.n}, ${a.m}: ${a.acc} words right out of 100, ${speed ? sec(a.s1) + ' for 1 minute of talk' : size(a.mb) + ' download'}"><circle class="hit" cx="${x}" cy="${y}" r="13"/><circle cx="${x}" cy="${y}" r="${a.us ? 6.5 : 6}"/>${slim && !a.phone ? '' : `<text x="${lx}" y="${ly}" text-anchor="${side === 'r' ? 'start' : 'middle'}">${text}</text>`}</g>`;
        }).join('')}`;
      el.querySelector('.vz-x').innerHTML = speed ? `Seconds to transcribe 1 minute of talk. ${LOWER}` : `Download size of the model. <span class="coral">Smaller is better.</span>`;
      el.querySelector('.k-best').textContent = `Best balance: 94 or more words right, ${speed ? 'in under 1 second' : 'in a download under 1 GB'}`;
      el.querySelector('.vz-n').textContent = speed ? 'Hushpen Small and Hushpen Base get 75.4 and 71.5 of 100 words right, below the range of this chart.' : 'We did not measure the download size of the other apps. Hushpen Small and Hushpen Base are below the range of this chart.';
      el.querySelectorAll('.k-them').forEach((k) => { k.classList.toggle('off', !speed || !all); });
      s2.classList.toggle('off', !speed); s2.querySelectorAll('button').forEach((b) => { b.disabled = !speed; }); hide();
    };
    const hide = () => { tip.hidden = true; svg.querySelectorAll('.pt.on').forEach((g) => g.classList.remove('on')); };
    const point = (i) => {
      hide(); const { a, x, y } = dots[i]; svg.querySelector(`[data-i="${i}"]`).classList.add('on');
      tip.innerHTML = `<b${rival(a.n)}>${a.n}</b><small>${a.m}</small><dl><div><dt>Words right</dt><dd>${a.acc.toFixed(1)} of 100</dd></div><div><dt>1 minute of talk</dt><dd>${sec(a.s1)}</dd></div>${a.mb ? `<div><dt>Download</dt><dd>${size(a.mb)}</dd></div>` : ''}</dl>`;
      tip.hidden = false; placeTip(tip, box, x, y);
    };
    const near = (e) => { const r = svg.getBoundingClientRect(), d = dots.map((p) => Math.hypot(p.x - e.clientX + r.left, p.y - e.clientY + r.top)), i = d.indexOf(Math.min(...d)); if (d[i] < 34) point(i); else hide(); };
    svg.addEventListener('pointermove', near); svg.addEventListener('pointerdown', near); svg.addEventListener('pointerleave', (e) => e.pointerType === 'mouse' && hide());
    svg.addEventListener('focusin', (e) => { const g = e.target.closest('.pt'); if (g?.matches(':focus-visible')) point(+g.dataset.i); }); svg.addEventListener('focusout', hide);
    onSeg(s1, (v) => { mode = v; draw(); }); onSeg(s2, (v) => { all = v === 'all'; draw(); }); fit(box, draw);
  };

  // 2. Two areas on top of each other: a Hushpen model and one other app, for every recording length.
  D.waves = (el) => {
    let us = by('Hushpen C Nano'), them = by('MacWhisper'), long = 8, pts = [], at = -1;
    el.innerHTML = `<div class="vz-h"><div><span>Hushpen model</span>${seg('Hushpen model', A.filter((a) => a.us && a.t).map((a) => [a.n, a.n.replace('Hushpen ', '')]), us.n)}</div><div><span>Compared with</span>${seg('Compared with', A.filter((a) => !a.us).map((a) => [a.n, a.n]), them.n)}</div></div>
      <div class="vz-b wv" tabindex="0" role="group" aria-label="Seconds to transcribe, by length of the recording. Left and right arrow keys move along the lengths."><svg aria-hidden="true"></svg><p class="wv-big"></p><div class="vz-tip" role="status" hidden></div></div>
      <div class="vz-f"><p class="vz-x">Seconds to transcribe, by length of the recording. ${LOWER}</p>${seg('Recordings shown', [['8', 'Up to 30 min'], ['4', 'Up to 1 min']], '8')}</div>`;
    const [s1, s2, s3] = el.querySelectorAll('.seg'), box = el.querySelector('.vz-b'), svg = el.querySelector('svg'), tip = el.querySelector('.vz-tip'), big = el.querySelector('.wv-big');
    const draw = () => {
      box.dataset.r = them.n; // the line, the area and the tip take the color of the other app
      const W = box.clientWidth, slim = W < 620, H = slim ? 380 : 460, T = 30, B = 34, Rr = 40, n = long;
      const top = Math.max(...[us, them].flatMap((a) => a.t.slice(0, n).map((v) => v ?? 0))), step = [.1, .25, .5, 1, 2, 5, 10, 25].find((s) => top / s <= 5), max = Math.ceil(top / step) * step;
      const X = (i) => 1 + i / (n - 1) * (W - Rr - 2), Y = (v) => H - B - v / max * (H - T - B), line = (a) => a.t.slice(0, n).flatMap((v, i) => v == null ? [] : [[X(i), Y(v)]]);
      const area = (a, cls) => { const p = line(a), d = curve(p); return `<path class="ar ${cls}" d="${d}L${p.at(-1)[0]} ${H - B}L${p[0][0]} ${H - B}Z"/><path class="ln ${cls}" d="${d}"/>${p.map(([x, y]) => `<circle class="${cls}" cx="${x}" cy="${y}" r="3"/>`).join('')}`; };
      const name = (a, cls, other) => { const p = line(a), [x, y] = p.at(-1), q = line(other).at(-1)[1], dy = cls === 'us' && Math.abs(y - q) < 30 ? (y >= q ? 28 : -12) : -12; return `<text class="nm ${cls}" x="${x - 12}" y="${Math.max(16, Math.min(H - B - 8, y + dy))}" text-anchor="end">${a.n} ${sec(a.t.slice(0, n).findLast((v) => v != null))}</text>`; };
      pts = Array.from({ length: n }, (_, i) => X(i)); at = -1; tip.hidden = true;
      svg.setAttribute('width', W); svg.setAttribute('height', H); svg.setAttribute('viewBox', `0 0 ${W} ${H}`);
      svg.innerHTML = `<defs>${[['us', '#f0654f', .62, .16], ['them', 'var(--r)', .42, .1]].map(([id, c, a, b]) => `<linearGradient id="wv-${id}" x1="0" y1="0" x2="0" y2="1"><stop offset="0" style="stop-color:${c}" stop-opacity="${a}"/><stop offset="1" style="stop-color:${c}" stop-opacity="${b}"/></linearGradient>`).join('')}</defs>
        <g class="grid">${Array.from({ length: Math.round(max / step) + 1 }, (_, i) => +(i * step).toFixed(2)).map((v) => `<line x1="0" x2="${W - Rr}" y1="${Y(v)}" y2="${Y(v)}"/><text x="${W}" y="${Y(v) + 5}" text-anchor="end">${v} s</text>`).join('')}${pts.map((x, i) => `<line x1="${x}" x2="${x}" y1="${T}" y2="${H - B}"/>${slim && n > 4 && i % 2 === 0 ? '' : `<text x="${i ? x : 0}" y="${H - 10}" text-anchor="${i ? 'middle' : 'start'}">${LEN[i]}</text>`}`).join('')}</g>
        ${area(them, 'them')}${area(us, 'us')}<line class="cross" y1="${T}" y2="${H - B}" visibility="hidden"/>${name(them, 'them', us)}${name(us, 'us', them)}`;
      const k = Array.from({ length: n }, (_, i) => i).findLast((i) => us.t[i] != null && them.t[i] != null), r = them.t[k] / us.t[k], same = r > .95 && r < 1.1; // "faster" is rounded down, as on the home page
      big.innerHTML = `<b>${same ? 'Same speed' : (r > 1 ? Math.floor(r * 10) / 10 : 1 / r).toFixed(1) + 'x'}</b> ${same ? '' : r > 1 ? 'faster' : 'slower'}<span>${us.n} and ${them.n}, ${LEN[k]} recording</span>${k < n - 1 ? `<span>${them.n} gave no text at ${LEN[n - 1]}, 3 runs of 3</span>` : ''}`;
    };
    const show = (i) => {
      at = i; const c = svg.querySelector('.cross'); c.setAttribute('visibility', 'visible'); c.setAttribute('x1', pts[i]); c.setAttribute('x2', pts[i]);
      tip.innerHTML = `<b>${LEN[i]} recording</b><dl>${[[us, 'us'], [them, 'them']].map(([a, k]) => `<div><dt class="k-${k}">${a.n}</dt><dd>${a.t[i] == null ? 'No text' : sec(a.t[i])}</dd></div>`).join('')}</dl>`; tip.hidden = false;
      placeTip(tip, box, pts[i] + (pts[i] < box.clientWidth / 2 ? 1 : -1) * (tip.offsetWidth / 2 + 14), 210);
    };
    const hide = () => { at = -1; tip.hidden = true; svg.querySelector('.cross').setAttribute('visibility', 'hidden'); };
    const near = (e) => { const x = e.clientX - svg.getBoundingClientRect().left, d = pts.map((p) => Math.abs(p - x)); show(d.indexOf(Math.min(...d))); };
    box.addEventListener('pointermove', near); box.addEventListener('pointerdown', near); box.addEventListener('pointerleave', (e) => e.pointerType === 'mouse' && hide()); box.addEventListener('blur', hide);
    box.addEventListener('keydown', (e) => { const d = { ArrowRight: 1, ArrowLeft: -1 }[e.key]; if (d) { e.preventDefault(); show(Math.max(0, Math.min(pts.length - 1, at < 0 ? 0 : at + d))); } });
    onSeg(s1, (v) => { us = by(v); draw(); }); onSeg(s2, (v) => { them = by(v); draw(); }); onSeg(s3, (v) => { long = +v; draw(); }); fit(box, draw);
  };

  // 3. What happens between your last word and the text: one path through the steps, with the measured time of each.
  D.path = (el) => {
    const M = [['Hushpen N', 'Nemotron Unified', .3, '0.29 to 0.33 s, 3 runs', .79, '0.74 to 0.89 s, 4 runs', 1.7], ['Hushpen P', 'Parakeet v3', .48, '0.46 to 0.51 s, 3 runs', .94, '0.94 to 1.01 s, 3 runs', .6], ['Hushpen Turbo', 'Whisper Large v3 Turbo', 1.69, '1.68 to 1.69 s, 3 runs', 2.17, '2.15 to 2.22 s, 3 runs', .8]];
    let m = 0, c = 0;
    el.innerHTML = `<div class="pth"><svg aria-hidden="true"></svg>
      <div class="pth-c"><p class="pth-t">Start</p><div class="nd nd-0"><b>You stop talking</b><small>0 s</small></div></div>
      <div class="pth-c" role="group" aria-label="Speech model"><p class="pth-t">Speech to text</p>${M.map((x, i) => `<button type="button" class="nd" data-m="${i}"><b>${x[0]}</b><small>${x[1]}</small><em>${x[2].toFixed(2)} s</em></button>`).join('')}</div>
      <div class="pth-c" role="group" aria-label="Text cleanup"><p class="pth-t">Text cleanup</p><button type="button" class="nd" data-c="0"><b>No AI cleanup</b><small>Rules only</small><em>0 s</em></button><button type="button" class="nd" data-c="1"><b>S1-mini</b><small>AI cleanup</small><em></em></button></div>
      <div class="pth-c"><p class="pth-t">Result</p><div class="nd nd-9" aria-live="polite"><b>Text in your app</b><strong></strong><i class="pth-b"><u></u><u></u></i><small></small><small></small></div></div></div>`;
    const $ = (s) => el.querySelector(s), $$ = (s) => [...el.querySelectorAll(s)], w = $('.pth'), svg = $('svg');
    const wire = () => {
      const r = w.getBoundingClientRect(), side = getComputedStyle(w).gridTemplateColumns.split(' ').length > 1;
      const p = (e, out) => { const b = e.getBoundingClientRect(); return side ? [(out ? b.right : b.left) - r.left, b.top + b.height / 2 - r.top] : [b.left + b.width / 2 - r.left, (out ? b.bottom : b.top) - r.top]; };
      // Seven thin strands for each link: they leave and arrive spread out and run together in the middle.
      const link = (a, b, on) => { const [x, y] = p(a, 1), [X, Y] = p(b, 0); return [-3, -2, -1, 0, 1, 2, 3].map((k) => { const s = k * 3.2, h = side ? (X - x) / 2 : (Y - y) / 2; return `<path class="${on ? 'on' : ''}" d="${side ? `M${x} ${y + s}C${x + h} ${y + s / 3} ${X - h} ${Y + s / 3} ${X} ${Y + s}` : `M${x + s} ${y}C${x + s / 3} ${y + h} ${X + s / 3} ${Y - h} ${X + s} ${Y}`}"/>`; }).join(''); };
      const ms = $$('[data-m]'), cs = $$('[data-c]'), L = []; ms.forEach((a, i) => { L.push([$('.nd-0'), a, i === m]); cs.forEach((b, j) => L.push([a, b, i === m && j === c])); }); cs.forEach((b, j) => L.push([b, $('.nd-9'), j === c]));
      svg.setAttribute('width', w.clientWidth); svg.setAttribute('height', w.clientHeight); svg.innerHTML = L.sort((a, b) => a[2] - b[2]).map((l) => link(...l)).join('');
    };
    const show = () => {
      const x = M[m], total = c ? x[4] : x[2];
      $$('[data-m]').forEach((b, i) => b.setAttribute('aria-pressed', i === m)); $$('[data-c]').forEach((b, i) => b.setAttribute('aria-pressed', i === c));
      $('[data-c="1"] em').textContent = `+${(x[4] - x[2]).toFixed(2)} s`; $('.nd-9 strong').textContent = total.toFixed(2) + ' s';
      const [u, v] = $$('.pth-b u'); u.style.width = x[2] / 2.17 * 100 + '%'; v.style.width = (c ? x[4] - x[2] : 0) / 2.17 * 100 + '%';
      const [a, b] = $$('.nd-9 small'); a.textContent = 'Middle run. All runs: ' + (c ? x[5] : x[3]); b.textContent = `First use: ${x[6].toFixed(1)} s to load the model`; wire();
    };
    el.addEventListener('click', (e) => { const b = e.target.closest('button'); if (!b) return; if (b.dataset.m) m = +b.dataset.m; else c = +b.dataset.c; show(); });
    show(); new ResizeObserver(wire).observe(w); document.fonts?.ready.then(wire);
  };
})();
