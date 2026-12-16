---
title: Snapshots
description: Chart images without a browser — an SVG string from a JSON description, on a server, in a Worker or from the live chart, and how to turn it into a PNG.
order: 5
---

A snapshot is the chart as a standalone SVG document: the same render pass the canvas runs, executed
against an SVG renderer instead of a `<canvas>`. It needs no DOM, so it runs in Node, in a Cloudflare
Worker or in the browser — for link previews, e-mails, reports and tests.

## From a description

```js
import { snapshot } from './kestrel-loom.js';

const svg = await snapshot.svg(
  {
    timeframe: '1h',
    theme: 'light',
    candles,                       // [{ time, o, h, l, c, v }], time in Unix seconds
    indicators: [{ name: 'ema', params: { period: 20 } }, { name: 'rsi' }],
    markers: [{ time: 1700100000, position: 'below', shape: 'arrowUp', color: '#2e9e6a', text: 'Long' }],
    priceLines: [{ id: 'stop', price: 98.4, color: '#d1494b', style: 'dashed', label: 'Stop' }],
    tools: [{ type: 'trend', t1: 1700010000, p1: 97, t2: 1700200000, p2: 104 }],
    visible: { lastBars: 80 },
  },
  { width: 800, height: 450 },
);
```

`snapshot.svg` returns a string starting with `<svg`. An invalid description rejects with the
reason; unknown fields are errors, so a typo never draws an empty chart. In a Worker, pass the
compiled module: `snapshot.svg(spec, { width, height, wasm })` (see
[`examples/snapshot-worker`](https://github.com/casoon/kestrel-loom/tree/main/examples/snapshot-worker)).

### Description format

JSON, `camelCase`. Only `candles` is required.

| Field | Meaning |
| --- | --- |
| `candles` | `[{ time, o, h, l, c, v }]`, oldest first, `time` in seconds |
| `timeframe` | `1m` … `1M`, default `1h` |
| `theme` | `dark` (default) or `light` |
| `palette` | `{ bg, grid, text, up, down, line, line2 … line8, crosshair, unchanged }` as hex, like `view.palette`; `line` … `line8` colour the indicator lines in order |
| `candleStyle` | `candlestick` (default), `ohlc`, `hollow`, `line`, `area`, `heikinashi`, `renko[:size]` |
| `showVolume`, `showGrid`, `showLastPrice`, `logScale` | switches |
| `showScrollbar` | the time scrollbar; off in images unless set |
| `timezoneOffsetMinutes` | offset of the time axis from UTC |
| `indicators` | `[{ name, params?, id?, height? }]`; `name` and `params` as in `indicators.add`, `height` the pane share (0–1) |
| `markers` | as `markers.set` |
| `priceLines` | as `priceLines.set` (`draggable` is accepted and ignored) |
| `regime` | as `regime.set` |
| `scoreStrip` | as `scoreStrip.set` |
| `htf` | as `htf.set`; the timeframe must be higher than `timeframe` |
| `tools` | drawings, see below |
| `visible` | `{ from?, to? }` in seconds, or `{ lastBars }`; default fits all candles |
| `priceScale` | `{ min, max }` fixed, or `{ fit: 'visible' | 'all' }`; see "Camera moves" |
| `presentation` | `{ scale?, fontFamily?, quiet?, softCandles? }`, see below |
| `candleWidth` | candle body as a share of the bar spacing, 0.1–0.95; default from the zoom (0.8 with a presentation profile) |
| `timeLabels` | time axis `iso` (default, `01-06`, `2020-02`) or `de` (`6. Jan.`, `Feb. 2020`) |
| `reveal` | `{ from?, to? }` in bar indices of the whole series, fractions allowed; see below |
| `zones` | `[{ pane?, from?, to?, color?, label? }]` value bands; see below |
| `focus` | `{ from, to, dim? }` in seconds: the window stays, the rest is dimmed |
| `callouts` | `[{ time, value, text, pane?, anchor?, size?, color? }]` large labels at values |
| `source` | a source line at the bottom left of the price chart |
| `numberFormat` | `plain` (default, `4350.5`) or `de` (`4350,5`) on axes and tags |

Drawings are tagged by `type`; every one takes an optional `id`:

| `type` | Fields |
| --- | --- |
| `trend`, `rect`, `fib`, `ellipse` | `t1`, `p1`, `t2`, `p2` |
| `hline` | `price` |
| `vline` | `time` |
| `text` | `time`, `price`, `text` |

The price range follows the visible candles (and overlay bands), as in the live chart.

### Presentation profile

For images in videos and talks. `scale` (0.5–8, default 1) lays the chart out on a surface
smaller by that factor and enlarges the whole image through the `viewBox`: type, strokes,
markers and margins grow together, and the axes carry correspondingly fewer labels. A
1920 × 1080 image with `scale: 2` has 22 px axis labels instead of 11 px. `fontFamily`
sets the typeface of every label in CSS notation (the live chart: `view.font`). `quiet`
(default `true` once a profile is given) drops the last-price tag, volume and crosshair;
fields set explicitly in the description, such as `showLastPrice`, still win.
`softCandles` (default `true` once a profile is given) draws candles with rounded bodies,
round wicks and, in the `hollow` style, rising bodies in a light tint of their colour
instead of empty; the image is not snapped to whole pixels, so it stays smooth when scaled.
Only the SVG renderer has soft candles; a renderer without them draws the usual ones.

```js
const svg = await snapshot.svg({
  candles, timeframe: '1d', theme: 'light', candleStyle: 'line',
  palette: { bg: '#fbf8f1', text: '#1d1a16', up: '#2f7466', line: '#028baa' },
  indicators: [{ name: 'rsi', params: { period: 14 } }],
  presentation: { scale: 2, fontFamily: 'Newsreader, Georgia, serif' },
}, { width: 1920, height: 1080 });
```

The text in an SVG is drawn by whoever displays it: the font must be available there
(loaded on the page, or embedded by the rasteriser).

For candles that read as candles on screen, show about 60 bars per 1080p frame; with
many more the bodies shrink to slivers whatever the width share.

### Explaining a chart

For explainer images the description can lay four things over the chart; the live chart
takes the same object as `view.explain({ zones, focus, callouts, source })`.

- **`zones`** fill a band between two values, `from` (bottom) and `to` (top); a missing
  side runs to the edge. `pane` is `price` (default), a pane id (`pane-rsi`) or an
  indicator name (`rsi`); a zone for a pane that is not there draws nothing. A colour
  without alpha gets 12 % opacity; `label` stands at the top left of the band.
  `{ pane: 'rsi', from: 70, label: 'über 70' }` marks the overbought range.
- **`focus`** keeps the bars from `from` to `to` (seconds) and veils the rest of price
  chart and panes in the background colour (`dim`, default 0.7), under the axes.
- **`callouts`** put a dot on a value, a short leader and a large label (`size`,
  default 15 px before scaling) `above`, `below`, `left` or `right`; a label that would
  leave the image flips to the opposite side. `text` is drawn as given — format numbers
  before, `"RSI 76,3"`.
- **`source`** is a small line at the bottom left of the price chart, for where the data
  comes from.

### Camera moves

For a video, the description is rendered once per frame, and every value may change a
little from one frame to the next:

- **`visible: { fromBar, toBar }`** sets the view in bar indices of the whole series,
  fractions allowed: `{ fromBar: 120.35, toBar: 180.35 }` stands a third of a bar further
  right than `120`. Both are required, `toBar` at least one bar after `fromBar`.
- **`priceScale`** keeps the price axis still while the view moves. By default the axis
  fits the visible bars and jumps whenever a high or low enters or leaves the view.
  `{ fit: 'all' }` fits the whole series; `{ min, max }` sets the range outright, for
  example eased between two values by the caller.
- **`opacity`** on an indicator (`{ name: 'rsi', opacity: 0.4 }`) fades its lines in or
  out; title, axis and scale stay. Zones and callouts fade through the alpha of their
  colour (`#8f5a0966`). The live chart takes `view.indicators.opacity(id, value)`.

Nothing is kept between two calls: the same description gives the same SVG. A 1080p frame
takes about 2 ms with 300 bars and 10–30 ms with 5,000 (release build, measured through
the WebAssembly module in Node).

### Reveal

`reveal` draws only part of the series, for a chart that builds up in a video. Bar `i`
covers `i − 0.5` to `i + 0.5`, and the drawing is clipped to `from − 0.5` … `to + 0.5`:
`{ to: 87.4 }` shows bars up to 87 and the left 40 % of bar 88, so a `to` that grows
frame by frame wipes candles and lines in from the left; a falling `from` uncovers the
series from the right. Axes, grid and price scale follow the whole visible range and
stand still; the last-price tag is hidden while `to` is set. The live chart has the same
as `view.reveal({ from, to })`, and `view.reveal(null)` shows everything again.

Indicators are computed on the whole series. For causal ones (RSI, moving averages,
MACD …) that is the same as computing up to the revealed bar; indicators that place
points afterwards (ZigZag, pivots) show more than was known at that bar — use the replay
for that.

## From the live chart

```js
const svg = chart.snapshot.svg();
```

Same size, range, theme, indicators, drawings, markers, price lines, regime bands and score strip as the canvas shows now,
including the crosshair and the scrollbar when they are on. Taking a snapshot does not cost the canvas a frame.

## Rust

```rust
use kestrel_loom::snapshot::render_svg_json;

let svg = render_svg_json(spec_json, 800, 450)?;
```

`kestrel_loom::snapshot` also has the typed `SnapshotSpec` and `render_svg`, and
`render_state_svg(&mut ChartState, &RenderExtras)` for a state you built yourself.
`SvgRenderer` implements the core `Renderer` trait, so `render_chart` can draw into it directly.
The core has no browser dependency; neither has this.

## What matches the canvas

Coordinates, colors, line widths, dashes, clipping and the pixel alignment of lines and candles
(at device pixel ratio 1) follow the canvas renderer. Text is the one real difference: SVG has no
way to measure text, so baselines are computed from the font size and the glyphs come from
whatever font the viewer has — the font stack is `Inter, ui-sans-serif, system-ui, -apple-system,
sans-serif`, as on the canvas. Output is deterministic (numbers rounded to two decimals), which
makes snapshots suitable for golden tests.

## PNG

The core deliberately has no rasteriser. Rasterise the SVG where you need it:

- **Server or CI:** [`resvg`](https://github.com/linebender/resvg) — `resvg chart.svg chart.png` —
  or the `resvg` crate in your own binary. Load the fonts you want (Inter) into its font database;
  without them text falls back to a default face.
- **Worker:** `@resvg/resvg-wasm` with the font bytes passed in.
- **Browser:** draw the SVG into a canvas.

  ```js
  const url = URL.createObjectURL(new Blob([svg], { type: 'image/svg+xml' }));
  const img = new Image();
  img.onload = () => {
    canvas.getContext('2d').drawImage(img, 0, 0);
    URL.revokeObjectURL(url);
  };
  img.src = url;
  ```

None of these is a dependency of this repository.
