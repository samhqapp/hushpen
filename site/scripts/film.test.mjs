import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { runInNewContext } from 'node:vm';

const script = readFileSync(new URL('../public/film.js', import.meta.url), 'utf8');

// Exercise the film's event handlers without downloading the video.
function film({ reduce = false, saveData = false } = {}) {
  const element = children => Object.assign(new EventTarget(), {
    querySelector: selector => children[selector],
    setAttribute(name, value) { this[name] = value; },
    classList: { toggle() {}, add() {}, contains: () => false },
    style: { setProperty() {} },
  });
  const play = element({ span: {} }), sound = element({ span: {} }), volume = element();
  volume.value = '25';
  const video = Object.assign(element(), {
    muted: true, paused: true, preload: 'none',
    async play() { this.paused = this.ended = false; this.dispatchEvent(new Event('play')); },
    pause() { this.paused = true; this.dispatchEvent(new Event('pause')); },
  });
  const box = element({ video, '.film-play': play, '.film-s': element({ button: sound, input: volume }) });
  const document = element({ '[data-film]': box });
  document.readyState = 'complete';
  runInNewContext(script, {
    document, navigator: { connection: { saveData } }, performance,
    matchMedia: query => ({ matches: reduce && query.includes('reduced-motion') }),
    IntersectionObserver: class {
      constructor(fn) { this.observe = el => { el.visible = value => fn([{ isIntersecting: value }]); }; }
    },
    requestAnimationFrame() {}, cancelAnimationFrame() {},
  });
  video.visible(true);
  video.dispatchEvent(new Event('canplaythrough'));
  return { document, play, sound, volume, video };
}

test('autoplay stays muted during unrelated navigation and respects a manual pause', () => {
  const { video, play, document } = film();
  assert.equal(play['aria-label'], 'Pause film');
  document.dispatchEvent(new Event('keydown'));
  document.dispatchEvent(new Event('click'));
  assert.equal(video.muted, true);
  play.dispatchEvent(new Event('click'));
  video.visible(false);
  video.visible(true);
  assert.equal(video.paused, true);
  assert.equal(play['aria-label'], 'Play film');
  play.dispatchEvent(new Event('click'));
  video.ended = video.paused = true;
  video.dispatchEvent(new Event('ended'));
  assert.equal(play['aria-label'], 'Replay film');
  play.dispatchEvent(new Event('click'));
  assert.equal(video.paused, false);
});

test('reduced motion and data saver wait for explicit playback', () => {
  for (const preference of [{ reduce: true }, { saveData: true }]) {
    const { video, sound, volume } = film(preference);
    assert.equal(video.preload, 'none');
    assert.equal(video.paused, true);
    sound.dispatchEvent(new Event('click'));
    assert.equal(video.paused, false);
    assert.equal(video.muted, false);
    assert.equal(sound['aria-label'], 'Mute');
    volume.value = '0';
    volume.dispatchEvent(new Event('input'));
    assert.equal(video.muted, true);
    assert.equal(volume['aria-valuetext'], '0%, muted');
  }
});
