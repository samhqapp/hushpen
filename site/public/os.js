// ?os=mac|linux-x64|linux-arm64|windows forces a download target for testing.
(() => {
  const { size, fallback, subscribe } = window.HushpenReleases;
  const mac = { kind: 'macos-dmg', name: 'Mac', sub: 'Apple silicon', icon: '#i-apple', req: ['macOS 13 or later'], toast: 'Open it from Downloads, then drag Hushpen to Applications.' };
  const linux = arch => ({ kind: `linux-${arch}-appimage`, name: 'Linux', sub: `AppImage · ${arch}`, icon: '#i-tux', req: [`Linux ${arch}`, 'X11 desktop'], arch, toast: 'Make it executable, then double-click it.' });
  const systems = { mac, 'linux-x64': linux('x64'), 'linux-arm64': linux('arm64'), windows: { kind: 'windows-setup', name: 'Windows', sub: 'x64 · Per-user setup', icon: '#i-windows', req: ['Windows x64'], toast: 'Open the setup file from Downloads.' }, other: { name: 'your computer', sub: 'Mac, Linux and Windows', icon: '#i-dl', req: [] } };
  const aliases = { mac: 'mac', macos: 'mac', linux: 'linux-x64', 'linux-x64': 'linux-x64', 'linux-arm64': 'linux-arm64', windows: 'windows', other: 'other' };
  const ua = navigator.userAgent, uad = navigator.userAgentData, platform = uad?.platform || navigator.platform || '';
  const forced = aliases[(new URLSearchParams(location.search).get('os') || '').toLowerCase()];
  const guess = () => {
    if (/Android|iPhone|iPad|CrOS/.test(ua) || /Android|Chrome OS/.test(platform)) return 'other';
    if (/Win/i.test(platform) || /Windows/.test(ua)) return 'windows';
    if (/Mac/i.test(platform) || /Macintosh/.test(ua)) return navigator.maxTouchPoints > 1 ? 'other' : 'mac';
    if (/Linux|X11/.test(platform + ua)) return /aarch64|\barm/i.test(ua) ? 'linux-arm64' : 'linux-x64';
    return 'other';
  };
  let current = forced || guess(), releases = null;
  const apply = () => {
    const system = systems[current], release = current === 'windows' ? releases?.windows : releases?.stable;
    const asset = release?.assets[system.kind];
    document.documentElement.dataset.os = current;
    document.querySelectorAll('[data-dl]').forEach(el => {
      el.href = asset?.url || fallback(current === 'windows' || current === 'other');
      el.querySelector('use:not([data-keep])')?.setAttribute('href', system.icon);
      const title = el.querySelector('[data-dl-t]'), sub = el.querySelector('[data-dl-s]');
      if (title) title.textContent = system.kind ? `Download for ${system.name}` : 'Download';
      else el.setAttribute('aria-label', `Download Hushpen for ${system.name}`);
      if (sub) sub.textContent = system.sub;
    });
    document.querySelectorAll('[data-dl-meta]').forEach(el => {
      // Keep the focused Other downloads link mounted during release updates.
      const last = el.lastElementChild;
      while (el.firstElementChild !== last) el.firstElementChild.remove();
      const labels = [asset ? release.tag : 'Latest version', asset ? size(asset.size) : '', ...system.req].filter(Boolean);
      if (asset && release.prerelease) labels.splice(1, 0, 'Preview');
      labels.forEach(label => { const li = document.createElement('li'); li.textContent = label; el.insertBefore(li, last); });
    });
    // The home page and Benchmarks: the line under the button, and the name in the last heading
    document.querySelectorAll('[data-dl-sys]').forEach(el => { el.textContent = (current === 'mac' ? [system.sub, ...system.req] : system.req).join(' · ') || system.sub; });
    document.querySelectorAll('[data-dl-name]').forEach(el => { el.textContent = system.name; });
    const arch = system.arch || 'x64';
    document.querySelectorAll('[data-linux-download]').forEach(download => { download.href = releases?.stable.assets[`linux-${arch}-appimage`]?.url || fallback(); });
    const toast = document.querySelector('.dtoast');
    if (toast) {
      toast.querySelector('b').textContent = `Downloading Hushpen${asset ? ' ' + release.version : ''}`;
      toast.querySelector('span').textContent = [asset && size(asset.size), system.toast].filter(Boolean).join('. ');
    }
  };
  apply();
  subscribe(value => { releases = value; apply(); });
  if (!forced && current.startsWith('linux') && uad?.getHighEntropyValues) {
    uad.getHighEntropyValues(['architecture', 'bitness']).then(value => {
      if (value.architecture) { current = value.architecture === 'arm' ? 'linux-arm64' : 'linux-x64'; apply(); }
    }).catch(() => {});
  }
})();

// Copy buttons (install commands): every page with a download button loads this file
(() => {
  const SVG = '<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linejoin="round" aria-hidden="true"><rect x="5.5" y="5.5" width="8" height="8" rx="2"/><path d="M10.5 5.5V4a1.5 1.5 0 0 0-1.5-1.5H4A1.5 1.5 0 0 0 2.5 4v5A1.5 1.5 0 0 0 4 10.5h1.5"/></svg><svg class="ok" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M3.5 8.5 6.5 11.5 12.5 4.5"/></svg>';
  const live = Object.assign(document.createElement('span'), { role: 'status' });
  live.setAttribute('aria-live', 'polite');
  live.style.cssText = 'position:absolute;width:1px;height:1px;overflow:hidden;clip:rect(0 0 0 0);white-space:nowrap';
  document.body.append(live);
  document.querySelectorAll('[data-copy]').forEach(b => {
    if (b.matches('.brew')) b.setAttribute('aria-label', `Copy ${b.firstElementChild.textContent} ${b.dataset.copy}`);
    const ic = b.querySelector('.k-copy') || b; // the Homebrew line copies on a click anywhere, its icon sits inside
    if (!b.matches('.cmd')) ic.innerHTML = SVG; // .cmd (home page) brings its own two icons
    b.addEventListener('click', async () => {
      try {
        await navigator.clipboard.writeText(b.dataset.copy);
        ic.classList.add('done'); live.textContent = 'Copied';
      } catch {
        live.textContent = 'Copy failed. Select and copy the command manually.';
      }
      setTimeout(() => { ic.classList.remove('done'); live.textContent = ''; }, 1500);
    });
  });

  // Native summaries handle Enter and Space. Escape also works from a link
  // or copy button inside an expanded disclosure.
  document.addEventListener('keydown', event => {
    if (event.key !== 'Escape' || event.defaultPrevented) return;
    const details = event.target.closest('details[open]');
    if (!details) return;
    details.open = false;
    details.querySelector('summary').focus();
  });

  // Both scrolling lists contain duplicate items for the animation loop.
  // Pausing exposes one complete, wrapping list, including on a phone.
  document.querySelectorAll('[data-langs], .qt-mq').forEach(row => {
    const button = document.createElement('button');
    button.type = 'button';
    button.className = 'motion-toggle';
    const subject = row.hasAttribute('data-langs') ? 'languages' : 'benchmark results';
    const update = () => {
      button.textContent = row.classList.contains('paused') ? 'Resume' : 'Pause';
      button.setAttribute('aria-label', button.textContent + ' scrolling ' + subject);
    };
    button.addEventListener('click', () => { row.classList.toggle('paused'); update(); });
    update();
    row.before(button);
  });
})();
