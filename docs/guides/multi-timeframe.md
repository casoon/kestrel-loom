---
title: Multiple timeframes
description: Show a higher timeframe over the chart, and link charts of different timeframes by crosshair and time range.
order: 7
---

Two things help when you read one market on several timeframes: the higher timeframe drawn on
the chart you trade on, and a second chart whose crosshair and time range follow the first.

## A higher timeframe over the chart

```js
chart.htf.set({
  timeframe: '1d',        // must be higher than the chart's
  style: 'boxes',         // or 'outline'
  levels: ['prevHigh', 'prevLow', 'prevClose', 'open'],
});
chart.htf.get();          // the options, or null
chart.htf.clear();
```

The chart builds the higher candles itself from the candles it holds, so there is nothing to
load. Each bucket is one translucent box over the bars it spans, from its high to its low, with
the body (open to close) stronger inside; `outline` draws only the edges. Boxes are colored by
direction from the palette (`color` replaces that with one color). They sit above the regime
bands and behind the candles.

`levels` adds horizontal lines from the start of the current bucket to the right edge: the high,
low and close of the *previous* bucket and the open of the *current* one. They are labelled
`PDH`, `PDL`, `PDC` and `D open` on a daily overlay, `PW…` and `W open` on a weekly one, and
`P4h H`, `4h open` on the others.

### How buckets are cut

- Days start at midnight in the chart's timezone (`view.timezone(offsetMinutes)`), weeks on
  Monday 00:00 local time (the same step the time axis uses), months on the 1st. Other
  timeframes (`1h`, `4h`, …) are multiples of their duration counted from local midnight.
- The last bucket is **partial**: it holds the bars loaded so far and grows with every new bar
  (`data.add`, `data.updateLast`, `data.append`). The previous bucket does not change.
- During a **replay** the chart knows only the visible bars, so the current bucket ends at the
  replay point; stepping forward grows it. There is no way for the overlay to show the future.
- A timeframe that is not higher than the chart's is refused (`set` throws, the old overlay
  stays), and switching `view.timeframe` to one that is no longer higher removes the overlay.

Snapshots take the same field: `{ htf: { timeframe: '4h', levels: ['prevHigh'] }, … }`, see
[Snapshots](../snapshots/).

## Linking charts

```js
const m15 = await createChart(canvasA, { timeframe: '15m' });
const h4 = await createChart(canvasB, { timeframe: '4h' });
// … load each chart's own candles …

m15.link('eurusd', { range: true });
h4.link('eurusd', { range: true });
```

Charts with the same group name share:

- **The crosshair time.** Moving over one chart draws a vertical line at the same time on the
  others, on the bar that contains it. The line has no price or time box, and a chart that has
  its own crosshair shows that instead.
- **The visible time range**, with `range: true`. Panning or zooming one chart moves the others
  to the same time span. The range is mapped by *time*, not by bar index, so charts with different
  timeframes or instruments (or different pauses in their data) line up. A chart that joins
  takes over the range of the group.

A change one chart applied to another is not reported back, so the two do not chase each other,
and a chart that has nothing new to draw requests no frame. `m15.link(null)` or `destroy()` leaves
the group.

Without the wrapper, the façade has the pieces: `setCrosshairTime(time?)`, `getVisibleTimeRange()`
and `setVisibleTimeRange(start, end)`; the pure mapping (`linkTime`, `linkRange`, `createLinkHub`)
is exported by `js/kestrel-loom.js`.

The [demo](../../../demo/) shows both: the HTF select with a levels switch, and a linked 1h view
under the chart.
