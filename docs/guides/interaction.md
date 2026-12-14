---
title: Mouse and trackpad
description: What wheel, trackpad, pinch and drag do over the plot and over the price and time axes — and how to embed the chart in a page that scrolls.
order: 3
---

The chart decides by zone. The core tells a classic wheel, a trackpad and a pinch apart from
the shape of the wheel events; the wrapper only forwards them and asks the core whether the
event was consumed.

| Zone | Vertical swipe | Horizontal swipe | Pinch | Drag | Double click |
| --- | --- | --- | --- | --- | --- |
| Plot | zooms time around the pointer | pans | zooms time | pans (vertical drag moves and locks the price range) | fits the view |
| Price axis (right) | scales the price range around the centre | nothing | scales the price | scales the price | auto-scale on again |
| Time axis (bottom) | scales the width at the right edge | scales the width | scales the width | scales the width | fits the view |

A classic mouse wheel behaves like a vertical swipe. Scaling the price locks auto-scale
(`view.priceLocked()` turns `true`); a double click on the price axis or
`view.resetPriceScale()` releases it and fits the visible bars again. Indicator panes keep
their own value range, which always follows the data; only the price axis of the main pane
can be scaled. The cursor is `ns-resize` over the price axis and `ew-resize` over the time axis.

Touch: a two-finger pinch over the price axis scales the price, anywhere else it zooms time.

## Embedding in a page that scrolls

By default the chart consumes every wheel event over it, so the page does not scroll while the
pointer is over the plot. For a chart inside a scrolling page:

```js
const chart = await createChart(canvas, { wheel: 'page' });
```

In `'page'` mode the plot only takes ⌘/Ctrl with the wheel, pinch and sideways swipes; a
vertical swipe scrolls the page as usual. The axes still consume the wheel, so scaling the
price and the width works the same.
