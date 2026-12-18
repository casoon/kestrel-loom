# Changelog

All notable changes to kestrel-loom are listed here. The format is based on
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and kestrel-loom follows
[Semantic Versioning](https://semver.org/): before 1.0, a minor version can contain breaking
changes.

This file was started after 0.1.0; the entries for 0.2.0 are drawn from the git history.

## [Unreleased]

### Added

- **Snapshots:** `presentation: { scale, fontFamily, quiet }` in the description renders a video-ready image: the chart is laid out on a surface smaller by `scale` and the SVG's `viewBox` enlarges type, strokes, markers and margins together; `quiet` drops last-price tag, volume and crosshair unless set explicitly. See the snapshots guide.
- **Styling:** `view.font(family)` (façade `setFontFamily`) sets the typeface of every label, on the canvas and in `snapshotSvg`.
- **Snapshots:** `reveal: { from, to }` draws only part of the series, clipped at fractional bar positions, while axes, grid and price scale stand still: a growing `to` builds the chart from the left, a falling `from` from the right. The live chart has `view.reveal()`.
- **Camera moves:** `visible: { fromBar, toBar }` takes fractional bar indices, `priceScale` (`{ min, max }` or `{ fit: 'all' }`) keeps the price axis still while the view moves, and `opacity` on an indicator fades its lines (live chart: `view.indicators.opacity()`).
- **Explainer images:** `zones` (value bands in the price chart or an indicator pane, with label), `focus` (a time window stays, the rest is dimmed), `callouts` (dot, leader and large label at a value; flips at the image edge) and `source` (source line) in the snapshot description; the live chart takes them via `view.explain()`.
- **Number format:** `numberFormat: 'de'` (live chart `view.decimalComma(true)`) writes axis and tag values with a decimal comma.
- **Snapshots:** soft candles under a presentation profile (`softCandles`, on by default): rounded bodies, round wicks, rising `hollow` bodies tinted instead of empty, not snapped to pixels. `Renderer::draw_soft_candle` falls back to the usual candle where a renderer has none.
- **Snapshots:** `candleWidth` sets the candle body as a share of the bar spacing (0.8 under a presentation profile).
- **Time axis:** `timeLabels: 'de'` (live chart `view.timeLabels('de')`) labels the axis `6. Jan.`, `Feb. 2020`.
- **Styling:** palettes take `line2` … `line8` for the second to eighth indicator line; unset slots keep the theme's line palette.
- **Indicators:** `indicators.visible(id, on)` hides or shows an instance: a hidden one is not drawn, takes no height, does not count for the price auto-scale and is left out of `valuesAt`, the crosshair values and `describe()`, but keeps computing so showing it again is instant. `lines()` reports `visible` per instance.
- **Indicators:** `indicators.move(id, toIndex)` reorders instances: the draw order for overlays (later on top) and the vertical order for own panes; `lines()` lists them in the current order.
- **Indicators:** the shared state keeps the order and the hidden flag of every instance (`hidden`, `colorSlot`); states without them still import as visible.
- **Demo:** each legend row has hide, settings and remove buttons on hover or focus; the settings popover offers all parameters, move up and down, hide, duplicate and remove.
- **Demo:** the "Indicators on the chart" list is the first section of the side panel and mirrors the legend controls in the same order; a shared link restores visibility and order.

- **Accessibility:** `createChart(canvas, { a11y })` (on by default) gives the canvas `role="img"`, an `aria-label` with a one-line summary and an `aria-describedby` to a visually hidden description of the visible range, rewritten after the view has settled (debounced, no per-frame DOM writes); `a11y: { table: true }` adds a hidden data table; see the accessibility guide.
- **Accessibility:** `describe({ lang, instrument, short })` returns a deterministic English or German summary computed from the chart state (span, open, close, high and low with times, change, trend, indicator values, markers and price lines in view); `dataTable({ maxRows, lang })` returns the visible bars with one column per indicator line. The façade has `getDescription` and `getDataTable`.
- **Crosshair:** boxes with the price on the price axis (on the scale of the indicator pane when the pointer is over one) and with date and time under the time axis, in the chart's timezone.
- **Higher timeframe:** `htf.set({ timeframe, style?, levels?, color? })`, `htf.clear()` and `htf.get()` draw the candles of a higher timeframe over the chart (boxes or outlines) and, with `levels`, the previous high, low and close and the current open as labelled lines. The core aggregates them from the chart's own bars by its timezone; the last bucket grows with new bars and a replay sees only the visible ones; see the multiple-timeframes guide.

- **Indicators:** an indicator can be added several times (EMA 20 and EMA 50): `indicators.add(name, params?, { id }?)` returns the id of the new instance, `pane-{name}` for the first and `pane-{name}-2`, `-3`, … for further ones; `remove`, `height` and `lines()` work per id, and every overlay instance gets its own color slot.
- **Indicators:** `indicators.valuesAt(time?)` returns the values of every instance on the bar under the crosshair, the last bar or the bar nearest to `time`, in the colors they are drawn in.
- **Indicators:** `indicators.catalog()` lists every indicator with its kestrel-chartkit family, description, placement (`overlay` or `pane`) and numeric parameters with default and range.
- **Indicators:** `indicators.lines()` lists every line of each indicator with the color it is drawn in under the current theme and, new, its display `kind` (`line`, `histogram`, `dots` or `pivots`).
- **Indicators:** display kinds per output line, kept as a table in the core because kestrel-chartkit has no render hints: histogram outputs (MACD, PPO, KST, TRIX, WaveTrend, Klinger) are drawn as bars from zero, colored by sign and lighter while they shrink; Parabolic SAR is drawn as dots; unknown lines stay lines.
- **Indicators:** dashed reference lines in the pane: the thresholds kestrel-chartkit marks in its parameter specification (RSI overbought and oversold, Williams %R, CCI, MFI and others) at the values of the instance's current parameters, and a zero line for oscillators that swing around a center (MACD).
- **Input:** `createChart(canvas, { wheel: 'page' })` for charts inside a scrolling page: over the plot only ⌘/Ctrl, pinch and sideways swipes go to the chart and a vertical swipe scrolls the page; the default `'chart'` consumes every wheel event. The axes consume the wheel in both modes. The façade's `onWheel` returns whether it consumed the event, and `setWheelMode(mode)` sets the mode.
- **JavaScript:** `onCrosshair(cb)` reports the bar under the crosshair with its candle and indicator values whenever the bar changes or the crosshair leaves the chart.
- **JavaScript:** `onToolsChange(cb)` reports the drawings after every change (place, finished drag, delete, undo, redo, clear), so a page can save without polling; `onTextRequest(cb)` reports a text anchor that waits for its label.
- **JavaScript:** the façade reports the cursor shape at a point (`cursorAt(x, y)`: `row-resize`, `crosshair`, `grab`, `move`, scrollbar shapes) and the wrapper sets `canvas.style.cursor` from it; Esc, Delete and Backspace reach the chart while the canvas has focus.
- **JavaScript:** `snapshot.svg(spec, { width, height })` renders a chart from a JSON description (candles, indicators, theme, markers, price lines, drawings, visible range) to an SVG string without a canvas, in Node, Workers and browsers; `chart.snapshot.svg()` renders the current chart. The façade exports `renderSvg(specJson, width, height)` and `snapshotSvg()`.
- **Linked charts:** `link(group, { range? })` shares the crosshair time between charts of a group and, with `range: true`, the visible time range, mapped by time so a 15m chart links with a 4h chart; see the multiple-timeframes guide. The façade has `setCrosshairTime`, `getVisibleTimeRange` and `setVisibleTimeRange`.
- **Markers:** `markers.set(list)` draws arrows, circles and squares above the high, under the low or on the close of the bar containing a time, with optional text; constant size, following pan and zoom, stacking on shared bars. `markers.at(x, y)` returns the markers under a point for tooltips; see the markers guide.
- **Markers:** a marker takes an optional multi-line `detail`, the reason it is there; the chart does not draw it, `markers.at(x, y)` returns it so the page can show a tooltip; see the explanation layer guide.
- **Pages:** the project site is available in English and German: start page and demo at `/de/` and `/de/demo/`, with a language switch in the header and `hreflang` links; the documentation stays English.
- **Pages:** the demo is a small workspace: timeframes, chart types, drawing tools, presets, the indicator library grouped by family with search and parameter fields, view switches and a legend with the values under the crosshair.
- **Pages:** the demo has a Position switch (entry at the last close, stop 1.5 and target 3 average bar ranges away, all three draggable, with the R multiple in the status line) and a Signals switch (markers on the crossings of EMA 20 and EMA 50).
- **Pages:** project site with a live demo and the documentation.
- **Pages:** the demo has a higher-timeframe select (off, 1h, 4h, 1d; only those above the chart's timeframe) with a Levels switch, and a Linked 1h view switch that adds a second chart of the same bars as hourly candles, linked by crosshair and time range.
- **Pages:** the footer links the matching CASOON service page.
- **Pages:** the demo has a Replay group in the toolbar: start at the last bar the pointer touched or 100 bars back, step, back, play and pause at 1×, 5× or 20×, stop; the status line shows the replay time and the bars left.
- **Pages:** the demo has an Explain switch that shows the explanation layer from a simple heuristic computed in the page: regime bands from the efficiency ratio and slope, a momentum score strip, and EMA crossover markers whose reason appears in a tooltip.
- **Pages:** the demo has a Copy link button: the indicators, drawings, view switches, timeframe, markers and price lines go into the address as `#s=…`, and opening such an address restores them; a bad link is ignored with a message in the status line.
- **Pages:** the demo has a Data table disclosure under the chart that lists the bars in view with the values of the active indicators, in English or German.
- **Panes:** the separator between the price chart and the first indicator pane, and between indicator panes, can be dragged to resize them; the cursor is `row-resize` over it, and a double click restores the default heights. A pane keeps at least 56 px and the panes take at most 62 % of the chart.
- **Price lines:** `priceLines.set(list)` draws horizontal lines (`solid`, `dashed`, `dotted`) with a label and a box on the price axis, outside auto-scale; `update`, `remove`, `clear` and `get` edit them. A `draggable` line moves vertically, with the magnet, and `onPriceLineDrag(cb)` reports `{ id, price, phase }`.
- **Price scale:** `view.priceFormat({ decimals?, tickSize? })` sets the price format of an instrument for every price label (axis, crosshair, last price, price lines); `tickSize` (e.g. `0.25`) snaps ticks and labels to multiples, `null` is automatic. Core type `PriceFormat`; see the API reference.
- **Price scale:** the price axis scales the height: a vertical swipe, a pinch (also two fingers on touch) or a drag on it scales the price range around the centre and locks auto-scale; a double click on the axis turns auto-scale on again; the cursor is `ns-resize` over it. Only the main pane has a scalable axis; indicator panes keep following their data.
- **Price scale:** the last close is drawn as a dashed line colored by the direction of the last candle, with a box on the price axis; `view.lastPrice(on?)` switches it, on by default.
- **Regime:** `regime.set(bands)` draws translucent vertical bands behind the candles for time ranges (`{ from, to, kind, color?, label? }`; `trend-up`, `trend-down`, `range`, `volatile` or a name of your own, colored from the palette); times snap to the bars they touch and `to` is exclusive. `regime.get()` and `regime.clear()` read and remove them.
- **Regime:** `regime.fromIndicator(name, params?, mapping?)` derives the bands from the state of a kestrel-chartkit indicator; `market_state_chain` has a default mapping (`up_trend`, `down_trend`, `compression`, `chaos`), others need a `mapping`.
- **Rendering:** the `Renderer` trait has a new required method `fill_polygon`, used for the arrow markers; custom backends need to implement it.
- **Replay:** `replay.start(fromTime)`, `step`, `back`, `play(barsPerSecond)`, `pause`, `stop` and `state()` replay the data bar by bar with no lookahead: indicators, markers, auto-scale and scrollbar see only the bars up to the replay point; `onReplay(cb)` reports every change, new data ends the replay. See the replay guide.
- **Score strip:** `scoreStrip.set({ values, min, max, colors?, height? })` draws a thin pane between the price chart and the indicator panes with one cell per bar on a diverging color scale; `scoreStrip.at(time)`, the crosshair box, `valuesAt` and `onCrosshair` report the value. Indicator panes and separators keep their geometry.
- **Snapshots:** the snapshot description has an `htf` field (`{ timeframe, style?, levels?, color? }`), and `chart.snapshot.svg()` draws the higher timeframe overlay.
- **Snapshots:** `kestrel_loom::snapshot::render_svg(spec, width, height)` renders a chart to a standalone SVG without a browser, through a new `SvgRenderer` that follows the canvas renderer; see the snapshots guide.
- **Snapshots:** the snapshot description has `regime` and `scoreStrip` fields, and `chart.snapshot.svg()` draws regime bands and the score strip.
- **State:** `state.export()` writes schema 2: `{ v: 2, view, indicators, tools, markers, priceLines, theme, palette? }`, the setup of a chart without its candles; `state.import()` takes schema 2, whole or in part (only `indicators`, say), and the earlier format; unknown fields and invalid values throw and change nothing. See the API reference.
- **State:** `state.toUrl()` and `state.fromUrl(text)` give a compact link form (shortened keys, Base64url, no dependency); the façade has `exportStateUrl` and `importStateUrl`.
- **Time axis:** a swipe (horizontal or vertical), a pinch or a drag on the time axis scales the width, anchored at the latest visible bar; a double click fits the view; the cursor is `ew-resize` over it.
- **Time axis:** `view.timeframe(tf)` switches the bar duration at runtime; it used to be fixed when the chart was created.
- **Tools:** `tools.arm(kind)` places a drawing with the mouse (`trend`, `hline`, `vline`, `rect`, `fib`, `ellipse`, `text`): a preview follows the pointer between clicks, the magnet applies, Esc cancels, `tools.arm(null)` disarms and the chart does not pan meanwhile. `tools.armed()` reports the armed tool and its placed clicks.
- **Tools:** selected drawings show handles on their anchors; dragging a handle moves that anchor, dragging the drawing moves all of it, a click selects, a click on empty chart deselects, Delete or Backspace removes the selection. Every placement, finished drag and deletion is one undo step.
- **Tools:** the text tool sets its anchor and waits for a label, since the chart cannot open a prompt: `tools.pendingText()`, `tools.commitText(text)` and `tools.cancelText()` answer `onTextRequest`.

### Changed

- **Pages:** the start page shows the current chart (Trend preset with crosshair labels, last price and MACD histogram) in light and dark instead of the first screenshots, and the version badges read 0.2.0.
- **Accessibility:** the wrapper no longer sets `outline: none` on the focusable canvas, so keyboard users see where the focus is.
- **Dependencies:** kestrel-chartkit is pinned to v0.53.0 (from v0.35.0); the indicator list offers only indicators that are fed by bars.
- **Indicators:** `indicators.add` returns the instance id for overlays too (it used to return `''`), and adding the same indicator again creates a second instance instead of replacing the first; pass `{ id }` to replace.
- **Indicators:** the line palette has eight colors per theme instead of four, and the n-th overlay starts at color n, so EMA and SMA no longer share their first color; pane indicators keep their colors.
- **Indicators:** Supertrend draws only the active side in the bullish or bearish color of the chart options, and the path breaks at a trend flip instead of drawing a vertical connector.
- **Indicators:** ZigZag is drawn as straight segments between its pivots, placed on the pivot bar, instead of a step line that carries the last pivot forward.
- **Input:** **behaviour change:** a vertical two-finger swipe over the plot zooms time around the pointer, like a pinch, and the chart consumes every wheel event over it, so the page no longer scrolls there. Pass `wheel: 'page'` to `createChart` for the old behaviour over the plot.
- **JavaScript:** the render loop requests frames only after input, an API call or while a glide is running; an untouched chart does no work between frames.
- **JavaScript:** pure getters (`view.info`, `view.crosshair`, `indicators.lines`, `indicators.valuesAt`, `markers.get`, `priceLines.get`, `tools.armed`, the façade's `get…`, `is…` and `has…` methods, …) no longer wake the render loop; every other call still does.
- **Markers:** the core `Marker` has a new field `detail`; code that builds `Marker` values with a struct literal needs `detail: None`.
- **Pages:** the project site uses the current shared theme (0.30.2).
- **Pages:** the demo data has two decimals like a real feed, so the crosshair shows the precision of the data; the repository demo starts on a 5-minute boundary instead of at 15:01.
- **Pages:** the demo places drawing tools with `tools.arm` instead of its own click handling; the toolbar follows the armed state, and a drawing can be selected, moved by its handles and deleted.
- **Pages:** the demo adds an indicator once per click, its Trend preset is EMA 20, EMA 50, Supertrend and MACD, and the legend shows the values of every instance under the crosshair, taken from `indicators.valuesAt()` and `onCrosshair`.
- **Price scale:** auto-scaling includes overlay indicators (Bollinger, Keltner, Supertrend, Donchian), so their bands are no longer clipped.
- **Price scale:** the price range follows the bars in view while zooming, panning or scrolling, as long as the price axis is not locked; dragging the chart vertically or scaling the price axis locks it, a double click or `view.resetPriceScale()` releases it.
- **Price scale:** the crosshair box, the last-price box and the price-line boxes use the precision of the loaded data (the most decimals in the OHLC values, up to 8) instead of the decimals of the axis ticks, so a crosshair at 105.37 no longer reads 105 when the ticks are whole numbers; axis labels keep the decimals of the tick spacing, never fewer than needed to tell neighbouring ticks apart.
- **State:** **behaviour change:** `state.export()` no longer contains the candles or the `version`, `timestamp` and `viewport` fields of the earlier format; it carries the chart's setup instead. Code that used the export to move candles keeps them with `data.all()`. `state.import()` still reads the earlier format. During a replay, `export()` leaves out `view.range` and `import()` throws.
- **Tools:** the undo history lives in the core instead of the WASM façade, and generated tool ids skip ids that exist, so placing after an undo no longer replaces a drawing.
- **Rendering:** the canvas renderer sets fill, stroke and font only when they change, which shortens each frame.

### Fixed

- **Indicators:** an overlay keeps its color when an earlier overlay is removed; before, the colors followed the position and shifted.
- **Price axis:** the last-price and crosshair tags no longer overflow the price axis for unrounded data; precision derived from the data is capped to what fits, while an explicit `priceFormat` still applies unchanged.
- **JavaScript:** the chart follows its canvas without a manual `view.resize()`: the size comes from the layout box instead of `getBoundingClientRect()`, which reports the size after CSS transforms, so a chart in a container animated with `transform: scale()` was sized wrongly and never corrected; mouse positions are mapped back, and fractional sizes are rounded instead of truncated.
- **Panes:** the lowest indicator pane ends above the time axis and the time scrollbar, which used to cover its lowest values.
- **Panes:** Williams %R is scaled to 0–100, the range kestrel-chartkit delivers; its line used to lie outside the pane.
- **Panes:** the scale margin follows the value span instead of a fixed minimum span of 1, so oscillators with small values (such as MACD at low prices) no longer flatten to a line.
- **Price scale:** `view.resetPriceScale()` releases a locked price axis; it used to refit once and leave the lock in place.
- **Time axis:** a week step (from Monday) sits between days and months; several weeks of hourly bars used to get a single month label.

## [0.2.0] - 2026-11-22

### Added

- **Palette:** optional own colors (`bg`, `grid`, `text`, `up`, `down`, `line`, `crosshair`,
  `unchanged`) as hex strings. Pass `palette` to `createChart`, or call `view.palette(colors)`
  to switch at runtime without rebuilding the chart; `view.theme(isDark)` restores the built-in
  colors. Without a palette the built-in light and dark themes are unchanged. Core type
  `Palette`, WASM method `setPalette`.
- **Time axis:** the viewport positions by bar index instead of time, so a trading pause takes the width of one bar; a time scrollbar with a draggable handle sits below the chart. Details: [Time axis](https://casoon.github.io/kestrel-loom/docs/concepts/time-axis/).
- **Input:** wheel, trackpad and pinch are told apart; touch pinch, a glide after a pan and a cursor for the scrollbar.
- **Panes:** an optional volume histogram (off by default) and the query `indicatorHasOwnPane`.

### Changed

- **Dependencies:** kestrel-chartkit is pinned to v0.35.0 (from v0.2.0); the overlay list follows the indicators of that release.
- **Input:** the mouse wheel scrolls the page; only zoom (⌘/Ctrl or pinch) and horizontal swipes go to the chart. Keys act only while the chart has focus, and live updates keep the visible range.
- **Rendering:** edges sit on device pixels, the pixel ratio is read again on every resize and screen change, and the crosshair snaps to the candle. Price marks use 1-2-5 steps with the grid on the marks; rising candles are hollow; panes get a title strip instead of separator lines; calmer light and dark palettes.
- **Rendering:** scenes are drawn in two passes, areas behind the candles and lines and labels in front of them.
- **Time:** times are a `Seconds` type throughout the core; at the JavaScript boundary they stay a plain number.

### Fixed

- **Panes:** overlays, scenes, comparisons and drawing tools use the price scale of the candles when indicator panes shrink the main area; the crosshair price and the tools match the candles again.
- **Panes:** `addIndicatorPane` returns `''` for an overlay, and overlays no longer count as a pane in the layout.
- **Overlays:** indicators that compute in price units are drawn on the price chart instead of in a pane of their own; a test checks the list against what every catalog indicator computes.
- **Price axis:** labels at the edge are dropped instead of being drawn half cut off.

## [0.1.0] - 2026-09-09

### Added

- **Renderer:** a Rust core with chart state, viewport, panes, drawing tools and the render loop, which writes drawing commands; a WebAssembly crate executes them on a Canvas 2D context.
- **Indicators:** kestrel-chartkit as the calculation layer, fed bar by bar: overlays on the price chart, multi-line outputs, indicator artifacts, and scenes across the JavaScript boundary.
- **Chart types:** Heikin Ashi as a derived series next to the other candle styles.
- **Drawing tools:** adding a tool with an existing ID replaces it.
- **JavaScript:** a grouped wrapper, `kestrel-loom.js`, that takes a canvas and handles sizing, input and redrawing.
- **Examples:** `candles_and_viewport`, `tools_to_commands` and `state_roundtrip`, all runnable without a browser.
- **License:** BUSL-1.1, the same terms as kestrel-chartkit.
