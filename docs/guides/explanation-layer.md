---
title: Explanation layer
description: Show when and why in the chart itself — regime bands behind the candles, a score strip below them and rule hits with their reasons.
order: 5
---

An app that reads the market usually shows its verdict next to the chart: trend or range, a
score, the rule that fired. The explanation layer puts that into the chart, where the reader can
see *when* a state held and *why* a marker is there. All three parts belong to the page, like
markers and price lines: they are not part of undo and not in `state.export()`, so set them again
after `state.import`, new candles or a timeframe change.

## Regime bands

```js
chart.regime.set([
  { from: 1600000000, to: 1600036000, kind: 'range', label: 'Range' },
  { from: 1600036000, to: 1600072000, kind: 'trend-up' },
  { from: 1600072000, to: 1600090000, kind: 'etwas-eigenes', color: '#8844cc' },
]);
chart.regime.get();
chart.regime.clear();
```

- `from` and `to` are Unix seconds. A band covers every bar it touches, so a time inside a bar
  snaps to that bar. `to` is exclusive: if a band ends where the next one starts, the bar at that
  time belongs to the next band and the bands meet without a gap or an overlap.
- `kind` is `trend-up`, `trend-down`, `range`, `volatile` or any name. The four known kinds are
  colored from the palette — `up`, `down`, the text color and an amber — at low opacity, so
  `view.theme(false)` and `view.palette({ up, down })` recolor them. Any other name is drawn in
  the neutral range color unless it has a `color`.
- `color` is a hex value. `#rrggbb` is drawn at 14 % opacity, `#rrggbbaa` keeps its alpha.
- `label` is drawn at the top of the band if the band is wide enough for it.
- Bands are drawn in the price chart, over the grid and behind scenes, volume and candles. They
  are not drawn into indicator panes or the score strip.

### Bands from an indicator

```js
chart.regime.fromIndicator('market_state_chain');
chart.regime.fromIndicator('market_state_chain', { adx_len: 10 }, {
  up_trend: { kind: 'trend-up', label: 'Up' },
  up_weak: 'trend-up',
  compression: 'range',
});
```

kestrel-chartkit has one indicator that reports a regime: `market_state_chain` (states
`up_trend`, `up_weak`, `compression`, `down_trend`, `down_weak`, `chaos`). The default mapping is
`up_trend` → `trend-up`, `down_trend` → `trend-down`, `compression` → `range`, `chaos` →
`volatile`; the weak states get no band. A `mapping` replaces the defaults; states that it does
not list get no band, and consecutive bars with the same mapping form one band. Other indicators
report a `state` too, but without a documented regime meaning, so each needs a mapping of your
own; one that reports no state throws. ADX, choppiness and the efficiency ratio are plain
numeric indicators — threshold them in your own code and pass the result to `regime.set`.

The result is computed from the candles at the moment of the call. Call it again after new
data.

## Score strip

```js
chart.scoreStrip.set({
  values: bars.map((b, i) => ({ time: b.time, value: momentum[i] })),
  min: -1,
  max: 1,
  colors: ['#d1494b', '#808080', '#2e9e6a'],   // low, mid, high (optional)
  height: 12,                                   // px, 4–40 (optional)
});
chart.scoreStrip.at(time);   // { time, value, color, min, max } | null
chart.scoreStrip.clear();
```

One cell per bar on a diverging scale: `min` and below is the first color, the middle of the
range the second, `max` and above the third, blended linearly in between. Without `colors` the
scale uses the palette's down color, a neutral and the up color. A bar without a value stays
empty; if several values fall into one bar, the last one counts.

The strip sits between the price chart and the indicator panes and takes its height from the
price chart. Indicator panes keep their shares, their separators and their drag behavior;
`indicators.layout()` lists the strip as `{ id: 'score-strip', heightPx, fixed: true }`. Without
indicator panes it sits above the time axis (and the scrollbar, if shown). The crosshair over
the strip shows the bar's value on the price axis. `indicators.valuesAt()` is unchanged;
`onCrosshair` events and the raw values carry `scoreStrip` and `regime` for the bar.

## Rule hits with reasons

Markers take an optional multi-line `detail`. The chart does not draw it; `markers.at` returns it
so the page can show a tooltip:

```js
chart.markers.set([{
  time: 1600030000, position: 'below', shape: 'arrowUp', color: '#2e9e6a', text: 'Long',
  detail: 'EMA 20 crossed above EMA 50\nER 0.62 · trend-up',
}]);

const tip = document.querySelector('#tip');
canvas.addEventListener('mousemove', (e) => {
  const box = canvas.getBoundingClientRect();
  const hit = chart.markers.at(e.clientX - box.left, e.clientY - box.top).find((m) => m.detail);
  tip.hidden = !hit;
  if (hit) {
    tip.textContent = hit.detail;          // white-space: pre-line keeps the lines
    tip.style.left = `${e.clientX + 12}px`;
    tip.style.top = `${e.clientY + 12}px`;
  }
});
```

Use a positioned element rather than `canvas.title`: it appears without a delay, follows the
pointer and can hold several lines.

## Snapshots

`regime` and `scoreStrip` are fields of the [snapshot description](../snapshots/), in the same
format, so a server-side image shows the same bands and strip as the browser.
