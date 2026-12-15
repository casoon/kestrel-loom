---
title: Markers and price lines
description: Arrows on bars and horizontal lines on prices — entry, stop and target — drawn by the chart, following pan and zoom, with draggable lines.
order: 4
---

Markers and price lines belong to the page, not to the user: you set them, the chart draws them
over the candles and keeps them in place while it is panned and zoomed. Unlike drawing tools they
are not part of undo and not exported with the state; set them again after `state.import`.

## Markers

```js
chart.markers.set([
  { time: 1600030000, position: 'below', shape: 'arrowUp', color: '#2e9e6a', text: 'Long', id: 'sig-1' },
  { time: 1600045000, position: 'above', shape: 'arrowDown', color: '#d1494b' },
  { time: 1600060000, position: 'at', shape: 'circle', color: '#4f8ff7' },
]);
chart.markers.get();   // the list as it was set
chart.markers.clear();
```

- `position` places the marker at the bar's high (`above`: over it), its low (`below`: under it)
  or its close (`at`).
- `shape` is `arrowUp`, `arrowDown`, `circle` or `square`; every marker is about 10 px, whatever
  the zoom. `color` is a hex value, `#rrggbb` or `#rrggbbaa`.
- `text` is a short label next to the marker. `detail` is a longer, multi-line reason that is not
  drawn but returned by `markers.at` (see [Explanation layer](../explanation-layer/)). `id` is yours; the chart does not read it, but
  hands it back from `markers.at`.
- `time` is in Unix seconds. A marker sits on the bar that contains the time, so a time between
  two bars snaps to the earlier one. A time before the first bar, after the end of the last one
  or inside a trading pause draws nothing.
- Several markers on the same bar and side stack away from the candle, in the order of the list.

To show a tooltip, ask what is under the pointer:

```js
canvas.addEventListener('mousemove', (e) => {
  const box = canvas.getBoundingClientRect();
  const hits = chart.markers.at(e.clientX - box.left, e.clientY - box.top);
  canvas.title = hits.length ? hits[0].detail ?? hits[0].text ?? '' : '';
});
```

`markers.at(x, y)` takes chart pixels and returns the markers whose shape, or text, is within a
few pixels of the point. It is separate from `onCrosshair`, which fires per bar, not per pixel.

## Price lines

```js
chart.priceLines.set([
  { id: 'entry', price: 101.2, color: '#4f8ff7', label: 'Entry', draggable: true },
  { id: 'stop', price: 99.8, color: '#d1494b', style: 'dashed', label: 'Stop', draggable: true },
  { id: 'target', price: 104.6, color: '#2e9e6a', style: 'dashed', label: 'Target' },
]);
chart.priceLines.update('stop', { price: 99.5 });
chart.priceLines.update('stop', { label: null });   // null removes the label
chart.priceLines.remove('target');
chart.priceLines.clear();
chart.priceLines.get();
```

- `style` is `solid` (default), `dashed` or `dotted`; `width` is in pixels (default 1).
- `label` is drawn at the left, over the line.
- `axisLabel` (default `true`) draws a box with the price on the price axis, in the line's
  color, like the last-price box, with at least two decimals.
- Every `id` is unique; `set` throws on a missing or repeated one and keeps the old lines.
- Price lines do not take part in auto-scale, as in TradingView: a target far away does not
  squash the candles. A line outside the visible price range is not drawn; scale or fit the view
  to see it.

### Dragging

A line with `draggable: true` can be dragged vertically. The cursor is `ns-resize` within a few
pixels of it. The press is handled after the scrollbar, the pane separators and the axes, and
before drawing tools; while a tool is armed, the click belongs to the tool. With the magnet on
(`tools.magnet('weak' | 'strong')`) the price snaps to OHLC levels near the pointer.

```js
const off = chart.onPriceLineDrag(({ id, price, phase }) => {
  // phase is 'move' while dragging and 'end' on release
  if (phase === 'end') save(id, price);
});
```

`chart.priceLines.get()` always has the price a line was dragged to. A click without moving
reports nothing.
