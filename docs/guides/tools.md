---
title: Drawing tools
description: Trend lines, levels, shapes, Fibonacci retracements and labels — anchored in time and price.
order: 2
---

Tools are anchored in time (Unix seconds) and price, not in pixels, so they stay in place while
the chart is zoomed and panned. Each tool has an id you choose.

## Creating tools

```js
const a = { time: 1600010000, price: 99 };
const b = { time: 1600060000, price: 103 };

chart.tools.trendLine('trend', a, b);
chart.tools.horizontalLine('level', 101.5);
chart.tools.verticalLine('marker', 1600030000);
chart.tools.rectangle('box', a, b);
chart.tools.ellipse('ring', a, b);
chart.tools.fibonacci('fib', a, b);
chart.tools.textLabel('note', a, 'breakout');
```

## Placing with the mouse

`arm` hands the clicks to the chart: the next click (one for `hline`, `vline` and `text`, two
for `trend`, `rect`, `fib` and `ellipse`) places the tool, with a preview following the pointer in
between. The magnet applies. Esc cancels, `arm(null)` disarms, and after the last click the
cursor is back and the new drawing is selected. While a tool is armed the chart does not pan.

```js
chart.tools.arm('trend');
chart.tools.armed();          // { kind: 'trend', placed: 1 } after the first click
chart.tools.arm(null);
```

The text tool needs a label, and a chart cannot open a prompt. It sets its anchor and asks:

```js
chart.onTextRequest(() => {
  const text = window.prompt('Label');
  if (text) chart.tools.commitText(text);
  else chart.tools.cancelText();
});
```

## Editing with the mouse

A click on a drawing selects it and shows a handle on each anchor. Drag a handle to move that
anchor, drag the drawing to move all of it, press Delete or Backspace to remove it, click on empty
chart to deselect. A drag is one undo step; a click without moving is none. Panning is off while
a handle or a drawing is held.

`onToolsChange` reports every change, so a page can save without polling:

```js
chart.onToolsChange((tools) => localStorage.setItem('drawings', JSON.stringify(tools)));
```

It fires after placing, a finished drag, delete, `undo`, `redo`, `clear` and the `tools.*`
creators, and once per drag, not per mouse move.

## Selection and editing

The calls behind it, for pages that bring their own interface:

```js
chart.tools.selectAt(x, y);                     // canvas coordinates
chart.tools.selectInRect(x1, y1, x2, y2);
chart.tools.selected();
chart.tools.deleteSelected();
chart.tools.undo();
chart.tools.redo();
```

## Snapping

The magnet pulls anchors to the candle under the pointer: `'off'`, `'weak'` or `'strong'`.

```js
chart.tools.magnet('strong');
chart.tools.snap(time, price);                  // what the magnet would do with this point
```

## Reading them back

`chart.tools.all()` returns the tools on the chart. `chart.state.export()` covers candles,
timeframe and viewport, not the tools — persisting a drawing is up to your application.
