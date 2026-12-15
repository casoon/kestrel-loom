// Prüft die Verknüpfungslogik (`createLinkHub`, `linkTime`, `linkRange`) ohne Browser:
//   ./build-wasm.sh && node --test js/kestrel-loom.link.test.mjs
import assert from 'node:assert/strict';
import test from 'node:test';

import { createLinkHub, linkRange, linkTime } from './kestrel-loom.js';

/** Ein Mitglied mit Protokoll, das sich wie ein Chart verhält: das Fenster gehört ihm. */
function member(timeframe, range, window) {
  const log = { crosshair: [], ranges: [] };
  const m = {
    range,
    window,
    log,
    timeframe: () => timeframe,
    getRange: () => m.window,
    setCrosshair: (time) => log.crosshair.push(time),
    setRange: (r) => {
      m.window = r;
      log.ranges.push(r);
    },
  };
  return m;
}

test('a time becomes the middle of its bar', () => {
  assert.equal(linkTime(1000, '15m'), 1450);
  assert.equal(linkTime(1000n, '4h'), 1000 + 7200);
});

test('a window shifts by half the difference of the bar durations', () => {
  assert.deepEqual(linkRange([1000, 2000], '15m', '15m'), [1000, 2000]);
  // 15m -> 4h: die Bar-Mitte liegt auf dem 4h-Chart 1h52m30s früher als auf dem 15m-Chart.
  assert.deepEqual(linkRange([0, 3600], '15m', '4h'), [-6750, -3150]);
  assert.deepEqual(linkRange([-6750, -3150], '4h', '15m'), [0, 3600]);
});

test('the crosshair reaches the others of the group and nobody else', () => {
  const hub = createLinkHub();
  const [a, b, c] = [member('15m'), member('4h'), member('1h')];
  hub.join('x', a);
  hub.join('x', b);
  hub.join('y', c);
  hub.crosshair(a, 1000);
  assert.deepEqual(b.log.crosshair, [1450]);
  assert.deepEqual(a.log.crosshair, []);
  assert.deepEqual(c.log.crosshair, []);
  hub.crosshair(b, null);
  assert.deepEqual(a.log.crosshair, [null]);
});

test('a range moves the others with range: true, without an echo', () => {
  const hub = createLinkHub();
  const a = member('15m', true, [0, 100]);
  const b = member('4h', true, [0, 100]);
  const plain = member('1h', false, [5, 6]);
  hub.join('x', a);
  hub.join('x', b);
  hub.join('x', plain);
  a.window = [1000, 5000];
  assert.equal(hub.range(a), true);
  assert.deepEqual(b.log.ranges.at(-1), linkRange([1000, 5000], '15m', '4h'));
  assert.deepEqual(plain.log.ranges, []);
  // b hat sein Fenster von a bekommen: das ist keine eigene Änderung.
  assert.equal(hub.range(b), false);
  assert.equal(a.log.ranges.length, 0);
  // Ohne Änderung nichts zu melden.
  assert.equal(hub.range(a), false);
  // Eine Änderung bei b geht an a zurück.
  b.window = [-6000, -2000];
  assert.equal(hub.range(b), true);
  assert.deepEqual(a.window, linkRange([-6000, -2000], '4h', '15m'));
});

test('a window that is already there is not set again', () => {
  const hub = createLinkHub();
  const a = member('1h', true, [0, 10]);
  const b = member('1h', true, [0, 10]);
  hub.join('x', a);
  hub.join('x', b);
  b.log.ranges.length = 0; // das Übernehmen beim Beitritt zählt nicht
  a.window = [0, 10];
  a.lastRange = null;
  assert.equal(hub.range(a), true);
  assert.deepEqual(b.log.ranges, [], 'gleiches Fenster: kein Setzen, kein Zeichnen');
});

test('a newcomer takes over the window of the group', () => {
  const hub = createLinkHub();
  const a = member('1h', true, [100, 900]);
  hub.join('x', a);
  const b = member('1h', true, [0, 10]);
  hub.join('x', b);
  assert.deepEqual(b.window, [100, 900]);
  assert.equal(hub.range(b), false, 'das übernommene Fenster ist keine Änderung');
});

test('leaving clears the line on the others and stops the traffic', () => {
  const hub = createLinkHub();
  const a = member('1h', true, [0, 10]);
  const b = member('1h', true, [0, 10]);
  hub.join('x', a);
  hub.join('x', b);
  hub.leave(b);
  assert.deepEqual(a.log.crosshair, [null]);
  b.window = [50, 60];
  assert.equal(hub.range(b), false);
  hub.crosshair(a, 5);
  assert.deepEqual(b.log.crosshair, []);
  // Wechsel der Gruppe löst die alte.
  hub.join('y', a);
  hub.join('x', b);
  hub.crosshair(a, 5);
  assert.deepEqual(b.log.crosshair, []);
});
