// Fills every benchmark number on the site from site/bench.json: charts, tables, sentences, llms.txt and the JSON-LD dataset.
//   node site/scripts/bench.mjs                  fill the pages again for the release that is set now
//   node site/scripts/bench.mjs <release>        switch to another release in bench.json, such as next
//   node site/scripts/bench.mjs --check          fail when a page does not match bench.json
//   node site/scripts/bench.mjs import <summary.json> <apps.json>   read new results of the test into bench.json
// A page marks a filled part with <!--b:name-->text<!--/b-->. The names are in SLOTS below. Ratios and who is ahead are always worked out here.
import { execFileSync } from 'node:child_process';
import { readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';

const site = new URL('../', import.meta.url), pub = new URL('public/', site), file = new URL('bench.json', site);
const LEN = [['005', '5 s'], ['015', '15 s'], ['030', '30 s'], ['060', '1 min'], ['120', '2 min'], ['300', '5 min'], ['600', '10 min'], ['1800', '30 min']];
const at = label => LEN.findIndex(l => l[1] === label), MIN1 = at('1 min'), MIN30 = at('30 min');

// Numbers as the site writes them.
export const num = s => s < 10 ? s.toFixed(2) : s.toFixed(1);
export const sec = s => num(s) + ' s';
export const down = ratio => (Math.floor(ratio * 10 + 1e-9) / 10).toFixed(1); // a ratio is never rounded up
const pct = v => v.toFixed(1), mem = mb => mb < 995 ? Math.round(mb / 10) * 10 + ' MB' : (mb / 1000).toFixed(1) + ' GB';
// Peak speech memory for one minute in one word: up to this many MB, and the color of the word in site.css.
export const MEMORY = [[150, 'X Low', 'low'], [300, 'Low', 'low'], [600, 'Medium', 'medium'], [1000, 'High', 'high'], [2000, 'X High', 'xhigh'], [Infinity, 'XX High', 'xxhigh']];
// On the Neural Engine macOS keeps the model outside the app, so the number we can read is too low to compare.
export const memory = p => p.peak === null && !p.neural ? ['', 'pending'] : p.neural || p.peak == null ? ['Not comparable', 'none'] : MEMORY.find(([top]) => p.peak <= top).slice(1);
const and = l => l.length < 2 ? l.join('') : l.slice(0, -1).join(', ') + ' and ' + l.at(-1);
const day = iso => new Date(iso + 'T12:00:00Z').toLocaleDateString('en-GB', { day: 'numeric', month: 'long', year: 'numeric', timeZone: 'UTC' });
const min = (l, f) => l.reduce((a, b) => f(b) < f(a) ? b : a), max = (l, f) => min(l, x => -f(x));

// Everything the pages need to know about one release, worked out from the numbers.
export function results(data, release = data.release) {
  const r = data.hushpen[release], base = r.over ? data.hushpen[r.over] : r, models = { ...base.models, ...r.models };
  const us = Object.entries(data.models).map(([id, real]) => ({ id, app: 'Hushpen', n: 'Hushpen ' + id, m: real, us: true, ...models[id],
    ...(r.over && { peak: r.speech?.[id] ?? null }) }));
  const them = data.others.map(o => ({ ...o, n: o.app, m: o.model }));
  const all = [...us, ...them], apps = [...new Set(all.map(p => p.app))];
  for (const app of apps) {
    // The main charts use one rule for every app: models with 90% of the words right or more, and of those
    // the ones that no other model of the same app beats on both speed and accuracy.
    const good = all.filter(p => p.app === app && p.ted >= 90).sort((a, b) => a.t[MIN1] - b.t[MIN1]); let best = 0;
    for (const p of good) if (p.ted > best) { best = p.ted; p.front = true; }
    if (good.length) { good[0].quick = true; max(good, p => p.ted).exact = true; }
  }
  const quick = all.filter(p => p.quick), lead = quick.find(p => p.us), others = quick.filter(p => !p.us);
  // How many times faster our quickest model is than another app: the smallest ratio over 5, 10 and 30 minutes.
  const ratio = p => Math.min(...['5 min', '10 min', '30 min'].map(l => p.t[at(l)] / lead.t[at(l)]));
  const wins = others.filter(p => p.t[MIN30] && down(ratio(p)) > 1).sort((a, b) => ratio(b) - ratio(a));
  return { release, over: r.over, timingBuild: r.timingBuild, memoryBuild: r.memoryBuild, newer: Object.keys(r.models), updated: r.updated, tested: data.tested, us, them, all, apps, quick, lead, others, ratio, wins, exact: all.filter(p => p.exact), of: id => us.find(p => p.id === id) };
}

const full = p => p.us ? p.n : p.app === 'Apple' ? `Apple ${p.m}` : p.app;
const withModel = p => p.us ? p.n : p.app === 'Apple' ? `Apple ${p.m}` : `${p.app} with ${p.m}`;

// The plain sentence about who is ahead of us on 30 minutes, and on words right.
function speedNote(R) {
  const t = p => p.t[MIN30], ahead = R.others.filter(p => t(p) && t(p) < t(R.lead)).sort((a, b) => t(a) - t(b)), [one, ...rest] = ahead;
  if (!one) { const next = min(R.others.filter(t), t); return `${R.lead.n} is the quickest on 30 minutes of talk: ${sec(t(R.lead))}. ${withModel(next)} takes ${sec(t(next))}.`; }
  return `To be fair, ${one.app} is the quickest on 30 minutes of talk: ${sec(t(one))} with ${one.m}. ` +
    (rest.length ? `${and(rest.map(full))} ${rest.length > 1 ? 'are' : 'is'} also quicker than our quickest model, ${R.lead.n}, which takes ${sec(t(R.lead))}.` : `Our quickest model, ${R.lead.n}, takes ${sec(t(R.lead))}.`);
}
function wordsNote(R, apps = R.apps) {
  const ours = max(R.us, p => p.ted), ahead = R.exact.filter(p => !p.us && apps.includes(p.app) && p.ted > ours.ted).sort((a, b) => b.ted - a.ted);
  if (!ahead.length) return `${ours.n} gets the most words right: ${pct(ours.ted)}%.`;
  return `${and(ahead.map(full))} ${ahead.length > 1 ? 'get' : 'gets'} more words right, up to ${pct(ahead[0].ted)}% with ${ahead[0].m}. Our best is ${pct(ours.ted)}%, with ${ours.n}.`;
}
// One line for each model that Hushpen shares with other apps.
function sameModel(R) {
  const t = p => p.t[MIN30];
  return R.us.filter(me => R.them.some(p => p.m === me.m && t(p))).map(me => {
    const m = me.m, same = R.them.filter(p => p.m === m && t(p)).sort((a, b) => t(a) - t(b)), say = l => and(l.map(p => `${p.app} (${sec(t(p))})`));
    const ahead = same.filter(p => t(p) < t(me)), behind = same.filter(p => t(p) >= t(me));
    return `<li>30 minutes with ${m}: ${me.n} takes ${sec(t(me))}.${ahead.length ? ` ${say(ahead)} ${ahead.length > 1 ? 'are' : 'is'} quicker.` : ''}${behind.length ? ` ${say(behind)} ${behind.length > 1 ? 'are' : 'is'} slower.` : ''}</li>`;
  }).join('');
}

const COLS = [['Words right, talks', 'ted'], ['Words right, books', 'book'], ['1 minute of talk', MIN1], ['30 minutes of talk', MIN30]];
const cell = (p, k) => typeof k === 'number' ? (p.t[k] == null ? 'Not finished' : sec(p.t[k])) : pct(p[k]);
function board(R) {
  const top = COLS.map(([, k]) => typeof k === 'number' ? Math.max(...R.all.map(p => p.t[k] ?? 0)) : 100);
  const rows = [...R.all].sort((a, b) => a.t[MIN1] - b.t[MIN1]).map(p => `<tr${p.us ? ' class="us"' : ' data-soft'}${p.front ? '' : ' data-more'}><th scope="row">${p.n}<small>${p.m}</small></th>` + COLS.map(([label, k], i) => {
    const v = typeof k === 'number' ? p.t[k] : p[k];
    return `<td data-c="${i}" data-l="${label}" data-v="${v == null ? '' : parseFloat(cell(p, k))}"><i><u style="width:${v == null ? 0 : +(v / top[i] * 100).toFixed(2)}%"></u></i><b>${cell(p, k)}</b></td>`;
  }).join('') + '</tr>');
  return `<thead>\n<tr><th scope="col">App and model</th>${COLS.map(([label], i) => `<th scope="col" data-c="${i}">${label}</th>`).join('')}</tr></thead><tbody>\n${rows.join('\n')}</tbody>`;
}
function plain(R, pairs, first = p => `${p.n}<small>${p.m}</small>`, showMemory = false) {
  const columns = showMemory ? [...COLS, ['Memory', 'speech']] : COLS;
  const display = (p, k) => k !== 'speech' ? cell(p, k) : p.neural || p.peak == null ? memory(p)[0] :
    `<span>${memory(p)[0]} <span class="speech-mb">${p.peak} MB</span></span>`;
  return `<thead><tr><th scope="col">App and model</th>${columns.map(([label]) => `<th scope="col">${label}</th>`).join('')}</tr></thead>\n        <tbody>\n${pairs.map(p => `          <tr${p.us ? ' class="us"' : ''}><th scope="row">${first(p)}</th>${columns.map(([label, k]) => `<td data-l="${label}">${display(p, k)}</td>`).join('')}</tr>`).join('\n')}\n        </tbody>`;
}
// One column for each app, with its most accurate model. The speakers are named under each accent.
function accents(R) {
  const cols = [...R.exact].sort((a, b) => (b.us ? 1 : 0) - (a.us ? 1 : 0) || b.ted - a.ted), me = cols[0];
  const SPEAKERS = { American: 'Brené Brown, Simon Sinek', Arabic: 'Rana el Kaliouby, Wael Ghonim', Australian: 'Peter Singer, Rachel Botsman', Brazilian: 'Eduardo Paes, Miguel Nicolelis', British: 'Jamie Oliver, Ken Robinson', Chinese: 'Eric X. Li, Yang Lan', Filipino: 'Maria Ressa', French: 'Esther Duflo, Matthieu Ricard', German: 'Ralph Langner, Stefan Sagmeister', Indian: 'Arunachalam Muruganantham, Sugata Mitra', Irish: 'Bono, Mary Robinson', Japanese: 'Shigeru Ban, Takaharu Tezuka', Korean: 'Hyeonseo Lee, Joseph Kim', Nigerian: 'Chimamanda Ngozi Adichie, Ngozi Okonjo-Iweala', Pakistani: 'Khalida Brohi, Ziauddin Yousafzai', Russian: 'Garry Kasparov', Scottish: 'Evelyn Glennie, Gordon Brown', 'South African': 'Neil Turok, Toby Shapshak', 'Spanish or Latin American': 'Luis von Ahn, Pia Mancini' };
  const rows = Object.keys(SPEAKERS).sort((a, b) => me.accent[a] - me.accent[b]).map(a => {
    const v = cols.map(p => Math.round(p.accent[a])), top = Math.max(...v);
    return `<tr><th scope="row">${a}<small>${SPEAKERS[a]}</small></th>${v.map(x => `<td data-v="${x}" class="${x === top ? 'top' : x < 80 ? 'low' : x < 90 ? 'mid' : ''}">${x}</td>`).join('')}</tr>`;
  });
  return `<table class="ht" data-heat style="--n:${cols.length}"><thead>\n<tr><th scope="col"><button type="button">Accent</button></th>${cols.map(p => `<th scope="col"${p.us ? ' class="us"' : ''}><button type="button"${p.us ? '' : ' data-soft'}>${p.n}<small>${p.m.replace('Large v3 ', '')}</small></button></th>`).join('')}</tr></thead><tbody>\n${rows.join('\n')}</tbody></table>`;
}

const PAGE_APPS = ['Hushpen', 'Handy', 'FluidVoice', 'Buzz']; // the apps of the offline page that are in this test
const SLOTS = {
  version: R => R.over ? 'Hushpen' : 'Hushpen ' + R.release,
  versions: R => R.timingBuild ? `We measured speed and accuracy in Hushpen ${R.over}, except for C Nano, which ran in build ${R.timingBuild}. We measured memory in build ${R.memoryBuild}. ` : R.over ? `${and(R.newer.map(id => 'Hushpen ' + id))} ran in ${R.release === 'next' ? 'a build of the next version' : 'version ' + R.release}. ` : '',
  updated: R => day(R.updated),
  tested: R => R.tested.label,
  pairs: R => R.all.length,
  appcount: R => R.apps.length - 1, // without Apple, whose engines are a part of macOS
  lead: R => R.lead.n,
  lead30tight: R => num(R.lead.t[MIN30]) + 's',
  lead30words: R => `${num(R.lead.t[MIN30])} seconds`,
  lead1: R => `${sec(R.lead.t[MIN1])} with ${R.lead.id}`,
  lead30with: R => `${sec(R.lead.t[MIN30])} with ${R.lead.id}`,
  s1: (R, id) => sec(R.of(id).t[MIN1]), s30: (R, id) => sec(R.of(id).t[MIN30]),
  t1: (R, id) => num(R.of(id).t[MIN1]) + 's', t30: (R, id) => num(R.of(id).t[MIN30]) + 's', // guide pages write 0.69s
  ted: (R, id) => pct(R.of(id).ted), book: (R, id) => pct(R.of(id).book), peak: (R, id) => R.of(id).peak == null ? '' : mem(R.of(id).peak),
  app1tight: (R, app) => num(R.quick.find(p => p.app === app).t[MIN1]) + 's',
  app1: (R, app) => sec(R.quick.find(p => p.app === app).t[MIN1]), app30: (R, app) => sec(R.quick.find(p => p.app === app).t[MIN30]),
  wins: R => R.wins.slice(0, 3).map(p => `\n<div class="stat"><b class="num">${down(R.ratio(p))}x</b><h3>faster than ${full(p)}</h3><p>${sec(R.lead.t[MIN30])} vs ${sec(p.t[MIN30])}${p.app === 'Apple' ? '' : ' with ' + p.m}</p></div>`).join(''),
  numbers: R => {
    const t = max(R.us, p => p.ted), b = max(R.us, p => p.book), first = R.them.every(p => p.book < b.book);
    return `\n<div class="stat"><b class="num">${pct(t.ted)}%</b><h3>of words right in talks</h3><p>With ${t.n}</p></div>\n<div class="stat"><b class="num">${pct(b.book)}%</b><h3>of words right in book recordings</h3><p>With ${b.n}${first ? ', the best score in the test' : ''}</p></div>\n<div class="stat"><b class="num">${sec(R.lead.t[MIN30])}</b><h3>for 30 minutes of talk</h3><p>With ${R.lead.n}</p></div>`;
  },
  memory: R => {
    const size = mb => mb < 1000 ? mb + ' MB' : mb / 1000 + ' GB', sealed = R.all.filter(p => p.neural), m = sealed.filter(p => p.app !== 'Apple'), models = [...new Set(m.map(p => p.m))];
    return `<li>Memory counts the speech model and recognition work at their peak for 1 minute of talk. ${MEMORY.slice(0, -1).map(([top, word]) => `${word} up to ${size(top)}`).join(', ')}, ${MEMORY.at(-1)[1]} above that.</li>` +
      (sealed.length ? `<li>Memory is not comparable for ${[...models.map(x => `${and(m.filter(p => p.m === x).map(p => p.app).sort())} with ${x}`), ...(sealed.length > m.length ? [`${m.length ? 'for ' : ''}the speech engines of macOS`] : [])].join(', and ')}. They use Apple's Neural Engine. macOS keeps the model outside the app there, so our number is too low.</li>` : '');
  },
  speednote: speedNote, wordsnote: R => wordsNote(R), samemodel: sameModel, board, accents,
  hidden: R => R.all.filter(p => !p.front).length,
  offline: R => plain(R, R.all.filter(p => PAGE_APPS.includes(p.app) && p.front).sort((a, b) => a.t[MIN1] - b.t[MIN1])),
  method: R => plain(R, [...R.all].sort((a, b) => b.ted - a.ted), p => `${p.app} ${p.us ? p.id : ''}<small>${p.m}</small>`.replace(' <', '<'), true),
  fastest: R => {
    const it = min(R.others.filter(p => PAGE_APPS.includes(p.app)), p => p.t[MIN30]), us = R.lead, won = [MIN1, MIN30].map(i => Math.sign(+num(us.t[i]) - +num(it.t[i])));
    const answer = won.every(x => x > 0) ? `${withModel(it)}.` : won.every(x => x < 0) ? `${us.n}.` : `${it.app} and Hushpen are almost level.`;
    return `${answer} In our test on an Apple M4 Pro Mac, 1 minute of speech took ${sec(it.t[MIN1])} with ${it.app} and ${sec(us.t[MIN1])} with ${us.n}. 30 minutes took ${sec(it.t[MIN30])} and ${sec(us.t[MIN30])}. VoiceInk and MacWhisper were not in this test. Other computers and app versions may give other numbers.`;
  },
  accurate: R => {
    const b = max(R.us, p => p.book), ahead = R.them.filter(p => PAGE_APPS.includes(p.app) && p.book > b.book);
    return `In our test on 36 clips of English talks: ${wordsNote(R, PAGE_APPS)} On 17 book recordings, ${ahead.length ? `${withModel(max(ahead, p => p.book))} is first with ${pct(max(ahead, p => p.book).book)}%, and ${b.n} gets` : `${b.n} is first with`} ${pct(b.book)}%. VoiceInk and MacWhisper were not in this test.`;
  },
  bestmodel: R => { const t = max(R.us, p => p.ted); return `${t.n} had the best score of our models on English talks, ${pct(t.ted)} of 100${t.id === 'C' ? ', and knows the same 14 languages as C Nano' : ''}.`; },
  goodfor: (R, id) => ({ 'P Mini': 'English only', 'C Nano': '14 languages in one model' })[id].replace(/^/, R.lead.id === id ? 'Our quickest model. ' : 'Very fast. '),
  short: R => {
    const q = min(R.all, p => p.t[MIN1]), level = R.all.filter(p => num(p.t[MIN1]) === num(q.t[MIN1])), t = max(R.us, p => p.ted), b = max(R.us, p => p.book), n = and(R.all.filter(p => pct(p.ted) === pct(max(R.all, x => x.ted).ted)).map(p => p.us ? p.n : p.app));
    return `${n} got the most words right in the talks, ${pct(max(R.all, p => p.ted).ted)} out of 100. The best Hushpen model there is ${t.n} with ${pct(t.ted)}. In the book recordings ${b.n} got ${pct(b.book)}. ${and(level.map(withModel))} ${level.length > 1 ? 'were' : 'was'} the quickest on 1 minute of audio, ${sec(q.t[MIN1])}.${level.includes(R.lead) ? '' : ` ${R.lead.n} is our quickest and took ${sec(R.lead.t[MIN1])}.`}`;
  },
};

const MARK = /<!--b:([a-z0-9]+)(?: ([^>]+?))?-->[\s\S]*?<!--\/b-->/g;
export function fill(html, R, name = '') {
  return html.replace(MARK, (_, key, arg) => {
    if (!SLOTS[key]) throw new Error(`${name}: no slot named ${key}`);
    return `<!--b:${key}${arg ? ' ' + arg : ''}-->${SLOTS[key](R, arg)}<!--/b-->`;
  });
}

// What the charts and the model helper read. Only the release that is set now goes to the public folder.
export function script(R) {
  const row = p => JSON.stringify({ n: p.n, app: p.app, m: p.m, us: p.us ? 1 : 0, t: p.t.map(v => v == null ? null : +v.toFixed(3)), acc: p.ted, mem: p.peak == null && !p.neural ? null : memory(p), ...(p.us && { id: p.id, ram: p.peak }), ...(p.front && { front: 1 }), ...(p.quick && { quick: 1 }) });
  return `// Written by site/scripts/bench.mjs from site/bench.json. Do not edit by hand.\n// t: seconds for each length in x. acc: words right in %. mem: the memory word and its color. front and quick: what the main charts show.\nwindow.BENCH = {\n  x: ${JSON.stringify(LEN.map(l => l[1]))},\n  versus: ${JSON.stringify(R.wins[0]?.n ?? 'all')},\n  apps: [\n    ${R.all.map(row).join(',\n    ')},\n  ],\n};\n`;
}
function llms(text, R) {
  const line = /^(- .+? \((?:shown as )?Hushpen ([^)]+)\), [^,]+), [^,]*, [\d.]+, [\d.]+ s, /gm;
  return text.replace(line, (_, label, id) => `${label}, ${R.of(id).peak == null ? '' : mem(R.of(id).peak) + ' memory'}, ${pct(R.of(id).ted)}, ${sec(R.of(id).t[MIN1])}, `);
}
function dataset(html, R) {
  return html.replace(/^\{"@type":"Dataset".*$/m, line => {
    const d = JSON.parse(line.replace(/,$/, ''));
    d.name = `Speech to text benchmark of ${R.apps.length - 1} apps and the speech engines of macOS on an Apple M4 Pro Mac`;
    d.description = `Accuracy and speed of ${and(R.apps.map(a => a === 'Apple' ? 'the Apple speech engines in macOS' : a))}, ${R.all.length} pairs of app and model. Accuracy is the number of words right out of 100 on 36 TED talk clips in 19 English accents and on 17 LibriSpeech book recordings. Speed is the time to turn recordings of 5 seconds to 30 minutes into text. The page also has results by accent and by language.`;
    d.dateModified = R.updated; d.temporalCoverage = `${R.tested.from}/${R.tested.to}`;
    return JSON.stringify(d) + (line.endsWith(',') ? ',' : '');
  });
}
export function render(R) {
  const out = { 'bench.js': script(R) }, read = f => readFileSync(new URL(f, pub), 'utf8');
  for (const f of readdirSync(pub).filter(f => f.endsWith('.html'))) { const html = read(f), full = fill(html, R, f); if (html.includes('<!--b:')) out[f] = f === 'benchmarks.html' ? dataset(full, R) : full; }
  out['llms.txt'] = llms(read('llms.txt'), R);
  return out;
}

function importRun(data, summary, apps) {
  const key = (a, m) => a.split("'")[0] + '|' + m, of = new Map(apps.tested.map(t => [key(t.app, t.model) + (t.version.startsWith('next') ? '|next' : ''), { peak: t.speech_memory_mb ?? null, ...(t.chip.startsWith('Neural Engine') && { neural: true }) }]));
  const next = {}, others = [];
  for (const e of summary) {
    const real = { 'Parakeet 110M': 'Parakeet TDT-CTC 110M', 'Cohere Nano 2.0': 'Cohere Transcribe 2 Nano' }[e.model] ?? e.model; // the names the site uses
    const p = { t: LEN.map(([k]) => e.speed_ms[k] ? +(e.speed_ms[k].middle / 1000).toFixed(4) : null), ted: e.ted.right_pct, book: e.libri.right_pct };
    const accent = Object.fromEntries(Object.entries(e.ted.by_accent).map(([a, v]) => [a, v.right_pct])), isNext = e.version.startsWith('next');
    if (e.app !== 'Hushpen') { others.push({ app: e.app, version: e.version, model: real, ...p, ...of.get(key(e.app, e.model)), accent }); continue; }
    const release = isNext ? Object.keys(data.hushpen).find(v => data.hushpen[v].timingBuild && e.version.includes(data.hushpen[v].timingBuild)) ?? 'next' : e.version;
    (next[release] ??= {})[e.model] = { ...p, ...of.get(key(e.app, e.model) + (isNext ? '|next' : '')), accent };
  }
  for (const [v, models] of Object.entries(next)) { data.hushpen[v] ??= { updated: data.tested.to, ...(v === 'next' && { over: data.release }), models: {} }; Object.assign(data.hushpen[v].models, models); }
  if (others.length) data.others = others;
  if (apps.next_speech_memory) {
    const rows = Object.entries(apps.next_speech_memory);
    const target = Object.values(data.hushpen).find(r => r.memoryBuild && rows.length && rows.every(([, row]) => row.revision.startsWith(r.memoryBuild))) ?? data.hushpen.next;
    if (rows.length && !target) throw new Error('No matching speech build in bench.json');
    if (target) target.speech = Object.fromEntries(rows.map(([id, row]) => [id, row.mb]));
  }
}
// One line for each pair of app and model, so a new result is a one-line change.
function save(data) {
  const { others, hushpen, ...rest } = data, j = JSON.stringify, rel = Object.entries(hushpen).map(([v, { models, ...r }]) => `  ${j(v)}: ${j(r).slice(0, -1)}, "models": {\n${Object.entries(models).map(([id, m]) => `   ${j(id)}: ${j(m)}`).join(',\n')}\n  }}`);
  writeFileSync(file, `{\n${Object.entries(rest).map(([k, v]) => ` ${j(k)}: ${j(v)},\n`).join('')} "hushpen": {\n${rel.join(',\n')}\n },\n "others": [\n${others.map(o => '  ' + j(o)).join(',\n')}\n ]\n}\n`);
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const data = JSON.parse(readFileSync(file, 'utf8')), [cmd, ...args] = process.argv.slice(2);
  if (cmd === 'import') { importRun(data, ...args.map(f => JSON.parse(readFileSync(f, 'utf8')))); save(data); }
  else if (cmd && cmd !== '--check') {
    if (!data.hushpen[cmd]) { console.error(`No release "${cmd}" in site/bench.json. It has: ${Object.keys(data.hushpen).join(', ')}`); process.exit(1); }
    data.release = cmd; save(data);
  }
  const files = render(results(data));
  if (cmd === '--check') {
    const old = Object.keys(files).filter(f => readFileSync(new URL(f, pub), 'utf8') !== files[f]);
    if (old.length) { console.error(`Run node site/scripts/bench.mjs, these do not match site/bench.json: ${old.join(', ')}`); process.exit(1); }
  } else {
    for (const [f, text] of Object.entries(files)) writeFileSync(new URL(f, pub), text);
    execFileSync(process.execPath, [fileURLToPath(new URL('verify_seo.mjs', import.meta.url)), '--write'], { stdio: 'inherit' });
  }
  console.log(`Benchmarks: release ${data.release}, ${Object.keys(files).length} files`);
}
