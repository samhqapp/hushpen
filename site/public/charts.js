// The charts of the Benchmarks page. Every number is from hushpen/site/public/benchmarks.html (24 December 2026).
// D.<name>(el, params, helpers), the same contract as demos.js.
window.BENCH = {
  x: ['5 s', '15 s', '30 s', '1 min', '2 min', '5 min', '10 min', '30 min'],
  // The best Hushpen models only. The table on the page has all of them.
  // name, model, ours, seconds for each length above, words right out of 100, label side, label on a phone
  apps: [
    ['Hushpen C Nano', 'Cohere Transcribe 2 Nano', 1, [.1, .22, .41, .69, 1.35, 3.09, 6.21, 18.33], 94.2, 'r', 1],
    ['Hushpen N', 'Nemotron Unified', 1, [.07, .16, .33, .8, 1.62, 3.84, 7.8, 23.05], 94.5, 't', 0],
    ['Hushpen P', 'Parakeet v3', 1, [.06, .14, .26, .57, 1.17, 2.89, 5.65, 16.99], 93.6, 'b', 0],
    ['Hushpen P Mini', 'Parakeet TDT-CTC 110M', 1, null, 93.8, 't', 0, .42],
    ['Hushpen Turbo', 'Whisper Large v3 Turbo', 1, [1.16, 1.35, 1.96, 2.76, 5.59, 11.09, 21.13, 64.78], 95, 't', 1],
    ['MacWhisper', 'Whisper Turbo', 0, [1.26, 1.73, 2.96, 4.95, 8.22, 17.37, 32.8, 95.49], 95, 'b', 1],
    ['VoiceInk', 'Whisper Turbo', 0, [1.62, 1.76, 2.25, 4.34, 8.16, 22.34, 32.22, 94.17], 92.1, 'b', 1],
    ['Buzz', 'Whisper Turbo', 0, [13.3, 13.1, 14.16, 15.36, 17.37, 22.43, 31.93, 69.03], 95.1, 't', 1],
    ['FluidVoice', 'Parakeet v3', 0, [.09, .12, .21, .37, .66, 1.53, 2.82, 8.46], 93.5, 'b', 1],
    ['Handy', 'Parakeet Unified English', 0, [.06, .12, .23, .5, 1.15, 4.28, 13.86, null], 94.7, 't', 1],
  ].map(([n, m, us, t, acc, side, phone, one]) => ({ n, m, us, t, acc, side, phone, s1: one ?? t[3] })),
};
(() => {
  const D = window.DEMOS ??= {}, { x: LEN, apps: A } = window.BENCH, by = (n) => A.find((a) => a.n === n);
  const sec = (v) => (v < 10 ? v.toFixed(2) : v.toFixed(1)) + ' s';
  const seg = (label, items, on) => `<div class="seg" role="group" aria-label="${label}">${items.map(([v, t]) => `<button type="button" data-v="${v}" aria-pressed="${v === on}">${t}</button>`).join('')}</div>`;
  const onSeg = (s, f) => s.addEventListener('click', (e) => { const b = e.target.closest('button'); if (!b) return; s.querySelectorAll('button').forEach((x) => x.setAttribute('aria-pressed', x === b)); f(b.dataset.v); });
  const calm = matchMedia('(prefers-reduced-motion: reduce)').matches;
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

  // 1. Accuracy against speed. It shows every other app and the Hushpen models that no other Hushpen model beats on both. The line joins those.
  D.pareto = (el) => {
    let dots = [];
    el.innerHTML = `<div class="vz-h"><h3>Accuracy and speed compared</h3></div>
      <div class="vz-b"><svg></svg><div class="vz-tip" role="status" hidden></div></div>
      <p class="vz-k"><span class="k-front">The best Hushpen models for their speed</span><span class="k-back">Other apps that one of them beats or matches on both</span><span class="k-them">Other apps</span><span class="k-best">Best balance: 94 or more words right, in under 1 second</span></p>`;
    const box = el.querySelector('.vz-b'), svg = el.querySelector('svg'), tip = el.querySelector('.vz-tip');
    const draw = () => {
      const W = box.clientWidth, slim = W < 620, H = slim ? 452 : 512, L = slim ? 58 : 66, Rr = 12, T = 26, B = slim ? 88 : 66;
      const x0 = .3, x1 = 20, ticks = [.5, 1, 2, 4, 8, 16], y0 = 91.5, y1 = 95.4;
      const X = (v) => L + Math.log(v / x0) / Math.log(x1 / x0) * (W - L - Rr), Y = (v) => H - B - (v - y0) / (y1 - y0) * (H - T - B);
      let best = 0; const front = A.filter((a) => a.us).sort((a, b) => a.s1 - b.s1).filter((a) => a.acc > best && (best = a.acc)), P = front.map((a) => [X(a.s1), Y(a.acc)]), end = P.at(-1);
      const line = P.map((p, i) => (i ? 'L' : 'M') + p.join(' ')).join('');
      const kind = (a) => a.us ? 'us' : front.some((f) => f.s1 <= a.s1 && f.acc >= a.acc) ? 'them back' : 'them';
      dots = A.filter((a) => !a.us || front.includes(a)).map((a) => ({ a, x: X(a.s1), y: Y(a.acc) }));
      // The best corner: 94 or more words right, in under 1 second.
      const bx = L + 6, bw = X(1) - bx, by = Y(94), br = slim ? 5 : 6, best94 = `<g class="best"><path class="bf" d="M${bx} ${T - 6}H${bx + bw}V${by - br}a${br} ${br} 0 0 1 ${-br} ${br}H${bx}Z"/><path class="bl" d="M${bx} ${by}H${bx + bw - br}a${br} ${br} 0 0 0 ${br} ${-br}V${T - 6}"/><text x="${bx + (slim ? 10 : 16)}" y="${T + 14}">${slim ? 'Best' : bw < 220 ? 'Best balance' : 'Best balance: fast &amp; accurate'}</text></g>`;
      // An arrow along each axis points to the better side. A light runs along it slowly.
      const arrow = (cls, a, b, words, better, down = 0) => {
        const [x, y] = b, up = cls === 'ax-y', at = `x1="${a[0]}" y1="${a[1]}" x2="${x}" y2="${y}"`, mx = down ? W / 2 : (a[0] + x) / 2, my = (a[1] + y) / 2 + down, put = `x="${mx}" y="${my}" dy=".33em" text-anchor="middle"${up ? ` transform="rotate(-90 ${mx} ${my})"` : ''}`;
        return `<g class="ax ${cls}"><line ${at}/><line class="run" pathLength="100" ${at}/><polyline points="${up ? `${x - 5},${y + 6} ${x},${y} ${x + 5},${y + 6}` : `${x + 6},${y - 5} ${x},${y} ${x + 6},${y + 5}`}"/><text class="gap" aria-hidden="true" ${put}>${words}, <tspan>${better}</tspan></text><text ${put}>${words}, <tspan>${better}</tspan></text></g>`; // .gap cuts the line around the words
      };
      const axes = arrow('ax-y', [9, H - B], [9, T - 8], 'Words right out of 100', 'higher is better') + arrow('ax-x', [W - Rr, H - B + 54], [L, H - B + 54], `Seconds ${slim ? 'for' : 'to transcribe'} 1 minute of talk`, 'lower is better', slim ? 22 : 0); // on a phone the words sit under the arrow
      svg.setAttribute('width', W); svg.setAttribute('height', H); svg.setAttribute('viewBox', `0 0 ${W} ${H}`);
      svg.innerHTML = `<defs><linearGradient id="vz-front" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#10b981" stop-opacity=".2"/><stop offset=".55" stop-color="#10b981" stop-opacity=".07"/><stop offset="1" stop-color="#10b981" stop-opacity="0"/></linearGradient>${[['fill', '#0f9f6e', .3, .5, .17, .05], ['line', '#2f6f46', .95, .35, .6, 0]].map(([k, c, a, at, b, z]) => `<radialGradient id="vz-best-${k}" cx="1" cy="1" r="1"><stop offset="0" stop-color="${c}" stop-opacity="${a}"/><stop offset="${at}" stop-color="${c}" stop-opacity="${b}"/><stop offset="1" stop-color="${c}" stop-opacity="${z}"/></radialGradient>`).join('')}<clipPath id="vz-clip"><rect x="${L}" y="0" width="${W - L - Rr}" height="${H - B}"/></clipPath></defs>
        <g class="grid">${[92, 93, 94, 95].map((v) => `<line x1="${L}" x2="${W - Rr}" y1="${Y(v)}" y2="${Y(v)}"/><text x="${L - 12}" y="${Y(v) + 5}" text-anchor="end">${v}</text>`).join('')}${ticks.map((v) => `<line x1="${X(v)}" x2="${X(v)}" y1="${T}" y2="${H - B}"/><text x="${X(v)}" y="${H - B + 24}" text-anchor="middle">${v} s</text>`).join('')}</g>${axes}
        <g clip-path="url(#vz-clip)"><path d="${line}L${W - Rr} ${end[1]}L${W - Rr} ${H - B}L${P[0][0]} ${H - B}Z" fill="url(#vz-front)"/></g>${best94}
        <g clip-path="url(#vz-clip)"><path class="front" d="${line}"/><path class="front more" d="M${end.join(' ')}H${W - Rr}"/></g>
        ${dots.map(({ a, x, y }, i) => {
          const side = a.side, text = a.n, half = text.length * 3.7;
          const lx = side === 'r' ? x + 12 : Math.max(half, Math.min(W - half, x)), ly = side === 'r' ? y + 5 : side === 't' ? y - 13 : y + 24;
          return `<g class="pt ${kind(a)}" data-i="${i}" style="--d:${(x / W).toFixed(2)}" tabindex="0" role="img" aria-label="${a.n}, ${a.m}: ${a.acc} words right out of 100, ${sec(a.s1)} for 1 minute of talk"><circle class="hit" cx="${x}" cy="${y}" r="13"/><circle cx="${x}" cy="${y}" r="${a.us ? 6.5 : 6}"/>${slim && !a.phone ? '' : `<text x="${lx}" y="${ly}" text-anchor="${side === 'r' ? 'start' : 'middle'}">${text}</text>`}</g>`;
        }).join('')}`;
      hide();
    };
    const hide = () => { tip.hidden = true; svg.querySelectorAll('.pt.on').forEach((g) => g.classList.remove('on')); };
    const point = (i) => {
      hide(); const { a, x, y } = dots[i]; svg.querySelector(`[data-i="${i}"]`).classList.add('on');
      tip.innerHTML = `<b>${a.n}</b><small>${a.m}</small><dl><div><dt>Words right</dt><dd>${a.acc.toFixed(1)} of 100</dd></div><div><dt>1 minute of talk</dt><dd>${sec(a.s1)}</dd></div></dl>`;
      tip.hidden = false; placeTip(tip, box, x, y);
    };
    const near = (e) => { const r = svg.getBoundingClientRect(), d = dots.map((p) => Math.hypot(p.x - e.clientX + r.left, p.y - e.clientY + r.top)), i = d.indexOf(Math.min(...d)); if (d[i] < 34) point(i); else hide(); };
    svg.addEventListener('pointermove', near); svg.addEventListener('pointerdown', near); svg.addEventListener('pointerleave', (e) => e.pointerType === 'mouse' && hide());
    svg.addEventListener('focusin', (e) => { const g = e.target.closest('.pt'); if (g?.matches(':focus-visible')) point(+g.dataset.i); }); svg.addEventListener('focusout', hide);
    fit(box, draw);
  };

  // 2. Two areas on top of each other: a Hushpen model and one other app, for every recording length.
  D.waves = (el) => {
    let us = by('Hushpen C Nano'), them = by('MacWhisper'), long = 8, pts = [], at = -1;
    el.innerHTML = `<div class="vz-h"><div><span>Hushpen model</span>${seg('Hushpen model', A.filter((a) => a.us && a.t).map((a) => [a.n, a.n.replace('Hushpen ', '')]), us.n)}</div><div><span>Compared with</span>${seg('Compared with', A.filter((a) => !a.us).map((a) => [a.n, a.n]), them.n)}</div></div>
      <div class="vz-b wv" tabindex="0" role="group" aria-label="Seconds to transcribe, by length of the recording. Left and right arrow keys move along the lengths."><svg aria-hidden="true"></svg><p class="wv-big"></p><div class="vz-tip" role="status" hidden></div></div>
      <div class="vz-f"><p class="vz-x">Seconds to transcribe, by length of the recording. ${LOWER}</p>${seg('Recordings shown', [['8', 'Up to 30 min'], ['4', 'Up to 1 min']], '8')}</div>`;
    const [s1, s2, s3] = el.querySelectorAll('.seg'), box = el.querySelector('.vz-b'), svg = el.querySelector('svg'), tip = el.querySelector('.vz-tip'), big = el.querySelector('.wv-big');
    const draw = () => {
      const last = LEN.findLastIndex((_, i) => i < long && us.t[i] != null && them.t[i] != null); // Hushpen is always green. The other app is coral when it is slower at this length, else gray.
      box.dataset.win = them.t[last] / us.t[last] > .95 ? 'us' : 'them';
      const W = box.clientWidth, slim = W < 620, H = slim ? 380 : 460, T = 30, B = 34, Rr = 40, n = long;
      const top = Math.max(...[us, them].flatMap((a) => a.t.slice(0, n).map((v) => v ?? 0))), step = [.1, .25, .5, 1, 2, 5, 10, 25].find((s) => top / s <= 5), max = Math.ceil(top / step) * step;
      const X = (i) => 1 + i / (n - 1) * (W - Rr - 2), Y = (v) => H - B - v / max * (H - T - B), line = (a) => a.t.slice(0, n).flatMap((v, i) => v == null ? [] : [[X(i), Y(v)]]);
      const area = (a, cls) => { const p = line(a), d = curve(p); return `<path class="ar ${cls}" d="${d}L${p.at(-1)[0]} ${H - B}L${p[0][0]} ${H - B}Z"/><path class="ln ${cls}" d="${d}"/>${p.map(([x, y]) => `<circle class="${cls}" cx="${x}" cy="${y}" r="3"/>`).join('')}`; };
      const name = (a, cls, other) => { const p = line(a), [x, y] = p.at(-1), q = line(other).at(-1)[1], dy = cls === 'us' && Math.abs(y - q) < 30 ? (y >= q ? 28 : -12) : -12; return `<text class="nm ${cls}" x="${x - 12}" y="${Math.max(16, Math.min(H - B - 8, y + dy))}" text-anchor="end">${a.n} ${sec(a.t.slice(0, n).findLast((v) => v != null))}</text>`; };
      pts = Array.from({ length: n }, (_, i) => X(i)); at = -1; tip.hidden = true;
      svg.setAttribute('width', W); svg.setAttribute('height', H); svg.setAttribute('viewBox', `0 0 ${W} ${H}`);
      svg.innerHTML = `<defs>${[['us', 'var(--us)', .5, .12], ['them', 'var(--them)', .5, .14]].map(([id, c, a, b]) => `<linearGradient id="wv-${id}" x1="0" y1="0" x2="0" y2="1"><stop offset="0" style="stop-color:${c}" stop-opacity="${a}"/><stop offset="1" style="stop-color:${c}" stop-opacity="${b}"/></linearGradient>`).join('')}</defs>
        <g class="grid">${Array.from({ length: Math.round(max / step) + 1 }, (_, i) => +(i * step).toFixed(2)).map((v) => `<line x1="0" x2="${W - Rr}" y1="${Y(v)}" y2="${Y(v)}"/><text x="${W}" y="${Y(v) + 5}" text-anchor="end">${v} s</text>`).join('')}${pts.map((x, i) => `<line x1="${x}" x2="${x}" y1="${T}" y2="${H - B}"/>${slim && n > 4 && i % 2 === 0 ? '' : `<text x="${i ? x : 0}" y="${H - 10}" text-anchor="${i ? 'middle' : 'start'}">${LEN[i]}</text>`}`).join('')}</g>
        ${area(them, 'them')}${area(us, 'us')}<line class="cross" y1="${T}" y2="${H - B}" visibility="hidden"/>${name(them, 'them', us)}${name(us, 'us', them)}`;
      const k = Array.from({ length: n }, (_, i) => i).findLast((i) => us.t[i] != null && them.t[i] != null), r = them.t[k] / us.t[k], same = r > .95 && r < 1.1; // "faster" is rounded down, as on the home page
      big.innerHTML = `<b>${same ? 'Same speed' : (r > 1 ? Math.floor(r * 10) / 10 : 1 / r).toFixed(1) + 'x'}</b> ${same ? '' : r > 1 ? 'faster' : 'slower'}<span>${us.n} and ${them.n}, ${LEN[k]} recording</span>${k < n - 1 ? `<span>${them.n} failed at ${LEN[n - 1]}, 3 runs of 3</span>` : ''}`;
    };
    const show = (i) => {
      at = i; const c = svg.querySelector('.cross'); c.setAttribute('visibility', 'visible'); c.setAttribute('x1', pts[i]); c.setAttribute('x2', pts[i]);
      tip.innerHTML = `<b>${LEN[i]} recording</b><dl>${[[us, 'us'], [them, 'them']].map(([a, k]) => `<div><dt class="k-${k}">${a.n}</dt><dd>${a.t[i] == null ? 'Failed' : sec(a.t[i])}</dd></div>`).join('')}</dl>`; tip.hidden = false;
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
      <div class="pth-c"><p class="pth-t">Result</p><div class="nd nd-9"><b>Text in your app</b><strong aria-hidden="true"></strong><span class="sr" aria-live="polite"></span><i class="pth-b"><u></u><u></u></i><small></small><small></small></div></div></div>`;
    const $ = (s) => el.querySelector(s), $$ = (s) => [...el.querySelectorAll(s)], w = $('.pth'), svg = $('svg');
    const wire = () => {
      const r = w.getBoundingClientRect(), side = getComputedStyle(w).gridTemplateColumns.split(' ').length > 1;
      const p = (e, out) => { const b = e.getBoundingClientRect(); return side ? [(out ? b.right : b.left) - r.left, b.top + b.height / 2 - r.top] : [b.left + b.width / 2 - r.left, (out ? b.bottom : b.top) - r.top]; };
      // Seven thin strands for each link: they leave and arrive spread out and run together in the middle.
      const link = (a, b, on, s) => { const [x, y] = p(a, 1), [X, Y] = p(b, 0); return [-3, -2, -1, 0, 1, 2, 3].map((k) => { const q = k * 3.2, h = side ? (X - x) / 2 : (Y - y) / 2; const d = side ? `M${x} ${y + q}C${x + h} ${y + q / 3} ${X - h} ${Y + q / 3} ${X} ${Y + q}` : `M${x + q} ${y}C${x + q / 3} ${y + h} ${X + q / 3} ${Y - h} ${X + q} ${Y}`; return `<path class="${on ? 'on' : ''}" style="--s:${s}" d="${d}"/>${on ? `<path class="run" pathLength="100" style="--s:${s};--k:${(k * 3 + 9) % 7}" d="${d}"/>` : ''}`; }).join(''); };
      const ms = $$('[data-m]'), cs = $$('[data-c]'), L = []; ms.forEach((a, i) => { L.push([$('.nd-0'), a, i === m, 0]); cs.forEach((b, j) => L.push([a, b, i === m && j === c, 1])); }); cs.forEach((b, j) => L.push([b, $('.nd-9'), j === c, 2]));
      svg.setAttribute('width', w.clientWidth); svg.setAttribute('height', w.clientHeight); svg.innerHTML = L.sort((a, b) => a[2] - b[2]).map((l) => link(...l)).join('');
    };
    // The clock and its bar run at real speed: a wait of 0.30 s takes 0.30 s here.
    let tick = 0;
    const clock = (speech, total, run) => {
      const [u, v] = $$('.pth-b u'), from = performance.now(); cancelAnimationFrame(tick);
      const at = (t) => { $('.nd-9 strong').textContent = t.toFixed(2) + ' s'; u.style.width = Math.min(t, speech) / 2.17 * 100 + '%'; v.style.width = Math.max(0, t - speech) / 2.17 * 100 + '%'; };
      const step = (now) => { const t = Math.max(0, now - from) / 1000; at(Math.min(t, total)); if (t < total) tick = requestAnimationFrame(step); };
      if (run) step(from); else at(total);
    };
    const show = (run) => {
      const x = M[m], total = c ? x[4] : x[2];
      $$('[data-m]').forEach((b, i) => b.setAttribute('aria-pressed', i === m)); $$('[data-c]').forEach((b, i) => b.setAttribute('aria-pressed', i === c));
      $('[data-c="1"] em').textContent = `+${(x[4] - x[2]).toFixed(2)} s`; $('.nd-9 .sr').textContent = total.toFixed(2) + ' s'; clock(x[2], total, run && !calm);
      const [a, b] = $$('.nd-9 small'); a.textContent = 'Middle run. All runs: ' + (c ? x[5] : x[3]); b.textContent = `First use: ${x[6].toFixed(1)} s to load the model`; wire();
    };
    el.addEventListener('click', (e) => { const b = e.target.closest('button'); if (!b) return; el.classList.remove('go'); if (b.dataset.m) m = +b.dataset.m; else c = +b.dataset.c; show(true); });
    el.addEventListener('seen', () => show(true)); show(); new ResizeObserver(wire).observe(w); document.fonts?.ready.then(wire);
  };
})();
