// Checks SEO/AEO files in site/public. `--write` first rebuilds JSON-LD from the pages.
//   node site/scripts/verify_seo.mjs [--write]
import { existsSync, readFileSync, readdirSync, statSync, writeFileSync } from 'node:fs';
import { dirname, join, posix } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = join(dirname(fileURLToPath(import.meta.url)), '../public');
const ORIGIN = 'https://hushpen.samhq.app';
const version = readFileSync(join(root, '../../Cargo.toml'), 'utf8').match(/^version = "([^"]+)"/m)[1];
const pages = readdirSync(root).filter(f => f.endsWith('.html') && f !== '404.html');
// The production router redirects /press/ to the shared kit. Still validate the local preview.
const pressKit = 'https://samhq.app/press/?app=hushpen';
const templates = [...pages, 'press/index.html'];
const read = file => readFileSync(join(root, file), 'utf8');
const urlPath = file => '/' + file.replace(/(^|\/)index\.html$/, '$1').replace(/\.html$/, '');
const LD = /<script type="application\/ld\+json">([\s\S]*?)<\/script>/g;
const CRUMB_NAMES = { about: 'About', privacy: 'Privacy', support: 'Support', terms: 'Terms of use', 'press/index': 'Press kit' };

const bare = html => html.replace(/<!--[\s\S]*?-->|<(script|style|svg)\b[\s\S]*?<\/\1>/g, '');
const text = html => html.replace(/<[^>]+>/g, '')
  .replace(/&(amp|lt|gt|quot|#39);/g, (_, e) => ({ amp: '&', lt: '<', gt: '>', quot: '"', '#39': "'" })[e])
  .replace(/\s+/g, ' ').trim();
const faqs = html => [...bare(html).matchAll(/<details class="(?:faq"|fold" data-faq)[^>]*>\s*<summary>([\s\S]*?)<\/summary>([\s\S]*?)<\/details>/g)]
  .map(([, q, a]) => ({ '@type': 'Question', name: text(q), acceptedAnswer: { '@type': 'Answer', text: text(a) } }));
const titleOf = html => text(html.match(/<title>([^<]+)<\/title>/)?.[1] ?? '');
const descriptionOf = html => text(html.match(/<meta name="description" content="([^"]+)"/)?.[1] ?? '');
const graphOf = data => data['@graph'] ?? [(({ '@context': _, ...node }) => node)(data)];

const appBase = graphOf(JSON.parse([...read('index.html').matchAll(LD)][0][1])).find(n => n['@type'] === 'SoftwareApplication');
const releases = 'https://github.com/samhqapp/hushpen/releases';
const installers = ['macos-arm64.dmg', 'windows-x64-setup.exe', 'linux-x64.AppImage', 'linux-arm64.AppImage', 'android.apk'];
const app = {
  ...appBase, softwareVersion: version,
  installUrl: releases + '/latest',
  downloadUrl: installers.map(name => `${releases}/download/v${version}/Hushpen-${version}-${name}`),
};

if (process.argv.includes('--write')) {
  const today = new Date().toISOString().slice(0, 10);
  let sitemap = read('sitemap.xml');
  for (const file of templates) {
    const html = read(file);
    const nodes = graphOf(JSON.parse([...html.matchAll(LD)][0][1]));
    const before = JSON.stringify(nodes);
    const questions = faqs(html);
    const graph = questions.length ? nodes : nodes.filter(n => n['@type'] !== 'FAQPage');
    const put = (type, node) => {
      const i = graph.findIndex(n => n['@type'] === type);
      if (i < 0) graph.push(node); else graph[i] = { ...graph[i], ...node };
    };
    put('SoftwareApplication', app);
    const page = graph.find(n => n['@id'] === ORIGIN + urlPath(file) + '#page');
    page.name = titleOf(html);
    page.description = descriptionOf(html);
    const key = file.replace(/\.html$/, '');
    if (CRUMB_NAMES[key]) {
      put('BreadcrumbList', { '@type': 'BreadcrumbList', itemListElement: ['Hushpen', CRUMB_NAMES[key]].map((name, i) => (
        { '@type': 'ListItem', position: i + 1, name, item: ORIGIN + (i ? urlPath(file) : '/') })) });
    }
    if (questions.length) put('FAQPage', { '@type': 'FAQPage', mainEntity: questions });
    if (JSON.stringify(graph) !== before) {
      page.dateModified = today;
      const prefix = `<loc>${page.url}</loc><lastmod>`;
      sitemap = sitemap.replace(/<loc>[^<]+<\/loc><lastmod>[\d-]+/g,
        entry => entry.startsWith(prefix) ? prefix + today : entry);
    }
    const json = `{"@context":"https://schema.org","@graph":[\n${graph.map(n => JSON.stringify(n)).join(',\n')}\n]}`;
    writeFileSync(join(root, file), html.replace(LD, () => `<script type="application/ld+json">\n${json.replace(/</g, '\\u003c')}\n</script>`));
  }
  writeFileSync(join(root, 'sitemap.xml'), sitemap);
}

const errors = [];
const check = (ok, message) => { if (!ok) errors.push(message); };
const seen = { title: new Map(), description: new Map(), canonical: new Map() };
const linked = new Set();
let internalLinks = 0, faqPages = 0, questions = 0;
const modified = new Map();
const VOID = new Set('area base br col embed hr img input link meta source track wbr'.split(' '));

const target = (from, href) => {
  const [path, hash] = href.split('#');
  let file = path ? posix.join('/', path.startsWith('/') ? '' : posix.dirname(from), path.split('?')[0]).slice(1) : from;
  if (file === '' || file.endsWith('/')) file += 'index.html';
  if (!existsSync(join(root, file)) || statSync(join(root, file)).isDirectory()) file += '.html';
  return { file, hash, exists: existsSync(join(root, file)) };
};

for (const file of [...templates, '404.html']) {
  const html = read(file);
  const clean = bare(html);

  const open = [];
  for (const [, close, tag, selfClosed] of clean.matchAll(/<(\/?)([a-z][a-z0-9-]*)\b(?:"[^"]*"|'[^']*'|[^>"'])*?(\/?)>/gi)) {
    const name = tag.toLowerCase();
    if (VOID.has(name) || selfClosed) continue;
    if (!close) open.push(name);
    else if (open.pop() !== name) { check(false, `${file}: unbalanced </${name}>`); break; }
  }

  for (const [tag] of clean.matchAll(/<img\b[^>]*>/g)) check(/\salt="/.test(tag), `${file}: img without alt: ${tag}`);
  for (const [, raw] of clean.matchAll(/\s(?:href|src)="([^"]*)"/g)) {
    const href = raw.startsWith(ORIGIN + '/') ? raw.slice(ORIGIN.length) : raw;
    if (/^([a-z]+:|\/\/|\/api\/)/i.test(href) || href === '#') continue;
    internalLinks++;
    const t = target(file, href);
    check(t.file !== 'press/index.html' || file === t.file, `${file}: link to ${pressKit} directly`);
    check(t.exists, `${file}: broken link ${href}`);
    if (t.exists && t.hash) check(read(t.file).includes(`id="${t.hash}"`), `${file}: missing anchor ${href}`);
    if (pages.includes(file) && t.file !== file) linked.add(t.file);
  }
  if (file === '404.html') continue;
  check((clean.match(/<h1\b/g) ?? []).length === 1, `${file}: needs exactly one h1`);

  const meta = name => html.match(new RegExp(`<meta (?:name|property)="${name}" content="([^"]+)"`))?.[1];
  const values = {
    title: html.match(/<title>([^<]+)<\/title>/)?.[1],
    description: meta('description'),
    canonical: html.match(/<link rel="canonical" href="([^"]+)"/)?.[1],
  };
  for (const [kind, value] of Object.entries(values)) {
    check(value, `${file}: no ${kind}`);
    check(!seen[kind].has(value), `${file}: same ${kind} as ${seen[kind].get(value)}`);
    seen[kind].set(value, file);
  }
  check(text(values.title ?? '').length <= 65, `${file}: title over 65 characters`);
  const length = text(values.description ?? '').length;
  check(length >= 70 && length <= 180, `${file}: description has ${length} characters, want 70 to 180`);
  check((clean.match(/<link\b[^>]*\srel="canonical"/gi) ?? []).length === 1, `${file}: needs exactly one canonical`);
  check(values.canonical === ORIGIN + urlPath(file), `${file}: wrong canonical`);
  check(meta('og:url') === values.canonical, `${file}: og:url differs from canonical`);
  for (const name of ['og:title', 'og:description', 'og:url', 'og:image', 'og:image:alt', 'twitter:card', 'twitter:title', 'twitter:description', 'twitter:image', 'twitter:image:alt']) {
    check(meta(name), `${file}: no ${name}`);
  }
  for (const card of ['og', 'twitter']) {
    const image = meta(card + ':image') ?? '';
    check(image.startsWith(ORIGIN + '/') && target(file, image.slice(ORIGIN.length)).exists,
      `${file}: missing ${card} image ${image}`);
  }

  const nodes = [];
  for (const [, json] of html.matchAll(LD)) {
    try {
      const data = JSON.parse(json);
      check(data['@context'] === 'https://schema.org', `${file}: wrong @context`);
      nodes.push(...graphOf(data));
    } catch (error) { check(false, `${file}: bad JSON-LD: ${error.message}`); }
  }
  const node = type => nodes.find(n => n['@type'] === type);
  check(nodes.every(n => n['@type']), `${file}: node without @type`);
  const page = nodes.find(n => n['@id'] === values.canonical + '#page');
  check(page && page.url === values.canonical, `${file}: JSON-LD page URL and @id must match the canonical`);
  check(page?.name === titleOf(html) && page?.description === descriptionOf(html),
    `${file}: JSON-LD page name or description differs from the title or meta description (run with --write)`);
  if (file === 'benchmarks.html') {
    const d = node('Dataset');
    check(d?.name && d.description?.length >= 50 && d.creator?.name && d.variableMeasured?.length && d.url === values.canonical,
      `${file}: Dataset needs a name, a description of 50 characters or more, a creator, variableMeasured and the page URL`);
  }
  const a = node('SoftwareApplication');
  check(a?.offers?.price === '0' && a.softwareVersion === version && a.installUrl === app.installUrl &&
    JSON.stringify(a.downloadUrl) === JSON.stringify(app.downloadUrl) && a.screenshot?.length,
    `${file}: SoftwareApplication missing or stale (run with --write)`);
  for (const image of [a?.image, ...[a?.screenshot].flat()]) {
    check(image?.startsWith(ORIGIN + '/') && target(file, image.slice(ORIGIN.length)).exists,
      `${file}: missing SoftwareApplication image ${image}`);
  }
  modified.set(ORIGIN + urlPath(file), nodes.map(n => n.dateModified).filter(Boolean).sort().at(-1));
  if (file !== 'index.html') {
    const crumbs = node('BreadcrumbList')?.itemListElement ?? [];
    check(crumbs.length > 1, `${file}: no BreadcrumbList`);
    check(crumbs.every((c, i) => c.position === i + 1 && c.name && c.item) && crumbs.at(-1)?.item === ORIGIN + urlPath(file),
      `${file}: BreadcrumbList must be numbered and end at this page`);
  }
  const want = faqs(html);
  if (want.length) faqPages++;
  questions += want.length;
  const faqNodes = nodes.filter(n => n['@type'] === 'FAQPage');
  check(faqNodes.length === (want.length ? 1 : 0) && JSON.stringify(faqNodes[0]?.mainEntity ?? []) === JSON.stringify(want),
    `${file}: FAQPage differs from visible Q&A (run with --write)`);
}

for (const file of readdirSync(root, { recursive: true })) {
  if (!/\.(html|js|css|txt|md|xml|sh|ps1)$/.test(file)) continue;
  const term = read(file).match(/telemetry|indiecrumb|share\s+anonymous|cloudflare|railway/i)?.[0];
  check(!term, `${file}: remove "${term}" from the public site`);
}

// Home, the comparison page and each alternative page must agree on where an app runs.
const cells = (html, row, label) => {
  const tr = [...bare(html).matchAll(/<tr\b[\s\S]*?<\/tr>/g)].find(([r]) => text(r.match(/<th\b[\s\S]*?<\/th>/)?.[0] ?? '') === row)?.[0] ?? '';
  return text(tr.match(new RegExp(`<td\\b[^>]*data-l="${label}"[^>]*>([\\s\\S]*?)</td>`))?.[1] ?? '');
};
const home = read('index.html');
const offline = read('offline-dictation-apps.html');
const agree = (name, claims) => {
  claims['index.html'] = [...['Windows', 'Linux'].filter(row => cells(home, row, name) !== 'No'), cells(home, 'Phones', name)].join(' ');
  for (const system of ['Windows', 'Linux', 'Android']) {
    const says = Object.entries(claims).map(([page, claim]) => `${page} ${claim.includes(system) ? 'yes' : 'no'}`);
    check(new Set(says.map(s => s.split(' ')[1])).size === 1, `${name} on ${system}: pages disagree (${says.join(', ')})`);
  }
};
for (const [name, slug] of [['Wispr Flow', 'wispr-flow'], ['Superwhisper', 'superwhisper'], ['MacWhisper', 'macwhisper'], ['Aqua Voice', 'aqua-voice'], ['Willow', 'willow-voice']]) {
  const file = `${slug}-alternative.html`;
  agree(name, { 'dictation-apps.html': cells(read('dictation-apps.html'), name, 'Platforms'), [file]: cells(read(file), 'Platforms', name) });
}
for (const name of ['MacWhisper', 'VoiceInk', 'FluidVoice', 'Handy']) {
  agree(name, { 'offline-dictation-apps.html': cells(offline, name, 'Platforms') });
}

// Every figure the offline apps page quotes must be the one on the Benchmarks board.
const figures = (html, id) => new Map([...bare(html.slice(html.indexOf(`id="${id}"`)).split('</table>')[0]).matchAll(/<tr\b[\s\S]*?<\/tr>/g)]
  .map(([row]) => [text(row.match(/<th\b[\s\S]*?<\/th>/)?.[0] ?? ''), String([...row.matchAll(/<td\b[^>]*>([\s\S]*?)<\/td>/g)].map(m => parseFloat(text(m[1]))))]));
const board = figures(read('benchmarks.html'), 'board');
const quoted = figures(offline, 'measured');
check(quoted.size > 1, 'offline-dictation-apps.html: no measured table');
for (const [row, values] of quoted) {
  if (row !== 'App and model') check(values === board.get(row), `offline-dictation-apps.html: "${row}" has ${values}, the Benchmarks board has ${board.get(row)}`);
}

const robots = read('robots.txt');
check(/^User-agent: \*$/m.test(robots) && !/^Disallow: \/$/m.test(robots), 'robots.txt blocks crawlers');
check(robots.includes(`Sitemap: ${ORIGIN}/sitemap.xml`), 'robots.txt: no sitemap line');

const locs = [...read('sitemap.xml').matchAll(/<loc>([^<]+)<\/loc>/g)].map(m => m[1]);
check(new Set(locs).size === locs.length, 'sitemap.xml: duplicate URL');
for (const file of pages) check(locs.includes(ORIGIN + urlPath(file)), `sitemap.xml: missing ${file}`);
for (const loc of locs) check(pages.some(f => ORIGIN + urlPath(f) === loc), `sitemap.xml: no page for ${loc}`);
for (const file of pages) check(file === 'index.html' || linked.has(file), `${file}: orphan, no other page links to it`);
const tomorrow = new Date(Date.now() + 864e5).toISOString().slice(0, 10); // the author's day can be ahead of UTC
for (const [, entry] of read('sitemap.xml').matchAll(/<url>([\s\S]*?)<\/url>/g)) {
  const loc = entry.match(/<loc>([^<]+)/)?.[1];
  const date = entry.match(/<lastmod>([^<]+)/)?.[1] ?? '';
  check(/^\d{4}-\d\d-\d\d$/.test(date) && !Number.isNaN(Date.parse(date)) && date <= tomorrow, `sitemap.xml: bad or future lastmod for ${loc}`);
  check(!modified.get(loc) || date >= modified.get(loc), `sitemap.xml: lastmod for ${loc} is older than its dateModified`);
}

const llms = read('llms.txt');
// The shared router builds llms.txt from llms.md and serves /patchnotes itself.
check(existsSync(join(root, 'llms.md')) && read('llms.md') === llms, 'llms.md: link the deploy input to llms.txt');
check(llms.startsWith('# Hushpen\n\n> '), 'llms.txt: needs a title and summary');
check(llms.includes(`(${pressKit})`) && !llms.includes(ORIGIN + '/press/'), 'llms.txt: link directly to the shared press kit');
check(llms.includes(`(${ORIGIN}/patchnotes)`), 'llms.txt: missing patch notes');
for (const file of pages) check(llms.includes(`(${ORIGIN}${urlPath(file)})`), `llms.txt: missing ${file}`);
for (const [, url] of llms.matchAll(/(https:\/\/hushpen\.samhq\.app[^\s)`]*)/g)) {
  if (url === ORIGIN + '/patchnotes') continue;
  const t = target('index.html', url.slice(ORIGIN.length) || '/');
  check(t.exists && (!t.hash || read(t.file).includes(`id="${t.hash}"`)), `llms.txt: broken ${url}`);
}

if (errors.length) { console.error(errors.join('\n')); process.exit(1); }
console.log(`PASS: ${templates.length} pages, ${locs.length} sitemap URLs, ${faqPages} FAQ pages, ${questions} answers, ${internalLinks} internal links including 404, version ${version}`);
