---
title: Indicators and panes
description: How indicators from kestrel-chartkit get onto the chart, where they are drawn and what artifacts are.
order: 1
---

## Adding and removing

```js
const names = chart.indicators.available();        // every name in kestrel-chartkit's catalogue
const pane = chart.indicators.add('bollinger');     // returns the pane id
chart.indicators.add('rsi', { rsi_len: 21 });       // parameters as an object
chart.indicators.remove(pane);
```

Adding an indicator that is already on the chart with different parameters replaces it with a
new instance: an incremental state never continues with half of the old parameters.

## Where an indicator is drawn

Indicators whose values are in price units — Bollinger, Keltner, Supertrend and the like — are
drawn as overlays on the price chart. Oscillators get a pane of their own below it. The
classification is not a hand-kept list: a test probes what each indicator actually computes, so
it stays correct as the catalogue grows.

Multi-line outputs are drawn completely, for example the signal line and histogram of MACD or
the upper and lower band of a channel.

Each line is drawn the way traders read it. A table in the core assigns a display kind per
indicator and output line, since kestrel-chartkit has no render hints; unknown lines stay plain
lines:

- **Histogram** (MACD and the other indicators with a `hist` output): bars from the zero line,
  in the bullish or bearish color by sign, lighter while the bar shrinks.
- **Dots** (Parabolic SAR): one dot per bar.
- **Pivots** (ZigZag): straight segments between the pivots, each placed on the bar of its pivot.
- **Supertrend** shows only the active side, in the bullish or bearish color; the path breaks at
  a trend flip.

Panes draw dashed reference lines: the thresholds kestrel-chartkit marks in an indicator's
parameters (RSI `overbought` and `oversold`) at the values of the instance, and a zero line for
oscillators that swing around a center (MACD).

The line palette has eight colors per theme. The n-th overlay starts at color n, so two overlays
never share their first color; a pane indicator always starts at color 0. `lines()` reports the
color and kind actually used for each line.

```js
chart.indicators.layout();                // panes with their height fractions
chart.indicators.height(pane, 0.25);      // a quarter of the chart height
```

With the mouse: drag the separator between the price chart and a pane, or between two panes
(the cursor is `row-resize` over it), and double-click it to restore the default heights. A pane
keeps at least 56 px; together the panes take at most 62 % of the chart height.

## Incremental updates

Each indicator is fed with `on_bar` per new bar. Appending a candle does not recompute a
window over the history.

## Artifacts

Some indicators report more than a line: zones, pivots, volume profiles. They are computed
anyway; drawing them is a switch.

```js
chart.indicators.artifacts(true);
```

## Scenes

A `viz::scene::Scene` from kestrel-chartkit can be laid over the chart, as an object or as its
JSON string. Its z-order and opacity are respected.

```js
chart.scene.set(scene);
chart.scene.clear();
```
