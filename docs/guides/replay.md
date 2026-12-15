---
title: Replay
description: Replay bars one at a time with the indicators exactly as they would have stood live — no lookahead, and how that is tested.
order: 6
---

Replay shows the data as if it were arriving now: the chart knows only the bars up to the replay
point, and every indicator, marker and scale is computed from that past alone. It is the basis
of a trading-training mode — you cannot peek at what comes next, because it is not there.

```js
chart.onReplay((s) => console.log(s)); // { active, playing, index, time, total }

chart.replay.start(1700100000); // the bar containing this time (Unix seconds)
chart.replay.step();            // one bar on
chart.replay.back(3);           // three bars back
chart.replay.play(5);           // 5 bars per second
chart.replay.pause();
chart.replay.stop();            // full series and the earlier view are back
```

## What the chart sees

`start` moves the bars after the replay point into a held-aside copy. From then on the chart is
an ordinary chart over the shorter series:

- **Indicators** are stepped bar by bar by kestrel-chartkit, so `step` feeds exactly one new bar.
  The values at bar *n* are the values a live chart had at bar *n*.
- **Markers** on future bars are not drawn (they belong to bars that do not exist yet); they
  appear when the replay reaches them. Auto-scale, the last-price line and the time scrollbar
  follow the visible bars; the scrollbar thumb ends at the replay point and the future is not
  shown at all.
- **Drawings and price lines** stay as they are.
- **The view** follows the newest bar like live data. If the user scrolled away from it, the view
  stays where it is, as it does for live updates.
- `back` truncates the series. The indicators notice that the series became shorter and rebuild
  from the first bar, so going back and forward again reproduces the same values — correctness
  over speed.
- `stop` puts the full series back, with the bar range and price range from before the first
  `start`, and the indicators rebuild over it.

## Playing

The core knows no clock. `replay.play(barsPerSecond)` runs a `requestAnimationFrame` loop in the
wrapper that steps by the time elapsed, carrying fractions so 5 bars per second stays 5 bars per
second at any frame rate. The loop exists only while playing: `pause`, `stop`, the end of the
series and new data cancel it, so an idle chart does not keep the render loop awake.

## Data updates during a replay

`data.set`, `data.append`, `data.add` and `data.updateLast` **end the replay**: the full series is
restored first (so appending extends the whole series, not the visible part), then the change is
applied, and `onReplay` reports `active: false`. While a replay runs, `data.all()` returns only
the visible bars. Compare symbols and footprint data are not clipped to the replay point.

## How the guarantee is tested

The tests live in `crates/renderer/tests/replay.rs` (core) and `crates/wasm/tests/facade.rs`
(façade):

- For SMA, EMA, RSI, MACD, Bollinger, Supertrend and ZigZag, the lines of every indicator at each
  bar *n* of a replay equal, point for point, those of a fresh chart fed only the bars `0..=n`.
- A series whose bars after *n* were altered beyond recognition yields the same values at *n*:
  nothing of the future leaks in.
- `back` followed by `step` reproduces the values from before; `start`, `step`, `back` and
  `stop` restore the original candles, view and indicator values exactly.
