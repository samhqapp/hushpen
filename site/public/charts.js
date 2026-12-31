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
      <p class="vz-k"><span>Hushpen</span><span class="k-back">Behind Hushpen</span><span class="k-them">Other apps</span></p>`;
    const box = el.querySelector('.vz-b'), svg = el.querySelector('svg'), tip = el.querySelector('.vz-tip');
    const draw = () => {
      const W = box.clientWidth, slim = W < 620, H = slim ? 430 : 512, L = slim ? 62 : 68, Rr = 12, T = 26, B = 66;
      const x0 = .3, x1 = 20, ticks = [.5, 1, 2, 4, 8, 16], y0 = 91.5, y1 = 95.4;
      const X = (v) => L + Math.log(v / x0) / Math.log(x1 / x0) * (W - L - Rr), Y = (v) => H - B - (v - y0) / (y1 - y0) * (H - T - B);
      let best = 0; const front = A.filter((a) => a.us).sort((a, b) => a.s1 - b.s1).filter((a) => a.acc > best && (best = a.acc)), P = front.map((a) => [X(a.s1), Y(a.acc)]), end = P.at(-1);
      const line = P.map((p, i) => (i ? 'L' : 'M') + p.join(' ')).join('');
      const kind = (a) => a.us ? 'us' : front.some((f) => f.s1 <= a.s1 && f.acc >= a.acc) ? 'them back' : 'them';
      dots = A.filter((a) => !a.us || front.includes(a)).map((a) => ({ a, x: X(a.s1), y: Y(a.acc) }));
      // The best corner: 94 or more words right, in under 1 second.
      const bx = L + 6, bw = X(1) - bx, by = Y(94), br = slim ? 5 : 6, best94 = `<g class="best"><clipPath id="vz-corner"><path d="M${bx} ${T - 6}H${bx + bw}V${by - br}a${br} ${br} 0 0 1 ${-br} ${br}H${bx}Z"/></clipPath><filter id="vz-soft" x="-30%" y="-30%" width="160%" height="160%"><feGaussianBlur stdDeviation="${bw < 150 ? 8 : 16}"/></filter><g clip-path="url(#vz-corner)"><rect class="bf" x="${bx + (bw < 150 ? 14 : 32)}" y="${T + (bw < 150 ? 8 : 22)}" width="${bw + 40}" height="${by - T + 40}" filter="url(#vz-soft)"/></g><path class="bl" d="M${bx} ${by}H${bx + bw - br}a${br} ${br} 0 0 0 ${br} ${-br}V${T - 6}"/><text x="${bx + (bw < 150 ? 4 : 16)}" y="${T + (bw < 150 ? 7 : 14)}"${bw < 150 ? ' style="font-size:12px"' : ''}>${bw < 150 ? `Fast and<tspan x="${bx + 4}" dy="14">accurate</tspan>` : 'Fast and accurate'}</text></g>`; // two lines on a phone
      // The words of each axis with one short arrow on the better side: up for more words right, left for less time.
      const arrow = (x, y, turn, dir, wide, words) => {
        const from = dir * (wide / 2 + 10), tip = from + dir * 26;
        return `<g class="ax" transform="translate(${x} ${y}) rotate(${turn})"><path d="M${from} 0H${tip}m${-dir * 5} -4.5l${dir * 5} 4.5l${-dir * 5} 4.5"/><text dy=".33em" text-anchor="middle">${words}</text></g>`;
      };
      const axes = arrow(9, (T + H - B) / 2, -90, 1, 76, 'Words right') + arrow((L + W - Rr) / 2, H - 12, 0, -1, 154, 'Time for 1 minute of talk');
      svg.setAttribute('width', W); svg.setAttribute('height', H); svg.setAttribute('viewBox', `0 0 ${W} ${H}`);
      svg.innerHTML = `<defs><linearGradient id="vz-front" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#10b981" stop-opacity=".2"/><stop offset=".55" stop-color="#10b981" stop-opacity=".07"/><stop offset="1" stop-color="#10b981" stop-opacity="0"/></linearGradient><radialGradient id="vz-best" cx="1" cy="1" r="1"><stop offset="0" stop-color="#6e6e73" stop-opacity=".9"/><stop offset=".3" stop-color="#6e6e73" stop-opacity=".6"/><stop offset=".72" stop-color="#6e6e73" stop-opacity="0"/></radialGradient><clipPath id="vz-clip"><rect x="${L}" y="0" width="${W - L - Rr}" height="${H - B}"/></clipPath></defs>
        <g class="grid">${[92, 93, 94, 95].map((v) => `<line x1="${L}" x2="${W - Rr}" y1="${Y(v)}" y2="${Y(v)}"/><text x="${L - 12}" y="${Y(v) + 5}" text-anchor="end">${v}%</text>`).join('')}${ticks.map((v) => `<line x1="${X(v)}" x2="${X(v)}" y1="${T}" y2="${H - B}"/><text x="${X(v)}" y="${H - B + 24}" text-anchor="middle">${v} s</text>`).join('')}</g>${axes}
        <g clip-path="url(#vz-clip)"><path d="${line}L${W - Rr} ${end[1]}L${W - Rr} ${H - B}L${P[0][0]} ${H - B}Z" fill="url(#vz-front)"/></g>${best94}
        <g clip-path="url(#vz-clip)"><path class="front" d="${line}"/><path class="front more" d="M${end.join(' ')}H${W - Rr}"/></g>
        ${dots.map(({ a, x, y }, i) => {
          const side = a.side, text = a.n, half = text.length * 3.7;
          const lx = side === 'r' ? x + 12 : Math.max(half, Math.min(W - half, x)), ly = side === 'r' ? y + 5 : side === 't' ? y - 13 : y + 24;
          return `<g class="pt ${kind(a)}" data-i="${i}" style="--d:${(x / W).toFixed(2)}" tabindex="0" role="img" aria-label="${a.n}, ${a.m}: ${a.acc}% of words right, ${sec(a.s1)} for 1 minute of talk"><circle class="hit" cx="${x}" cy="${y}" r="13"/><circle cx="${x}" cy="${y}" r="${a.us ? 6.5 : 6}"/>${slim && !a.phone ? '' : `<text x="${lx}" y="${ly}" text-anchor="${side === 'r' ? 'start' : 'middle'}">${text}</text>`}</g>`;
        }).join('')}`;
      hide();
    };
    const hide = () => { tip.hidden = true; svg.querySelectorAll('.pt.on').forEach((g) => g.classList.remove('on')); };
    const point = (i) => {
      hide(); const { a, x, y } = dots[i]; svg.querySelector(`[data-i="${i}"]`).classList.add('on');
      tip.innerHTML = `<b>${a.n}</b><small>${a.m}</small><dl><div><dt>Words right</dt><dd>${a.acc.toFixed(1)}%</dd></div><div><dt>1 minute of talk</dt><dd>${sec(a.s1)}</dd></div></dl>`;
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
    el.innerHTML = `<div class="vz-h"><div><span>Hushpen model</span>${seg('Hushpen model', A.filter((a) => a.us && a.t).map((a) => [a.n, a.n.replace('Hushpen ', '')]), us.n)}</div><div><span>Compared with</span>${seg('Compared with', [...A.filter((a) => !a.us).map((a) => [a.n, a.n]), ['all', 'All']], them.n)}</div></div>
      <div class="vz-b wv" tabindex="0" role="group" aria-label="Seconds to transcribe, by length of the recording. Left and right arrow keys move along the lengths."><svg aria-hidden="true"></svg><p class="wv-big"></p><div class="vz-tip" role="status" hidden></div></div>
      <div class="vz-f">${seg('Recordings shown', [['8', 'Up to 30 min'], ['4', 'Up to 1 min']], '8')}</div>`;
    const [s1, s2, s3] = el.querySelectorAll('.seg'), box = el.querySelector('.vz-b'), svg = el.querySelector('svg'), tip = el.querySelector('.vz-tip'), big = el.querySelector('.wv-big');
    // Hushpen is always green. Another app is coral when it is slower at the last length both have, else gray.
    const color = (o) => { const i = LEN.findLastIndex((_, k) => k < long && us.t[k] != null && o.t[k] != null); return o.t[i] / us.t[i] > .95 ? 'var(--b2)' : '#a3aab1'; };
    const draw = () => {
      const all = !them, O = all ? A.filter((a) => !a.us) : [them];
      if (!all) box.style.setProperty('--them', color(them));
      const W = box.clientWidth, slim = W < 620, H = slim ? 470 : 460, T = slim ? 132 : 30, B = 34, Rr = 40, n = long; // on a phone the big number sits above the lines
      // One app far above the rest does not flatten the others: its line leaves the chart at the top.
      const tops = [us, ...O].map((a) => Math.max(...a.t.slice(0, n).map((v) => v ?? 0))).sort((a, b) => b - a), top = all && tops[0] > 2.5 * tops[1] ? tops[1] : tops[0], step = [.1, .25, .5, 1, 2, 5, 10, 25].find((s) => top / s <= 5), max = Math.ceil(top / step) * step;
      const X = (i) => 1 + i / (n - 1) * (W - Rr - 2), Y = (v) => H - B - v / max * (H - T - B), line = (a) => a.t.slice(0, n).flatMap((v, i) => v == null ? [] : [[X(i), Y(v)]]);
      const area = (a, cls) => { const p = line(a), d = curve(p); return `<path class="ar ${cls}" d="${d}L${p.at(-1)[0]} ${H - B}L${p[0][0]} ${H - B}Z"/><path class="ln ${cls}" d="${d}"/>${p.map(([x, y]) => `<circle class="${cls}" cx="${x}" cy="${y}" r="3"/>`).join('')}`; };
      const name = (a, cls, other) => { const p = line(a), [x, y] = p.at(-1), q = line(other).at(-1)[1], dy = cls === 'us' && Math.abs(y - q) < 30 ? (y >= q ? 28 : -12) : -12; return `<text class="nm ${cls}" x="${x - 12}" y="${Math.max(16, Math.min(H - B - 8, y + dy))}" text-anchor="end">${a.n} ${sec(a.t.slice(0, n).findLast((v) => v != null))}</text>`; };
      // Names of all lines at their right end, moved apart where they would touch.
      const names = (list) => {
        const L = list.map((a) => { const [x, y] = line(a).at(-1); return { a, x, y: Math.max(T - 14, y - 10) }; }).sort((a, b) => a.y - b.y);
        L.forEach((l, i) => { const over = L.slice(0, i).filter((o) => Math.abs(o.x - l.x) < 150).at(-1); if (over) l.y = Math.max(l.y, over.y + 18); });
        const low = Math.max(0, L.at(-1).y - (H - B - 6)); if (low) for (let i = L.length - 1, y = H - B - 6; i >= 0 && L[i].y > y; i--, y -= 18) L[i].y = y;
        return L.map(({ a, x, y }) => `<text class="nm ${a.us ? 'us' : 'them'}" x="${x - 12}" y="${y}" text-anchor="end">${a.n} ${sec(a.t.slice(0, n).findLast((v) => v != null))}${line(a).at(-1)[1] < T - 20 ? ' ↑' : ''}</text>`).join('');
      };
      pts = Array.from({ length: n }, (_, i) => X(i)); at = -1; tip.hidden = true;
      svg.setAttribute('width', W); svg.setAttribute('height', H); svg.setAttribute('viewBox', `0 0 ${W} ${H}`);
      svg.innerHTML = `<defs>${[['us', 'var(--us)', .5, .12], ['them', 'var(--them)', .5, .14]].map(([id, c, a, b]) => `<linearGradient id="wv-${id}" x1="0" y1="0" x2="0" y2="1"><stop offset="0" style="stop-color:${c}" stop-opacity="${a}"/><stop offset="1" style="stop-color:${c}" stop-opacity="${b}"/></linearGradient>`).join('')}</defs>
        <g class="grid">${Array.from({ length: Math.round(max / step) + 1 }, (_, i) => +(i * step).toFixed(2)).map((v) => `<line x1="0" x2="${W - Rr}" y1="${Y(v)}" y2="${Y(v)}"/><text x="${W}" y="${Y(v) + 5}" text-anchor="end">${v} s</text>`).join('')}${pts.map((x, i) => `<line x1="${x}" x2="${x}" y1="${T}" y2="${H - B}"/>${slim && n > 4 && i % 2 === 0 ? '' : `<text x="${i ? x : 0}" y="${H - 10}" text-anchor="${i ? 'middle' : 'start'}">${LEN[i]}</text>`}`).join('')}</g>
        ${all ? `<clipPath id="wv-clip"><rect x="0" y="${T - 4}" width="${W}" height="${H - B - T + 7}"/></clipPath><g clip-path="url(#wv-clip)">${O.map((o) => { const p = line(o); return `<g style="--them:${color(o)}"><path class="ln them" d="${curve(p)}"/>${p.map(([x, y]) => `<circle class="them" cx="${x}" cy="${y}" r="3"/>`).join('')}</g>`; }).join('')}</g>` : area(them, 'them')}${area(us, 'us')}<line class="cross" y1="${T}" y2="${H - B}" visibility="hidden"/>${all ? names([us, ...O]) : name(them, 'them', us) + name(us, 'us', them)}`;
      if (all) {
        const v = us.t[n - 1], out = O.filter((o) => o.t[n - 1] == null), behind = O.filter((o) => o.t[n - 1] == null || o.t[n - 1] > v).length;
        big.innerHTML = `<b>${behind} of ${O.length}</b> apps behind<span>${us.n}, ${LEN[n - 1]} recording</span>${out.map((o) => `<span>${o.n} failed, 3 runs of 3</span>`).join('')}`;
        return;
      }
      const k = Array.from({ length: n }, (_, i) => i).findLast((i) => us.t[i] != null && them.t[i] != null), r = them.t[k] / us.t[k], same = r > .95 && r < 1.1; // "faster" is rounded down, as on the home page
      big.innerHTML = `<b>${same ? 'Same speed' : (r > 1 ? Math.floor(r * 10) / 10 : 1 / r).toFixed(1) + 'x'}</b> ${same ? '' : r > 1 ? 'faster' : 'slower'}<span>${us.n} and ${them.n}, ${LEN[k]} recording</span>${k < n - 1 ? `<span>${them.n} failed at ${LEN[n - 1]}, 3 runs of 3</span>` : ''}`;
    };
    const show = (i) => {
      at = i; const c = svg.querySelector('.cross'); c.setAttribute('visibility', 'visible'); c.setAttribute('x1', pts[i]); c.setAttribute('x2', pts[i]);
      tip.innerHTML = `<b>${LEN[i]} recording</b><dl>${[us, ...(them ? [them] : A.filter((a) => !a.us))].sort((a, b) => (b.t[i] ?? Infinity) - (a.t[i] ?? Infinity) || 0).map((a) => `<div><dt class="k-${a.us ? 'us' : 'them'}"${a.us ? '' : ` style="--them:${color(a)}"`}>${a.n}</dt><dd>${a.t[i] == null ? 'Failed' : sec(a.t[i])}</dd></div>`).join('')}</dl>`; tip.hidden = false;
      placeTip(tip, box, pts[i] + (pts[i] < box.clientWidth / 2 ? 1 : -1) * (tip.offsetWidth / 2 + 14), Math.max(210, tip.offsetHeight + (box.clientWidth < 620 ? 154 : 52)));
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
