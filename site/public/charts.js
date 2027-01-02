// The charts of the Benchmarks page. Every number is from bench.js, which site/scripts/bench.mjs writes.
// D.<name>(el, params, helpers), the same contract as demos.js.
(() => {
  const D = window.DEMOS ??= {}, { x: LEN, apps: ALL, versus } = window.BENCH;
  // front: the models that no other model of the same app beats on both speed and accuracy. quick: the quickest of them, one for each app.
  // Show the default as a reference point without changing the performance line.
  const visible = (a) => a.front || a.id === 'TinyASR';
  const F = ALL.filter(visible).map((a) => ({ ...a, s1: a.t[3] })), A = ALL.filter((a) => a.us ? visible(a) : a.quick), by = (n) => A.find((a) => a.n === n);
  const sec = (v) => (v < 10 ? v.toFixed(2) : v.toFixed(1)) + ' s';
  const seg = (label, items, on) => `<div class="seg" role="group" aria-label="${label}">${items.map(([v, t]) => `<button type="button" data-v="${v}" aria-pressed="${v === on}">${t}</button>`).join('')}</div>`;
  const onSeg = (s, f) => s.addEventListener('click', (e) => { const b = e.target.closest('button'); if (!b) return; s.querySelectorAll('button').forEach((x) => x.setAttribute('aria-pressed', x === b)); f(b.dataset.v); });
  // Draws again when the box gets another width, so text keeps its real size on every screen.
  const fit = (box, draw) => { let w = 0; new ResizeObserver(() => { if (box.clientWidth && box.clientWidth !== w) { w = box.clientWidth; draw(); } }).observe(box); };
  const placeTip = (tip, box, x, y) => { const w = tip.offsetWidth, h = tip.offsetHeight, up = y - h - 16; tip.style.left = Math.max(0, Math.min(box.clientWidth - w, x - w / 2)) + 'px'; tip.style.top = (up < 0 ? y + 16 : up) + 'px'; };
  // A smooth curve that never goes past the measured points (monotone cubic).
  const curve = (p) => {
    const n = p.length, d = [], m = []; for (let i = 0; i < n - 1; i++) d.push((p[i + 1][1] - p[i][1]) / (p[i + 1][0] - p[i][0]));
    for (let i = 0; i < n; i++) m.push(i === 0 ? d[0] : i === n - 1 ? d[n - 2] : d[i - 1] * d[i] <= 0 ? 0 : 2 * d[i - 1] * d[i] / (d[i - 1] + d[i]));
    return p.map(([x, y], i) => { if (!i) return `M${x} ${y}`; const h = (x - p[i - 1][0]) / 3; return `C${p[i - 1][0] + h} ${p[i - 1][1] + m[i - 1] * h} ${x - h} ${y - m[i] * h} ${x} ${y}`; }).join('');
  };

  // 1. Accuracy against speed, including TinyASR. The line joins only the leading Hushpen models.
  D.pareto = (el) => {
    let dots = [], open = -1;
    el.innerHTML = `<div class="vz-h"><h3>Accuracy and speed compared</h3></div>
      <div class="vz-b"><svg></svg><div class="vz-tip" role="status" hidden></div></div>
      <p class="vz-k"><span>Hushpen</span><span class="k-back">Behind Hushpen</span><span class="k-them">Level with it, or ahead</span></p>`;
    const box = el.querySelector('.vz-b'), svg = el.querySelector('svg'), tip = el.querySelector('.vz-tip');
    const pen = document.createElement('canvas').getContext('2d'), wide = (d) => { pen.font = `${d.l[0].us ? 600 : 500} 13px ${getComputedStyle(box).fontFamily}`; return Math.ceil(pen.measureText(d.text).width) + 2; };
    const draw = () => {
      const W = box.clientWidth, slim = W < 620, H = slim ? 580 : 512, L = slim ? 62 : 68, Rr = 12, T = 26, B = 66;
      const x0 = .16, x1 = 12, ticks = slim ? [.25, .5, 1, 2, 4, 8] : [.2, .5, 1, 2, 4, 8], y0 = 91.5, y1 = 95.4;
      const X = (v) => L + Math.log(v / x0) / Math.log(x1 / x0) * (W - L - Rr), Y = (v) => H - B - (v - y0) / (y1 - y0) * (H - T - B);
      const front = F.filter((a) => a.us && a.front).sort((a, b) => a.s1 - b.s1), P = front.map((a) => [X(a.s1), Y(a.acc)]), end = P.at(-1);
      const line = P.map((p, i) => (i ? 'L' : 'M') + p.join(' ')).join('');
      // Compared as the numbers are shown, so a result that reads the same as ours is level, not behind.
      const at2 = (a) => +a.s1.toFixed(2), at1 = (a) => +a.acc.toFixed(1), kind = (a) => a.us ? 'us' : front.some((f) => at2(f) <= at2(a) && at1(f) >= at1(a) && (at2(f) < at2(a) || at1(f) > at1(a))) ? 'them back' : 'them';
      // Two results on the same spot share one dot, and its box lists both.
      dots = []; for (const a of [...front, ...F.filter((f) => !f.front || !f.us)]) { const x = X(a.s1), y = Y(a.acc), d = dots.find((o) => !a.us && Math.hypot(o.x - x, o.y - y) < (slim && !o.l[0].us ? 10 : 6)); if (d) d.l.push(a); else dots.push({ l: [a], x, y }); }
      // The best corner: 94 or more words right, in under 1 second.
      const bx = L + 6, bw = X(1) - bx, by = Y(94), br = slim ? 5 : 6, best94 = `<g class="best"><clipPath id="vz-corner"><path d="M${bx} ${T - 6}H${bx + bw}V${by - br}a${br} ${br} 0 0 1 ${-br} ${br}H${bx}Z"/></clipPath><filter id="vz-soft" x="-30%" y="-30%" width="160%" height="160%"><feGaussianBlur stdDeviation="${bw < 150 ? 8 : 16}"/></filter><g clip-path="url(#vz-corner)"><rect class="bf" x="${bx + (bw < 150 ? 14 : 32)}" y="${T + (bw < 150 ? 8 : 22)}" width="${bw + 40}" height="${by - T + 40}" filter="url(#vz-soft)"/></g><path class="bl" d="M${bx} ${by}H${bx + bw - br}a${br} ${br} 0 0 0 ${br} ${-br}V${T - 6}"/><text x="${bx + (bw < 150 ? 4 : 16)}" y="${T + (bw < 150 ? 7 : 14)}"${bw < 150 ? ' style="font-size:12px"' : ''}>${bw < 150 ? `Fast and<tspan x="${bx + 4}" dy="14">accurate</tspan>` : 'Fast and accurate'}</text></g>`; // two lines on a phone
      // The words of each axis with one short arrow on the better side: up for more words right, left for less time.
      const arrow = (x, y, turn, dir, wide, words) => {
        const from = dir * (wide / 2 + 10), tip = from + dir * 26;
        return `<g class="ax" transform="translate(${x} ${y}) rotate(${turn})"><path d="M${from} 0H${tip}m${-dir * 5} -4.5l${dir * 5} 4.5l${-dir * 5} 4.5"/><text dy=".33em" text-anchor="middle">${words}</text></g>`;
      };
      // A name goes to the first free side of its dot, Hushpen first, away from the line and never closer to another dot.
      const away = (b, o) => Math.hypot(Math.max(b[0] - o.x, 0, o.x - b[2]), Math.max(b[1] - o.y, 0, o.y - b[3])), onLine = P.slice(1).flatMap(([x, y], i) => Array.from({ length: 24 }, (_, k) => { const t = k / 24, u = P[i][0] + (x - P[i][0]) * t, v = P[i][1] + (y - P[i][1]) * t; return [u - 1, v - 1, u + 1, v + 1]; }));
      const busy = [...onLine, [bx, T - 6, bx + (bw < 150 ? 66 : 150), T + (bw < 150 ? 26 : 20)], ...dots.map((d) => [d.x - 7, d.y - 7, d.x + 7, d.y + 7])];
      const room = ([a, b, c, d]) => [a - 6, b - 2, c + 6, d + 2]; // some room around a name, so two names never touch
      const inside = (b, u, v) => u > b[0] && u < b[2] && v > b[1] && v < b[3];
      // When a name finds no room, all names are placed again and that one goes first.
      let taken; for (let round = 0; round < 12 && dots.some((d) => !d.at); round++) {
      taken = [...busy]; for (const d of dots) { d.first = (d.first ?? 0) + (round && !d.at ? 1 : 0); }
      for (const d of dots) d.at = d.to = null;
      for (const ours of [true, false]) {
      const group = dots.filter((d) => !!d.l[0].us === ours).sort((a, b) => b.first - a.first || a.x - b.x); // the quickest first
      for (const d of group) {
        d.text = d.l.map((a) => slim && a.us ? a.id : a.n).join(', '); const w = wide(d);
        // When every side of a Hushpen dot is busy, a second round lets its name touch the line.
        for (const tight of d.l[0].us ? [0, onLine.length] : [0]) for (const [x, y] of d.at ? [] : [[d.x + 11, d.y - 8], [d.x - w - 11, d.y - 8], [d.x - w / 2, d.y - 27], [d.x - w / 2, d.y + 10], [d.x + 6, d.y - 25], [d.x + 6, d.y + 8], [d.x - w - 6, d.y - 25], [d.x - w - 6, d.y + 8]]) {
          const b = [x, y, x + w, y + 16]; if (x < L + 2 || b[2] > W || y < 4 || b[3] > H - B || taken.slice(tight).some((t) => b[0] < t[2] && b[2] > t[0] && b[1] < t[3] && b[3] > t[1]) || !tight && dots.some((o) => o !== d && away(b, o) <= away(b, d) * (d.l[0].us || round > 5 ? 1 : 1.4))) continue;
          taken.push(room(b)); d.at = [x + w / 2, y + 13]; break;
        }
      }
      // A dot with no room beside it gets its name a little further away, with a thin line to it. If that fails too, the box has the name.
      for (const d of group) if (!d.at) {
        const w = wide(d), tries = [];
        for (let dx = -110; dx <= 110; dx += 5) for (let dy = -100; dy <= 130; dy += 6) tries.push([d.x + dx - w / 2, d.y + dy]);
        const gap = ([x, y]) => away([x, y, x + w, y + 16], d); tries.sort((a, b) => gap(a) - gap(b));
        for (const [x, y] of tries) {
          const b = [x, y, x + w, y + 16], to = [Math.max(x + 4, Math.min(x + w - 4, d.x)), d.y < y ? y + 1 : y + 15], far = Math.hypot(to[0] - d.x, to[1] - d.y);
          if (far < 12 || far > (slim ? 130 : 70) || x < L + 2 || b[2] > W || y < 4 || b[3] > H - B || taken.some((t) => b[0] - 3 < t[2] && b[2] + 3 > t[0] && b[1] < t[3] && b[3] > t[1])) continue;
          const way = Array.from({ length: 30 }, (_, k) => [d.x + (to[0] - d.x) * (k + 1) / 31, d.y + (to[1] - d.y) * (k + 1) / 31]);
          if (way.some(([u, v]) => dots.some((o) => o !== d && Math.hypot(o.x - u, o.y - v) < 8) || taken.slice(onLine.length + 1 + dots.length).some((t) => inside(t, u, v)))) continue;
          taken.push(room(b), ...way.map(([u, v]) => [u - 1, v - 1, u + 1, v + 1])); d.at = [x + w / 2, y + 13]; d.to = to; break;
        }
      }
      }
      }
      const axes = arrow(9, (T + H - B) / 2, -90, 1, 76, 'Words right') + arrow((L + W - Rr) / 2, H - 12, 0, -1, 154, 'Time for 1 minute of talk');
      svg.setAttribute('width', W); svg.setAttribute('height', H); svg.setAttribute('viewBox', `0 0 ${W} ${H}`);
      svg.innerHTML = `<defs><linearGradient id="vz-front" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#10b981" stop-opacity=".2"/><stop offset=".55" stop-color="#10b981" stop-opacity=".07"/><stop offset="1" stop-color="#10b981" stop-opacity="0"/></linearGradient><radialGradient id="vz-best" cx="1" cy="1" r="1"><stop offset="0" stop-color="#6e6e73" stop-opacity=".9"/><stop offset=".3" stop-color="#6e6e73" stop-opacity=".6"/><stop offset=".72" stop-color="#6e6e73" stop-opacity="0"/></radialGradient><clipPath id="vz-clip"><rect x="${L}" y="0" width="${W - L - Rr}" height="${H - B}"/></clipPath></defs>
        <g class="grid">${[92, 93, 94, 95].map((v) => `<line x1="${L}" x2="${W - Rr}" y1="${Y(v)}" y2="${Y(v)}"/><text x="${L - 12}" y="${Y(v) + 5}" text-anchor="end">${v}%</text>`).join('')}${ticks.map((v) => `<line x1="${X(v)}" x2="${X(v)}" y1="${T}" y2="${H - B}"/><text x="${X(v)}" y="${H - B + 24}" text-anchor="middle">${v} s</text>`).join('')}</g>${axes}
        <g clip-path="url(#vz-clip)"><path d="${line}L${W - Rr} ${end[1]}L${W - Rr} ${H - B}L${P[0][0]} ${H - B}Z" fill="url(#vz-front)"/></g>${best94}
        <g clip-path="url(#vz-clip)"><path class="front" d="${line}"/><path class="front more" d="M${end.join(' ')}H${W - Rr}"/></g>
        ${dots.map((d, i) => d.to ? `<path class="lead" data-l="${i}" d="M${d.x} ${d.y}L${d.to.join(' ')}"/>` : '').join('')}
        ${dots.map(({ l, x, y, text, at }, i) => `<g class="pt ${kind(l[0])}" data-i="${i}" style="--d:${(x / W).toFixed(2)}" tabindex="0" role="img" aria-label="${l.map((a) => `${a.n}, ${a.m}: ${a.acc.toFixed(1)}% of words right, ${sec(a.s1)} for 1 minute of talk${a.mem ? `, memory ${a.mem[0]}` : ''}`).join('. ')}"><circle class="hit" cx="${x}" cy="${y}" r="13"/><circle cx="${x}" cy="${y}" r="${l[0].us ? 6.5 : 6}"/>${at ? `<text x="${at[0]}" y="${at[1]}" text-anchor="middle">${text}</text>` : ''}</g>`).reverse().join('')}`;
      hide();
    };
    const hide = () => { open = -1; tip.hidden = true; svg.querySelectorAll('.under').forEach((n) => n.classList.remove('under')); svg.querySelectorAll('.pt.on').forEach((g) => g.classList.remove('on')); };
    // The box opens at the nearest place where it covers no name and no dot. Where there is no such place, a name it would cut fades out.
    const place = (x, y) => {
      // getBBox does not see the pop-in motion of the dots. Only the turned words of the axes need the place on screen.
      const o = svg.getBoundingClientRect(), words = [...svg.querySelectorAll('text')].map((el) => { const r = el.closest('.ax') ? el.getBoundingClientRect() : el.getBBox(), at = el.closest('.ax') ? o : { left: 0, top: 0 }, pt = el.closest('.pt'); return { el, axis: !pt, line: pt && svg.querySelector(`[data-l="${pt.dataset.i}"]`), b: [r.x - at.left, r.y - at.top, r.x - at.left + r.width, r.y - at.top + r.height] }; });
      const w = tip.offsetWidth, h = tip.offsetHeight, W = box.clientWidth, H = box.clientHeight, [step, side] = W < 620 ? [2, 12] : [4, 0], hit = (b, u, v, g) => b[0] - g < u + w && b[2] + g > u && b[1] - g < v + h && b[3] + g > v; let best = [Infinity];
      for (let v = -40; v <= H + 18 - h; v += step) for (let u = 0; u <= W - w + side; u += step) {
        const far = Math.hypot(Math.max(u - x, 0, x - u - w), Math.max(v - y, 0, y - v - h)); if (far < 14 || far >= best[0]) continue;
        let cost = far; for (const o of words) if (hit(o.b, u, v, 2)) cost += o.axis ? 150 : 400; for (const d of dots) if (hit([d.x - 6, d.y - 6, d.x + 6, d.y + 6], u, v, 2)) cost += 400;
        if (cost < best[0]) best = [cost, u, v];
      }
      const [, u, v] = best; tip.style.left = u + 'px'; tip.style.top = v + 'px'; for (const o of words) if (hit(o.b, u, v, 0)) { o.el.classList.add('under'); o.line?.classList.add('under'); }
    };
    const point = (i) => {
      if (i === open) return; hide(); open = i; const { l, x, y } = dots[i]; svg.querySelector(`[data-i="${i}"]`).classList.add('on');
      tip.innerHTML = l.map((a) => `<b>${a.n}</b><small>${a.m}</small><dl><div><dt>Words right</dt><dd>${a.acc.toFixed(1)}%</dd></div><div><dt>1 minute of talk</dt><dd>${sec(a.s1)}</dd></div>${a.mem ? `<div><dt>Memory</dt><dd class="m-${a.mem[1]}">${a.mem[0]}</dd></div>` : ''}</dl>`).join('<br>');
      tip.hidden = false; place(x, y);
    };
    const near = (e) => { const r = svg.getBoundingClientRect(), d = dots.map((p) => Math.hypot(p.x - e.clientX + r.left, p.y - e.clientY + r.top)), i = d.indexOf(Math.min(...d)); if (d[i] < 34) point(i); else hide(); };
    svg.addEventListener('pointermove', near); svg.addEventListener('pointerdown', near); svg.addEventListener('pointerleave', (e) => e.pointerType === 'mouse' && hide());
    svg.addEventListener('focusin', (e) => { const g = e.target.closest('.pt'); if (g?.matches(':focus-visible')) point(+g.dataset.i); }); svg.addEventListener('focusout', hide);
    fit(box, draw); document.fonts.ready.then(() => box.clientWidth && draw()); // names are measured in the real font
  };

  // 2. Two areas on top of each other: a Hushpen model and one other app, for every recording length.
  D.waves = (el) => {
    let us = A.find((a) => a.us && a.quick), them = by(versus), long = 8, pts = [], at = -1;
    el.innerHTML = `<div class="vz-h"><div><span>Hushpen model</span>${seg('Hushpen model', A.filter((a) => a.us).map((a) => [a.n, a.n.replace('Hushpen ', '')]), us.n)}</div><div><span>Compared with</span>${seg('Compared with', [...A.filter((a) => !a.us).map((a) => [a.n, a.n]), ['all', 'All']], them.n)}</div></div>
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
        big.innerHTML = `<b>${O.filter((o) => o.t[n - 1] > us.t[n - 1]).length} of ${O.length}</b> behind<span>${us.n}, ${LEN[n - 1]} recording</span>`;
        return;
      }
      const k = Array.from({ length: n }, (_, i) => i).findLast((i) => us.t[i] != null && them.t[i] != null), r = them.t[k] / us.t[k], same = r > .95 && r < 1.1; // "faster" is rounded down, as on the home page
      big.innerHTML = `<b>${same ? 'Same speed' : (r > 1 ? Math.floor(r * 10) / 10 : Math.ceil(10 / r) / 10).toFixed(1) + 'x'}</b> ${same ? '' : r > 1 ? 'faster' : 'slower'}<span>${us.n} and ${them.n} with ${them.m}, ${LEN[k]} recording</span>`;
    };
    const show = (i) => {
      at = i; const c = svg.querySelector('.cross'); c.setAttribute('visibility', 'visible'); c.setAttribute('x1', pts[i]); c.setAttribute('x2', pts[i]);
      tip.innerHTML = `<b>${LEN[i]} recording</b><dl>${[us, ...(them ? [them] : A.filter((a) => !a.us))].sort((a, b) => (b.t[i] ?? Infinity) - (a.t[i] ?? Infinity) || 0).map((a) => `<div><dt class="k-${a.us ? 'us' : 'them'}"${a.us ? '' : ` style="--them:${color(a)}"`}>${a.n}</dt><dd>${a.t[i] == null ? 'Not finished' : sec(a.t[i])}</dd></div>`).join('')}</dl>`; tip.hidden = false;
      placeTip(tip, box, pts[i] + (pts[i] < box.clientWidth / 2 ? 1 : -1) * (tip.offsetWidth / 2 + 14), Math.max(210, tip.offsetHeight + (box.clientWidth < 620 ? 154 : 52)));
    };
    const hide = () => { at = -1; tip.hidden = true; svg.querySelector('.cross').setAttribute('visibility', 'hidden'); };
    const near = (e) => { const x = e.clientX - svg.getBoundingClientRect().left, d = pts.map((p) => Math.abs(p - x)); show(d.indexOf(Math.min(...d))); };
    box.addEventListener('pointermove', near); box.addEventListener('pointerdown', near); box.addEventListener('pointerleave', (e) => e.pointerType === 'mouse' && hide()); box.addEventListener('blur', hide);
    box.addEventListener('keydown', (e) => { const d = { ArrowRight: 1, ArrowLeft: -1 }[e.key]; if (d) { e.preventDefault(); show(Math.max(0, Math.min(pts.length - 1, at < 0 ? 0 : at + d))); } });
    onSeg(s1, (v) => { us = by(v); draw(); }); onSeg(s2, (v) => { them = by(v); draw(); }); onSeg(s3, (v) => { long = +v; draw(); }); fit(box, draw);
  };})();
