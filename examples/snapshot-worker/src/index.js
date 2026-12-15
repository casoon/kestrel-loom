// Cloudflare-Worker-Beispiel: Chart-Bild als SVG, ohne Browser und ohne Canvas.
//
//   GET  /?width=800&height=450   ein Beispiel-Chart
//   POST /?width=800&height=450   Body: Chart-Beschreibung als JSON (docs/guides/snapshots.md)
//
// Voraussetzung: `./build-wasm.sh` im Wurzelverzeichnis des Repos; das Paket liegt dann
// unter ../../pkg. Wrangler lädt `.wasm`-Importe als `WebAssembly.Module`.

import wasm from '../../../pkg/kestrel_loom_wasm_bg.wasm';
import { snapshot } from '../../../js/kestrel-loom.js';

/** Kerzen für das Beispiel: eine deterministische Zickzack-Reihe. */
function demoCandles(count = 120) {
  const candles = [];
  let price = 100;
  for (let i = 0; i < count; i++) {
    const open = price;
    const close = open + Math.sin(i / 6) * 1.5 + Math.cos(i / 2.3) * 0.6;
    candles.push({
      time: 1_700_000_000 + i * 3600,
      o: open,
      h: Math.max(open, close) + 0.8,
      l: Math.min(open, close) - 0.8,
      c: close,
      v: 100 + (i % 9) * 12,
    });
    price = close;
  }
  return candles;
}

const clamp = (value, fallback, max) => {
  const n = Number(value);
  return Number.isFinite(n) && n > 0 ? Math.min(Math.trunc(n), max) : fallback;
};

export default {
  async fetch(request) {
    const url = new URL(request.url);
    const width = clamp(url.searchParams.get('width'), 800, 4000);
    const height = clamp(url.searchParams.get('height'), 450, 4000);

    try {
      const spec =
        request.method === 'POST'
          ? await request.json()
          : {
              timeframe: '1h',
              theme: url.searchParams.get('theme') === 'light' ? 'light' : 'dark',
              candles: demoCandles(),
              indicators: [{ name: 'ema', params: { period: 20 } }, { name: 'rsi' }],
            };

      const svg = await snapshot.svg(spec, { width, height, wasm });
      return new Response(svg, {
        headers: {
          'content-type': 'image/svg+xml; charset=utf-8',
          'cache-control': 'public, max-age=300',
        },
      });
    } catch (error) {
      // Ungültige Beschreibungen kommen als Fehlertext aus dem Kern zurück.
      return new Response(String(error), { status: 400 });
    }
  },
};
