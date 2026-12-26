import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { runInNewContext } from 'node:vm';

const script = readFileSync(new URL('../public/film.js', import.meta.url), 'utf8');

// Exercise the film's event handlers without downloading the video. wait(ms) moves the script's own clock.
function film({ reduce = false, saveData = false, touch = false } = {}) {
  const element = children => {
    const classes = new Set();
    return Object.assign(new EventTarget(), {
      querySelector: selector => children[selector],
      setAttribute(name, value) { this[name] = value; },
      classList: { toggle: (name, on) => { classes[on ? 'add' : 'delete'](name); }, add: name => classes.add(name), contains: name => classes.has(name) },
      style: { setProperty() {} },
      matches: () => false,
    });
  };
  const label = {}, play = element(), sound = element({ span: label }), volume = element();
  volume.value = '50';
  const video = Object.assign(element(), {
    muted: true, paused: true, preload: 'none',
    async play() { this.paused = this.ended = false; this.dispatchEvent(new Event('play')); },
    pause() { this.paused = true; this.dispatchEvent(new Event('pause')); },
  });
  const pill = element({ button: sound, input: volume });
  const box = element({ video, '.film-play': play, '.film-s': pill });
  const document = Object.assign(element(), { readyState: 'complete', querySelectorAll: () => [box] });
  const timers = new Map();
  let now = 0, id = 0;
  const wait = ms => {
    now += ms;
    for (const [key, { at, fn }] of [...timers]) if (at <= now) { timers.delete(key); fn(); }
  };
  const context = {
    document, navigator: { connection: { saveData } }, performance,
    matchMedia: query => ({ matches: query.includes('reduced-motion') ? reduce : touch }),
    IntersectionObserver: class {
      constructor(fn) { this.observe = el => { el.visible = value => fn([{ isIntersecting: value }]); }; }
    },
    requestAnimationFrame() {}, cancelAnimationFrame() {},
    setTimeout: (fn, ms) => { timers.set(++id, { at: now + ms, fn }); return id; },
    clearTimeout: key => timers.delete(key),
  };
  context.window = context;
  runInNewContext(script, context);
  video.visible(true);
  video.dispatchEvent(new Event('canplaythrough'));
  const click = el => el.dispatchEvent(new Event('click'));
  return { document, play, sound, volume, video, pill, label, wait, click };
}

test('autoplay stays muted during unrelated navigation, at half volume once the sound is on', () => {
  const { video, play, document, click } = film();
  assert.equal(video.paused, false);
  assert.equal(video.volume, 0.5);
  document.dispatchEvent(new Event('keydown'));
  document.dispatchEvent(new Event('click'));
  assert.equal(video.muted, true);
  click(play);
  assert.equal(video.muted, false);
  assert.equal(video.paused, false);
});

test('a manual pause stays across visibility changes, and an ended film plays again', () => {
  const { video, play, click } = film();
  click(play);
  assert.equal(play['aria-label'], 'Pause film');
  click(play);
  video.visible(false);
  video.visible(true);
  assert.equal(video.paused, true);
  assert.equal(play['aria-label'], 'Play film');
  click(play);
  video.ended = video.paused = true;
  video.dispatchEvent(new Event('ended'));
  assert.equal(play['aria-label'], 'Replay film');
  click(play);
  assert.equal(video.paused, false);
});

test('the label shows for 1.6 seconds, and a click on the sound button opens the slider', () => {
  const { video, sound, pill, label, wait, click } = film();
  const has = name => pill.classList.contains(name);
  assert.ok(has('small') && !has('open'));
  pill.dispatchEvent(Object.assign(new Event('pointerenter'), { pointerType: 'mouse' }));
  assert.ok(!has('small'));
  assert.equal(label.textContent, 'Click for sound');
  wait(1599);
  assert.ok(!has('small'));
  wait(1);
  assert.ok(has('small'));
  click(sound);
  assert.ok(has('open') && has('loud'));
  wait(3000);
  assert.ok(!has('open') && !video.muted);
  click(sound); // the sound is on and the slider is away: bring the slider back, keep the sound
  assert.ok(has('open') && !video.muted);
  click(sound);
  assert.ok(!has('open') && video.muted);
});

test('touch screens get the sound button without a slider', () => {
  const { video, sound, pill, click } = film({ touch: true });
  assert.equal(video.volume, 1); // the phone file has its own low sound
  click(sound);
  assert.equal(video.muted, false);
  assert.ok(!pill.classList.contains('open'));
  click(sound);
  assert.equal(video.muted, true);
});

test('reduced motion and data saver wait for explicit playback', () => {
  for (const preference of [{ reduce: true }, { saveData: true }]) {
    const { video, sound, volume, click } = film(preference);
    assert.equal(video.preload, 'none');
    assert.equal(video.paused, true);
    click(sound);
    assert.equal(video.paused, false);
    assert.equal(video.muted, false);
    assert.equal(sound['aria-label'], 'Mute');
    volume.value = '0';
    volume.dispatchEvent(new Event('input'));
    assert.equal(video.muted, true);
    assert.equal(volume['aria-valuetext'], '0%, muted');
  }
});
