import assert from 'node:assert/strict';
import { readFileSync, readdirSync } from 'node:fs';
import { test } from 'node:test';

const root = new URL('../public/', import.meta.url);
const read = file => readFileSync(new URL(file, root), 'utf8');
const files = readdirSync(root, { recursive: true });
const pages = files.filter(file => file.endsWith('.html'));
const markup = file => read(file).replace(/<!--[\s\S]*?-->|<script\b[^>]*>[\s\S]*?<\/script>/gi, '');

test('page copy, metadata and structured answers follow the same editorial rules', () => {
  const scripts = files.filter(name => /^[^/]+\.js$/.test(name));
  for (const file of [...pages, 'llms.txt', ...scripts]) {
    const source = read(file);
    const script = file.endsWith('.js');
    const copy = script ? source.replace(/^\s*\/\/.*$/gm, '') : source;
    assert.ok((copy.match(/\bfree\b/gi) ?? []).length <= (script ? 0 : 1),
      `${file}: use "free" at most once, including social cards and JSON-LD`);
    assert.doesNotMatch(source, /[\u2014\u2018\u2019\u201c\u201d]|&(?:mdash|[lr][sd]quo);/i,
      `${file}: use straight quotes and remove em dashes`);
    assert.doesNotMatch(source, /(?:written|generated|created|co-authored) by (?:an? )?(?:AI\b|ChatGPT|Claude|Codex)/i,
      `${file}: remove generated attribution`);
  }
});

test('every page has a keyboard bypass and native summary controls', () => {
  for (const file of pages) {
    const html = markup(file);
    assert.match(html, /<body>\s*<a [^>]*href="#content">Skip to content<\/a>/, file);
    assert.equal(html.match(/<main\b/g)?.length, 1, file);
    assert.match(html, /<(?:main|h1)\b[^>]*id="content"[^>]*tabindex="-1"/, file);
    for (const [, first] of html.matchAll(/<details\b[^>]*>\s*<([^>]+)>/g)) {
      assert.match(first, /^summary\b/, file);
      assert.doesNotMatch(first, /tabindex="-1"|aria-hidden="true"/, file);
    }
  }
});

test('images reserve space and only hero images request high priority', () => {
  const heroes = new Map([
    ['index.html', 'assets/film-poster.webp'],
    ['press/index.html', '/press/hushpen-feature-1200x630.jpg'],
  ]);
  for (const file of [...pages, ...files.filter(name => /^[^/]+\.js$/.test(name))]) {
    const source = file.endsWith('.html') ? markup(file) : read(file);
    const images = source.match(/<img\b[^>]*>/gi) ?? [];
    const high = images.filter(tag => tag.includes('fetchpriority="high"'));
    assert.equal(high.length, Number(heroes.has(file)), file);
    for (const tag of images) {
      for (const attribute of ['width', 'height']) {
        assert.match(tag, new RegExp(' ' + attribute + '="[1-9][0-9]*"'), file + ' needs ' + attribute + ' on ' + tag);
      }
      assert.match(tag, / alt="/, file);
      if (tag.includes('/shots/') || tag.includes('/press/ip')) assert.match(tag, / loading="lazy"/, file);
    }
    if (!heroes.has(file)) continue;
    const src = heroes.get(file);
    assert.ok(high[0].includes('src="' + src + '"'), file);
    assert.doesNotMatch(high[0], /loading="lazy"/, file);
    assert.ok(source.match(/<link\b[^>]*>/g).some(tag =>
      tag.includes('rel="preload"') && tag.includes('as="image"') && tag.includes('href="' + src + '"')), file);
  }
});

test('every page hides the native scroll bar and draws the floating one', () => {
  const css = read('site.css');
  assert.match(css, /html \{[^}]*scrollbar-width: none/, 'site.css: hide the native page scroll bar on html');
  assert.match(css, /\.sbar i \{/, 'site.css: style the .sbar knob that kit.js draws');
  for (const file of files.filter(name => name.endsWith('.css'))) {
    assert.doesNotMatch(read(file), /scrollbar-gutter/, `${file}: the page scroll bar takes no room, remove scrollbar-gutter`);
  }
  for (const file of pages) {
    const html = read(file);
    assert.match(html, /<link rel="stylesheet" href="\/?site\.css">/, `${file}: load site.css, which holds the shared look and hides the native scroll bar`);
    assert.match(html, /<script src="\/?kit\.js" defer><\/script>/, `${file}: load kit.js, which draws the scroll bar`);
  }
});

function luminance(hex) {
  const [r, g, b] = hex.match(/../g).map(pair => parseInt(pair, 16) / 255)
    .map(value => value <= 0.04045 ? value / 12.92 : ((value + 0.055) / 1.055) ** 2.4);
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

test('secondary text and link colors meet 4.5:1 on cards, the page and the trays', () => {
  const css = read('site.css');
  const last = token => [...css.matchAll(new RegExp('--' + token + ': #([0-9a-f]{6})', 'gi'))].at(-1)[1];
  for (const token of ['ink-2', 'ink-3', 'co-ink']) {
    for (const bg of ['ffffff', last('paper'), last('soft')]) {
      const ratio = (luminance(bg) + 0.05) / (luminance(last(token)) + 0.05);
      assert.ok(ratio >= 4.5, `--${token} on #${bg} has contrast ${ratio.toFixed(2)}:1`);
    }
  }
});
