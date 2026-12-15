---
title: Accessibility
description: What a screen reader gets from a canvas chart — a label, a description and a data table computed from the chart state — and how the keyboard works.
order: 7
---

A canvas is a picture; assistive technology cannot read it. kestrel-loom therefore describes the
chart in words, from its own state (bars, indicators, markers, price lines, the visible range),
and the wrapper puts that text where a screen reader finds it. By default, `createChart` does
this on its own.

## What the wrapper adds

```js
const chart = await createChart(canvas, {
  a11y: { lang: 'en', instrument: 'BTC/USD', table: true },
});
```

With `a11y` on (the default), the canvas gets

- `role="img"` and an `aria-label` with one line, for example
  `BTC/USD 5m: close 101.50, +1.30%, trending up, 96 bars`;
- an `aria-describedby` that points to a visually hidden paragraph with the full description;
- with `table: true`, a visually hidden `<table>` of the visible bars next to it, with
  `scope` on its headers, for the browse mode of a screen reader.

The elements are written after the view has settled (400 ms after the last drawn frame) and only
when the text changed. While you pan with the mouse nothing is written; an untouched chart sets no
timers. `lang` is `'en'` or `'de'` and follows `<html lang>` when omitted. `instrument` is the
name of what you show; the chart knows only the timeframe. `a11y: false` leaves the canvas alone.
`chart.destroy()` removes the element and restores the earlier attributes.

If you set your own `aria-label` on the canvas, the wrapper replaces it with the summary; pass
`a11y: false` and use `describe()` yourself to keep control.

## The text

```js
chart.describe({ lang: 'en', instrument: 'BTC/USD' });
// BTC/USD, 5m chart: 96 bars from 2026-09-11 08:00 to 2026-09-11 15:55.
// Open 100.20, close 101.50, change +1.30%, trending up.
// High 102.00 at 2026-09-11 12:30, low 99.80 at 2026-09-11 09:10.
// Indicators at the last bar: ema(20) 101.10; rsi(14) 55.20.
// In view: 1 price line, 3 markers.

chart.describe({ lang: 'de', short: true });
// Chart 5m: Schlusskurs 101,50, +1,30%, Trend aufwärts, 96 Bars
```

It covers the visible range only, in the chart's timezone. The trend is the slope of a line
fitted through the closes: a rise or fall of less than 0.5 % over the range counts as sideways.
Indicator values are those of the last visible bar, taken from the same series that are drawn.
The wording is fixed per language and the output deterministic, so you can test against it.

## The table

```js
const { columns, rows, total, truncated } = chart.dataTable({ maxRows: 100 });
```

`columns` are Time, Open, High, Low, Close, Volume and one per indicator line; `rows` are formatted
text, oldest first. With more bars in view than `maxRows`, you get the newest ones and
`truncated` is `true`. The demo shows this table in a `<details>` below the chart. To render it
yourself, build the elements with `textContent` (no HTML strings) and give the first column
`scope="row"`.

## Keyboard

With `autoInput`, the canvas is focusable (`tabindex="0"`, unless you set one) and keeps its
focus ring for keyboard users. While it has focus: the arrow keys pan, `+` and `-` zoom, `Home` or `h` resets the view, `Esc` cancels a drawing and
`Delete` or `Backspace` removes the selection. Keys with ⌘, Ctrl or Alt are left to the browser.
Drawing itself needs a pointer; the table and the description are the keyboard-reachable way to
read the data.

## Limits

The description is a summary, not a replacement for a data source: it names the extremes and the
trend, not every move. Colors that carry meaning (up and down) are not the only carrier in the
text, which says "up" and "down" in words. Contrast of the chart colors is yours to check with
`view.palette()`; the defaults of both themes are chosen for it.
