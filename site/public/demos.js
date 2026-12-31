// The small demos on the home page. site.js calls D.<name>(el, params, { ic, $, $$ }) for each [data-demo] box.
// Nothing plays by itself except the flow bar.
(() => {
  const D = window.DEMOS = {};
  const seg = (items, on = 0, label = '') => `<div class="seg" role="group"${label ? ` aria-label="${label}"` : ''}>${items.map((t, i) => `<button type="button" aria-pressed="${i === on}">${t}</button>`).join('')}</div>`;
  const wireSeg = (el, fn) => { const bs = [...el.querySelectorAll(':scope > button')]; bs.forEach((b, i) => b.addEventListener('click', () => { bs.forEach((x) => x.setAttribute('aria-pressed', x === b)); fn(i); })); };
  const key = (sym, name, side) => `<kbd class="key">${side ? `<i>${side}</i>` : ''}${sym ? `<small>${sym}</small>` : ''}<b>${name}</b></kbd>`;
  const flow = (el, state, scale) => window.FlowBar.create(el, { scale, seed: 3 }).set(state);
  const next = (label = 'Next example') => `<button type="button" class="next">${label}</button>`;
  D.flowbar = (el, p, { $ }) => {
    const O = [['listening', 'Listening'], ['transcribing', 'Transcribing'], ['cleaning', 'Cleaning up'], ['undo', 'Pasted, with Undo'], ['cancelled', 'Cancelled, with Recover'], ['error', 'Nothing heard']];
    el.innerHTML = `<div class="fbh" style="--s:2"><div data-fb></div></div>${next('Listening')}`;
    const fb = flow($('[data-fb]', el), 'listening', 2), b = $('.next', el); let i = 0;
    b.setAttribute('aria-label', 'Show the next flow bar state');
    b.addEventListener('click', () => { i = (i + 1) % O.length; fb.set(O[i][0]); b.textContent = O[i][1]; });
  };
  D.rules = (el, p, { $ }) => {
    const X = [['meet at 3, no wait, 4', 'Meet at 4.'], ['Send it today. Scratch that. Send it tomorrow.', 'Send it tomorrow.'], ['um send the the draft to Elena before lunch, no wait, after lunch', 'Send the draft to Elena after lunch.']];
    el.innerHTML = `<div class="ba"><small>Heard</small><p class="raw"></p></div><div class="ba out"><small>Pasted</small><p class="res"></p></div>${next()}`;
    let i = 2; const show = () => { $('.raw', el).textContent = X[i][0]; $('.res', el).textContent = X[i][1]; };
    $('.next', el).addEventListener('click', () => { i = (i + 1) % X.length; show(); }); show();
  };
  D.keys = (el, p, { $ }) => {
    const O = key('⌥', 'option'), C = [['Start and stop', O + key('⇥', 'tab')], ['Hold to dictate', key('⌥', 'option', 'right')], ['Command Mode', key('⌥', 'option', 'right') + key('⇧', 'shift', 'right')], ['Read aloud', key('⌃', 'control') + key('⌘', 'command') + key('', 'S')], ['Paste last', key('⌃', 'control') + key('⌘', 'command') + key('', 'V')]];
    el.innerHTML = `<div class="keys">${C[0][1]}</div>${next(C[0][0])}`; let i = 0; const b = $('.next', el);
    b.setAttribute('aria-label', 'Show the next shortcut');
    b.addEventListener('click', () => { i = (i + 1) % C.length; $('.keys', el).innerHTML = C[i][1]; b.textContent = C[i][0]; });
  };
  D.realtime = (el, p, { $ }) => {
    el.innerHTML = '<div class="rt"><small>Hushpen N, listening</small><p>Can we move the design review to Thursday afternoon? I will bring the new <span>numbers</span></p></div><dl class="rt-f"><div><dt>after you stop</dt><dd>0.30 s</dd></div><div><dt>of 100 words right</dt><dd>94.5</dd></div></dl>';
  };
  D.ai = (el, p, { $ }) => {
    const L = [['General', 'Hi team, the docs, the tests, and the numbers all look good. Can we ship Friday? Thanks.'], ['Message', 'Hi team, docs, tests, and numbers all look good. Ship Friday? Thanks'], ['Email', 'Hi team,\nThe docs, tests, and numbers all look good. Can we ship Friday?\nThanks'], ['Notes', 'All look good:\n- The docs\n- The tests\n- The numbers\nCan we ship Friday?']];
    el.innerHTML = `${seg(L.map((l) => l[0]), 0, 'Profile')}<div class="ba"><small>Heard</small><p>hi team the docs the tests and the numbers all look good can we ship friday thanks</p></div><div class="ba out pre"><small>Pasted</small><p class="res">${L[0][1]}</p></div>`;
    wireSeg($('.seg', el), (i) => { $('.res', el).textContent = L[i][1]; });
  };
  D.command = (el, p, { $ }) => {
    const A = 'thanks for the update, i will look at it soon', B = 'Thank you for the update. I will review it shortly.'; let on = false;
    el.innerHTML = `<div class="ba"><p class="sel"><mark>${A}</mark></p></div><p class="say">"Make this more formal"</p>${next('Say it')}`;
    $('.next', el).addEventListener('click', (e) => { on = !on; $('mark', el).textContent = on ? B : A; e.target.textContent = on ? 'Undo' : 'Say it'; });
  };
  D.packs = (el, p, { $$ }) => {
    el.innerHTML = `<div class="rows">${[['Your Dictionary', '3 words', true], ['Tech terms', '221 words', true], ['Names', 'Siobhan, heard as "shivon"', false]].slice(0, p.n || 2).map(([a, b, on]) => `<div class="row"><span><b>${a}</b><small>${b}</small></span><button type="button" class="sw" role="switch" aria-checked="${on}" aria-label="${a}"></button></div>`).join('')}</div>`;
    $$('.sw', el).forEach((s) => s.addEventListener('click', () => s.setAttribute('aria-checked', s.getAttribute('aria-checked') !== 'true')));
  };
  D.files = (el, p, { ic, $ }) => {
    el.innerHTML = `<div class="drop">${ic('file-audio')}<span>Drop audio files here</span></div><div class="rows"><div class="row"><span><b>Interview.wav</b><small>Waiting</small></span>${next('Transcribe')}</div></div>`;
    $('.next', el).addEventListener('click', (e) => { const done = e.target.textContent === 'Transcribe'; $('small', el).textContent = done ? 'Done. Export as TXT, SRT, VTT or JSON.' : 'Waiting'; e.target.textContent = done ? 'Reset' : 'Transcribe'; });
  };
  D.mix = (el, p, { $, ic }) => {
    // Real clips, spoken by Hushpen's own Kokoro voice worker (_build/voices.zsh): one for each step of the slider.
    const V = window.VOICES, play = ic('play'), pause = '<svg class="ic" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><rect x="14" y="3" width="5" height="18" rx="1"/><rect x="5" y="3" width="5" height="18" rx="1"/></svg>';
    el.innerHTML = `<div class="vo"><button type="button" class="vo-b">${play}${pause}</button><div class="vo-w"><span></span><span></span><input type="range" min="0" max="1000" value="0" aria-label="Position in the sample"></div><time></time></div>
      <p class="vo-t">"This is Hushpen reading your text aloud. Move the slider to blend the two voices."</p>
      <p class="mix-n" aria-live="polite"></p><input type="range" class="rng" min="0" max="100" step="10" value="30" aria-label="How much of Adam the voice has"><p class="mix-l"><span>Heart</span><span>Adam</span></p>`;
    const r = $('.rng', el), b = $('.vo-b', el), w = $('.vo-w', el), pos = $('input', w), a = new Audio(); let at = 0, raf = 0;
    a.preload = 'none';
    const len = () => V[r.value].d, show = () => { w.style.setProperty('--p', at * 100 + '%'); pos.value = at * 1000; pos.setAttribute('aria-valuetext', `${(at * len()).toFixed(1)} of ${len().toFixed(1)} seconds`); $('time', el).textContent = `0:0${Math.floor(at * len())} / 0:0${Math.round(len())}`; };
    const state = () => { const on = !a.paused; b.setAttribute('aria-label', on ? 'Pause the sample' : 'Play the sample'); el.dataset.playing = on; };
    const run = () => { if (!el.isConnected) return a.pause(); if (a.paused) return; at = Math.min(1, a.currentTime / len()); show(); raf = requestAnimationFrame(run); };
    const start = () => { a.currentTime = at >= 1 ? 0 : at * len(); return a.play().catch(state); };
    const load = () => {
      const on = !a.paused, n = +r.value; cancelAnimationFrame(raf); a.src = `audio/heart_adam_${n}.mp3`;
      $('.mix-n', el).textContent = n === 0 ? 'Heart' : n === 100 ? 'Adam' : `Heart with ${n}% Adam`; r.style.setProperty('--v', n / 100);
      w.querySelectorAll('span').forEach((s) => { s.innerHTML = V[n].p.map((h) => `<i style="height:${Math.max(6, h * 100)}%"></i>`).join(''); }); show(); if (on) start();
    };
    b.addEventListener('click', () => { if (a.paused) start(); else a.pause(); });
    pos.addEventListener('input', () => { at = pos.value / 1000; if (a.readyState) a.currentTime = at * len(); show(); });
    a.addEventListener('play', () => { state(); cancelAnimationFrame(raf); run(); }); a.addEventListener('pause', state); a.addEventListener('ended', () => { at = 0; show(); state(); });
    r.addEventListener('input', load); load(); state();
  };
  D.route = (el, p, { ic, $, $$ }) => {
    el.innerHTML = `<div class="rows">${[['monitor', 'Office computer', 'Answers first'], ['server', 'Office server', 'Next in line'], ['cpu', 'This computer', 'The fallback']].map(([i, a, b]) => `<div class="row"><span>${ic(i)}<b>${a}</b></span><small>${b}</small></div>`).join('')}</div>${next('Turn the office computer off')}`;
    let out = false; const s = $$('.row small', el);
    $('.next', el).addEventListener('click', (e) => { out = !out; $$('.row', el)[0].classList.toggle('off', out); s[0].textContent = out ? 'Off' : 'Answers first'; s[1].textContent = out ? 'Answers now' : 'Next in line'; e.target.textContent = out ? 'Turn it back on' : 'Turn the office computer off'; });
  };
  // Which device does the work: the first one in the list that answers. This computer is always the last one.
  D.devices = (el, p, { ic, $, $$ }) => {
    const L = [['monitor', 'Office computer', 'Paired with a QR code'], ['server', 'Home server', 'Over SSH or Tailscale']], on = [true, true];
    el.innerHTML = `<svg class="dv-l" aria-hidden="true">${[0, 1, 2].map(() => '<g><path class="t"/><path class="r"/><circle r="5"/></g>').join('')}</svg>
      <div class="dv-me"><span>${ic('monitor')}</span><h3>Your Mac</h3><p>You talk here, and the text lands here.</p><p class="dv-s" aria-live="polite"></p></div>
      <ol class="dv-d">${L.map(([i, n, t], k) => `<li><span>${ic(i)}</span><p><b>${n}</b><small>${t}</small></p><em></em><button type="button" class="sw" role="switch" aria-checked="true" aria-label="${n} is available" data-k="${k}"></button></li>`).join('')}<li><span>${ic('cpu')}</span><p><b>Your Mac itself</b><small>Works even with Wi-Fi off</small></p><em></em></li></ol>`;
    const svg = $('svg', el), me = $('.dv-me', el), li = $$('.dv-d li', el), g = $$('g', svg);
    const show = () => {
      const now = on.indexOf(true) < 0 ? 2 : on.indexOf(true);
      li.forEach((x, i) => { x.classList.toggle('on', i === now); x.classList.toggle('off', on[i] === false); $('em', x).textContent = i === now ? 'Does the work' : on[i] === false ? 'Not available' : i === 2 ? 'The fallback' : 'Next in line'; g[i].classList.toggle('on', i === now); });
      $('.dv-s', el).innerHTML = `Speech to text runs on <b>${now === 2 ? 'your Mac itself' : 'your ' + L[now][1].toLowerCase()}</b>.`;
    };
    const draw = () => {
      const o = el.getBoundingClientRect(), m = me.getBoundingClientRect(), down = li[0].getBoundingClientRect().top >= m.bottom;
      if (!o.width) return; svg.setAttribute('viewBox', `0 0 ${o.width} ${o.height}`);
      li.forEach((x, i) => {
        const r = x.getBoundingClientRect(), X = r.left - o.left, Y = r.top - o.top + r.height / 2; let d;
        if (down) { const a = m.left - o.left + 20, b = m.bottom - o.top; d = `M${a} ${b}V${Y - 12}Q${a} ${Y} ${a + 12} ${Y}H${X}`; }
        else { const a = m.right - o.left, b = m.top - o.top + m.height / 2, c = (a + X) / 2; d = `M${a} ${b}C${c} ${b} ${c} ${Y} ${X} ${Y}`; }
        $$('path', g[i]).forEach((q) => q.setAttribute('d', d)); $('circle', g[i]).style.offsetPath = `path("${d}")`;
      });
    };
    $$('.sw', el).forEach((b) => b.addEventListener('click', () => { const k = +b.dataset.k; on[k] = !on[k]; b.setAttribute('aria-checked', on[k]); show(); }));
    new ResizeObserver(draw).observe(el); show();
  };
  D.homograph = (el, p, { $ }) => {
    const L = [['I <mark>read</mark> it last night.', 'read', 'red'], ['I <mark>read</mark> every night.', 'read', 'reed'], ['We <mark>live</mark> by the sea.', 'live', 'give'], ['The band plays <mark>live</mark> tonight.', 'live', 'five'], ['The <mark>bass</mark> line is too loud.', 'bass', 'face'], ['He caught a <mark>bass</mark> at the lake.', 'bass', 'mass'], ['Take a <mark>bow</mark> after the show.', 'bow', 'now'], ['Tie a <mark>bow</mark> on the box.', 'bow', 'go'], ['The old pipes are <mark>lead</mark>.', 'lead', 'red'], ['You <mark>lead</mark> the team today.', 'lead', 'reed']];
    const words = ['read', 'live', 'bass', 'bow', 'lead'];
    el.innerHTML = `${seg(words, 0, 'Word')}<div class="hg"></div>`;
    const show = (w) => { $('.hg', el).innerHTML = L.filter((l) => l[1] === words[w]).map((l) => `<div><p>${l[0]}</p><span>"${l[1]}" rhymes with <b>${l[2]}</b></span></div>`).join(''); };
    wireSeg($('.seg', el), show); show(0);
  };
  D.bench = (el, p, { $ }) => {
    const x = ['5 s', '15 s', '30 s', '1 min', '2 min', '5 min', '10 min', '30 min'];
    const S = [['Hushpen C Nano', 'Cohere Transcribe 2 Nano', 1, [.1, .22, .41, .69, 1.35, 3.09, 6.21, 18.33]], ['Hushpen N', 'Nemotron Unified', 1, [.07, .16, .33, .8, 1.62, 3.84, 7.8, 23.05]], ['Hushpen P', 'Parakeet v3', 1, [.06, .14, .26, .57, 1.17, 2.89, 5.65, 16.99]], ['MacWhisper', 'Whisper Turbo', 0, [1.26, 1.73, 2.96, 4.95, 8.22, 17.37, 32.8, 95.49]], ['VoiceInk', 'Whisper Turbo', 0, [1.62, 1.76, 2.25, 4.34, 8.16, 22.34, 32.22, 94.17]], ['Buzz', 'Whisper Turbo', 0, [13.3, 13.1, 14.16, 15.36, 17.37, 22.43, 31.93, 69.03]], ['FluidVoice', 'Parakeet v3', 0, [.09, .12, .21, .37, .66, 1.53, 2.82, 8.46]], ['Handy', 'Parakeet Unified English', 0, [.06, .12, .23, .5, 1.15, 4.28, 13.86, null]]];
    el.innerHTML = `<div class="bench-h"><div><h3>Transcription time by app and model</h3><p>For recordings from 5 seconds to 30 minutes. <span class="coral">Lower is better.</span></p></div>${seg(x, 7, 'Length of the recording')}</div><div class="bench">${S.map((s) => `<div class="bar${s[2] ? ' us' : ''}"><span>${s[0]}<small>${s[1]}</small></span><i><u></u></i><b></b></div>`).join('')}</div>${window.PLACES}<p class="note">Tested on a MacBook Pro with M4 Pro. Every app ran its models on the Mac. These are three of the Hushpen models. <a href="/benchmarks#board">See all of them</a>.</p>`;
    const rows = [...el.querySelectorAll('.bench .bar')], list = $('.bench', el), still = matchMedia('(prefers-reduced-motion: reduce)').matches;
    // All apps in one list, the quickest first. A row glides to its new place when the length changes.
    const sort = (i) => {
      const from = rows.map((r) => r.offsetTop), v = (k) => S[k][3][i] ?? Infinity;
      list.append(...rows.map((r, k) => k).sort((a, b) => v(a) - v(b)).map((k) => rows[k]));
      if (!still) rows.forEach((r, k) => { const d = from[k] - r.offsetTop; if (d) r.animate([{ transform: `translateY(${d}px)` }, { transform: 'none' }], { duration: 600, easing: 'cubic-bezier(.22, .8, .24, 1)' }); });
    };
    const show = (i) => { sort(i); const max = window.SCALE(S.map((s) => s[3][i])), place = window.PLACE(S.map((s) => ({ v: s[3][i], us: s[2] }))); rows.forEach((r, k) => { const v = S[k][3][i]; r.dataset.p = place[k]; r.querySelector('u').style.width = (v == null ? 0 : Math.min(100, Math.max(.6, v / max * 100))) + '%'; r.classList.toggle('cut', v > max); r.querySelector('b').textContent = v == null ? 'No result' : (v < 1 ? v.toFixed(2) : v.toFixed(1)) + ' s'; }); };
    wireSeg($('.seg', el), show); show(7);
  };
})();
