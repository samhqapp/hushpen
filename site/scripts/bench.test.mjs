import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { down, render, results } from './bench.mjs';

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
