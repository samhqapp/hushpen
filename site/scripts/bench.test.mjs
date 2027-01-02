import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { down, memory, render, results } from './bench.mjs';

const data = JSON.parse(readFileSync(new URL('../bench.json', import.meta.url), 'utf8'));
const releases = Object.keys(data.hushpen);

test('the pages show the numbers of bench.json', () => {
  const files = render(results(data));
  for (const [file, text] of Object.entries(files)) {
    assert.equal(readFileSync(new URL('../public/' + file, import.meta.url), 'utf8'), text, `${file}: run node site/scripts/bench.mjs`);
  }
});

test('a ratio is never rounded up', () => {
  assert.equal(down(1.99), '1.9');
  assert.equal(down(2), '2.0');
  assert.equal(down(0.99), '0.9');
});

test('the memory word follows the peak, and apps on the Neural Engine are not compared', () => {
  const word = peak => memory({ peak })[0];
  for (const [top, here, above] of [[150, 'X Low', 'Low'], [300, 'Low', 'Medium'], [600, 'Medium', 'High'], [1000, 'High', 'X High'], [2000, 'X High', 'XX High']]) {
    assert.equal(word(top), here);
    assert.equal(word(top + 1), above);
  }
  assert.equal(memory({ peak: 96, neural: true })[0], 'Not comparable');
  assert.equal(memory({})[0], 'Not comparable');
  assert.deepEqual(memory({ peak: null }), ['', 'pending']);
  const gray = results(data).all.filter(p => memory(p)[1] === 'none').map(p => `${p.app}, ${p.m}`).sort();
  assert.deepEqual(gray, ['Apple, DictationTranscriber', 'Apple, SpeechTranscriber', 'FluidVoice, Parakeet v3', 'OpenSuperWhisper, Parakeet v3', 'TypeWhisper, Parakeet v3']);
});

test('the release page identifies the builds that produced its measurements', () => {
  const page = render(results(data, '2.9.0'))['benchmarks-method.html'];
  assert.match(page, /speed and accuracy in Hushpen 2\.8\.0, except for C Nano, which ran in build 34273141/);
  assert.match(page, /memory in build 2280bc5e/);
});

test('a preview never borrows speech memory from its base release', () => {
  const draft = structuredClone(data);
  draft.hushpen.next = { over: '2.8.0', models: {}, speech: { TinyASR: 150 } };
  const result = results(draft, 'next');
  assert.equal(result.of('TinyASR').peak, 150);
  assert.equal(result.of('P').peak, null);
  const files = render(result);
  assert.match(files['benchmarks-method.html'], /X Low <span class="speech-mb">150 MB<\/span>/);
  assert.match(files['benchmarks-method.html'], /<td data-l="Memory"><\/td>/);
  assert.ok(!files['benchmarks.html'].includes('class="speech-mb"'));
  assert.match(files['llms.txt'], /Hushpen TinyASR\), 33 MB, 150 MB memory,/);
  assert.match(files['llms.txt'], /Hushpen P\), 416 MB, ,/);
  assert.match(files['bench.js'], /"n":"Hushpen P".*"mem":null,"id":"P","ram":null/);
});

test('every memory word is readable on the white card', () => {
  const css = readFileSync(new URL('../public/site.css', import.meta.url), 'utf8');
  for (const name of ['low', 'medium', 'high', 'xhigh', 'xxhigh', 'none']) {
    const hex = css.match(new RegExp(`\\.vz-tip \\.m-${name} \\{ color: #([0-9a-f]{6})`))[1];
    const [r, g, b] = [0, 2, 4].map(i => parseInt(hex.slice(i, i + 2), 16) / 255).map(c => c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4);
    assert.ok(1.05 / (0.2126 * r + 0.7152 * g + 0.0722 * b + 0.05) >= 4.5, `${name}: contrast is under 4.5 to 1`);
  }
});

test('every release fills every page, and its charts follow one rule for all apps', () => {
  for (const release of releases) {
    const R = results(data, release), files = render(R);
    for (const [file, text] of Object.entries(files)) assert.doesNotMatch(text, /-->(?:undefined|NaN)|NaN s\b/, `${release}, ${file}`);
    for (const app of R.apps) {
      const own = R.all.filter(p => p.app === app), good = own.filter(p => p.ted >= 90);
      assert.equal(own.filter(p => p.quick).length, 1, `${release}, ${app}: one quickest model`);
      for (const p of own.filter(p => p.front)) assert.ok(!good.some(o => o.t[3] < p.t[3] && o.ted >= p.ted), `${release}, ${p.n} ${p.m}: another model of the app beats it`);
    }
    for (const p of R.wins) for (const i of [5, 6, 7]) assert.ok(p.t[i] / R.lead.t[i] >= +down(R.ratio(p)), `${release}, ${p.n}: the ratio holds from 5 to 30 minutes`);
  }
});

test('only the release that is set goes to the public folder', () => {
  const text = readFileSync(new URL('../public/bench.js', import.meta.url), 'utf8');
  const other = releases.filter(r => r !== data.release).flatMap(r => results(data, r).us).filter(p => !results(data).us.some(o => o.id === p.id && o.t[3] === p.t[3]));
  for (const p of other) assert.ok(!text.includes(JSON.stringify(p.t.map(v => +v.toFixed(3)))), `${p.n} of another release is in bench.js`);
});
