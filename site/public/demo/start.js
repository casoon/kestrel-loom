// Demo page of the project site: the wrapper and the WASM package are copied
// next to this file by scripts/demo-assets.mjs, from js/ and pkg/ of the repository.
import { createChart } from './lib/js/kestrel-loom.js';

// Language of the page: the site serves English at /demo/ and German at /de/demo/.
const de = document.documentElement.lang === 'de';
const L = de
  ? {
      noIndicators: 'Noch keine Indikatoren. Ein Preset oder einen Indikator aus der Bibliothek wählen.',
      overlay: 'Overlay',
      pane: 'Pane',
      remove: (n) => `${n} entfernen`,
      rejectedAdd: (n, e) => `indicators.add("${n}") wurde abgelehnt: ${e}`,
      param: (n, p, v) => `${n}: ${p} = ${v}.`,
      removed: (n) => `${n} entfernt.`,
      preset: (n, list) => `Preset ${n}: ${list}.`,
      series: (n, tf) => `${n} synthetische ${tf}-Bars.`,
      chartType: (n) => `Charttyp: ${n}.`,
      rejectedStyle: (s, e) => `style.set("${s}") wurde abgelehnt: ${e}`,
      drawn: (t, p) => `Gezeichnet: ${t} bei ${p}.`,
      cleared: 'Zeichnungen entfernt.',
      labelPrompt: 'Text des Labels',
      labelDefault: 'Notiz',
      running: (b, c, f) => `Läuft: ${b} Bars, ${c} Indikatoren in ${f} Familien aus kestrel-chartkit.`,
      failed: (e) => `Der Chart konnte nicht starten: ${e}`,
      hints: {
        trend: ['Anfang der Trendlinie anklicken.', 'Ende anklicken.'],
        fib: ['Anfang der Bewegung anklicken.', 'Ende anklicken.'],
        rect: ['Eine Ecke anklicken.', 'Gegenüberliegende Ecke anklicken.'],
        hline: ['Preis für die Linie anklicken.'],
        vline: ['Bar für die Linie anklicken.'],
        text: ['Stelle für das Label anklicken.'],
      },
    }
  : {
      noIndicators: 'No indicators yet. Pick a preset or one from the library.',
      overlay: 'overlay',
      pane: 'pane',
      remove: (n) => `Remove ${n}`,
      rejectedAdd: (n, e) => `indicators.add("${n}") was rejected: ${e}`,
      param: (n, p, v) => `${n}: ${p} = ${v}.`,
      removed: (n) => `Removed ${n}.`,
      preset: (n, list) => `Preset ${n}: ${list}.`,
      series: (n, tf) => `${n} synthetic ${tf} bars.`,
      chartType: (n) => `Chart type: ${n}.`,
      rejectedStyle: (s, e) => `style.set("${s}") was rejected: ${e}`,
      drawn: (t, p) => `Drawn: ${t} at ${p}.`,
      cleared: 'Drawings removed.',
      labelPrompt: 'Label text',
      labelDefault: 'Note',
      running: (b, c, f) => `Running: ${b} bars, ${c} indicators in ${f} families from kestrel-chartkit.`,
      failed: (e) => `The chart could not start: ${e}`,
      hints: {
        trend: ['Click the start of the trend line.', 'Click its end.'],
        fib: ['Click the start of the swing.', 'Click its end.'],
        rect: ['Click one corner.', 'Click the opposite corner.'],
        hline: ['Click the price for the line.'],
        vline: ['Click the bar for the line.'],
        text: ['Click where the label goes.'],
      },
    };

const $ = (id) => document.getElementById(id);
const all = (selector) => [...document.querySelectorAll(selector)];
const status = $('demo-status');
const canvas = $('demo-chart');
const workspace = $('demo-workspace');

// --- Synthetic bars ----------------------------------------------------------------

const SECONDS = { '1m': 60, '5m': 300, '15m': 900, '1h': 3600 };

// Deterministic candles per timeframe: every load shows the same chart. Start on a
// round bar boundary, so the axis labels sit on whole minutes and hours.
function candles(tf, n = 600) {
  const step = SECONDS[tf];
  let s = (0x9e3779b9 ^ step) >>> 0;
  const rnd = () => {
    s ^= s << 13;
    s >>>= 0;
    s ^= s >> 17;
    s ^= s << 5;
    s >>>= 0;
    return s / 4294967296;
  };
  const vol = 0.3 * Math.pow(step / 300, 0.35);
  const out = [];
  let price = 100;
  let drift = 0;
  let time = Math.floor(1700000000 / 86400) * 86400; // a midnight, Unix seconds
  for (let i = 0; i < n; i++) {
    // A slowly wandering drift gives trends and ranges instead of pure noise.
    drift = drift * 0.96 + (rnd() - 0.5) * 0.04;
    const o = price;
    const c = Math.max(1, o + (rnd() - 0.5 + drift) * vol * 2);
    const wick = vol * (0.3 + rnd());
    out.push({
      time,
      o,
      h: Math.max(o, c) + rnd() * wick,
      l: Math.min(o, c) - rnd() * wick,
      c,
      v: Math.round(200 + rnd() * 800 + Math.abs(c - o) * 900),
    });
    price = c;
    // A 49-hour trading pause every 200 bars: the axis positions by bar index,
    // so the pause leaves no gap.
    time += i > 0 && i % 200 === 0 ? 49 * 3600 : step;
  }
  return out;
}

// --- Theme ---------------------------------------------------------------------------

// The site's theme: an explicit choice on <html data-theme>, else the system setting.
const media = window.matchMedia('(prefers-color-scheme: dark)');
const isDark = () => {
  const chosen = document.documentElement.dataset.theme;
  return chosen ? chosen === 'dark' : media.matches;
};
// The chart background follows the site's surface, the rest keeps the built-in theme.
const palette = () => {
  const bg = getComputedStyle(document.documentElement).getPropertyValue('--surface').trim();
  return /^#[0-9a-f]{6}$/i.test(bg) ? { bg } : {};
};

// --- Presets -------------------------------------------------------------------------

// An indicator may appear several times: every instance gets its own id and colour.
const PRESETS = {
  trend: {
    indicators: [['ema', { period: 20 }], ['ema', { period: 50 }], ['supertrend'], ['macd']],
  },
  momentum: { indicators: [['rsi'], ['stochastic']] },
  volatility: { indicators: [['bollinger'], ['keltner'], ['atr']] },
  structure: { indicators: [['donchian'], ['extended_volume_profile']], artifacts: true },
};

const TOOL_HINTS = L.hints;

const fmt = (v, digits = 2) => (Number.isFinite(v) ? v.toFixed(digits) : '—');
const timeText = (t) =>
  new Date(t * 1000).toISOString().replace('T', ' ').slice(0, 16) + ' UTC';

try {
  const chart = await createChart(canvas, { timeframe: '5m', dark: isDark(), palette: palette() });
  chart.view.scrollbar(true);
  chart.view.rightOffset(4);

  let tf = '5m';
  let bars = [];
  const loadBars = () => {
    bars = candles(tf);
    chart.view.timeframe(tf);
    chart.data.set(bars);
    chart.view.fit();
    chart.view.priceLocked(false);
    showQuote();
  };

  const followTheme = () => {
    chart.view.theme(isDark());
    chart.view.palette(palette());
    renderActive();
  };
  new MutationObserver(followTheme).observe(document.documentElement, {
    attributes: true,
    attributeFilter: ['data-theme'],
  });
  media.addEventListener('change', followTheme);

  // --- Quote and legend --------------------------------------------------------------

  const showQuote = () => {
    const last = bars.at(-1);
    const prev = bars.at(-2) ?? last;
    const change = ((last.c - prev.c) / prev.c) * 100;
    $('demo-last').textContent = fmt(last.c);
    const el = $('demo-change');
    el.textContent = `${change >= 0 ? '+' : ''}${fmt(change)}%`;
    el.className = `change ${change >= 0 ? 'up' : 'down'}`;
  };

  const legend = $('demo-legend');
  // The last chart.onCrosshair event, or null while the pointer is off the chart.
  let hover = null;
  const esc = (text) => String(text).replace(/[&<>"]/g, (c) => `&#${c.charCodeAt(0)};`);
  const updateLegend = () => {
    const last = bars.at(-1);
    if (!last) return;
    // The chart supplies bar and indicator values; off the chart they are those of the last bar.
    const bar = hover?.bar ?? { open: last.o, high: last.h, low: last.l, close: last.c, volume: last.v };
    const time = hover?.time ?? last.time;
    const values = hover?.indicators ?? chart.indicators.valuesAt();
    const dir = bar.close >= bar.open ? 'up' : 'down';
    // One entry per instance: its name with parameters, then each line's value in the line's colour.
    const lines = values
      .map((ind) => {
        const params = Object.values(active.get(ind.id)?.params ?? ind.params).join(', ');
        const cells = ind.values
          .slice(0, 4)
          .map(
            (v) =>
              `<i style="background:${v.color}" title="${esc(v.label)}"></i><span style="color:${v.color};margin-right:8px">${fmt(v.value)}</span>`,
          )
          .join('');
        return `<span class="line">${esc(ind.indicatorId)}${params ? `(${esc(params)})` : ''} ${cells}</span>`;
      })
      .join(' · ');
    legend.innerHTML =
      `<span class="ohlc">${timeText(time)} · O <b>${fmt(bar.open)}</b> H <b>${fmt(bar.high)}</b> ` +
      `L <b>${fmt(bar.low)}</b> C <b class="change ${dir}">${fmt(bar.close)}</b> V <b>${Math.round(bar.volume ?? 0)}</b></span>` +
      (lines ? `<span>${lines}</span>` : '');
  };
  chart.onCrosshair((event) => {
    hover = event.time === null ? null : event;
    updateLegend();
  });

  // --- Indicators --------------------------------------------------------------------

  const catalog = chart.indicators.catalog();
  const byName = new Map(catalog.map((e) => [e.name, e]));
  const active = new Map(); // instance id -> { name, params actually used }
  let activeLines = [];

  // Without `id` a new instance is added; with the id of an existing one it is replaced.
  // Returns the instance id, or null when the chart refused.
  const addIndicator = (name, params = {}, id) => {
    const entry = byName.get(name);
    if (!entry) return null;
    try {
      const made = chart.indicators.add(name, params, id === undefined ? {} : { id });
      active.set(made, {
        name,
        params: { ...Object.fromEntries(entry.params.map((p) => [p.name, p.default])), ...params },
      });
      return made;
    } catch (err) {
      status.textContent = L.rejectedAdd(name, err);
      return null;
    }
  };
  const removeIndicator = (id) => {
    chart.indicators.remove(id);
    active.delete(id);
  };

  const renderActive = () => {
    activeLines = chart.indicators.lines();
    // Values of an event may predate this change (new instance, theme colours): ask again.
    if (hover) hover = { ...hover, indicators: chart.indicators.valuesAt(hover.time) };
    updateLegend();

    const list = $('demo-active');
    $('demo-active-count').textContent = String(active.size);
    list.replaceChildren();
    if (active.size === 0) {
      const li = document.createElement('li');
      li.className = 'empty';
      li.textContent = L.noIndicators;
      list.append(li);
    }
    for (const [id, { name, params }] of active) {
      const entry = byName.get(name);
      const lines = activeLines.find((l) => l.id === id)?.lines ?? [];
      const li = document.createElement('li');
      li.className = 'item';
      li.title = entry.description;
      const head = document.createElement('div');
      head.className = 'head';
      for (const line of lines.slice(0, 4)) {
        const sw = document.createElement('span');
        sw.className = 'swatch';
        sw.style.background = line.color;
        sw.title = line.label;
        head.append(sw);
      }
      const label = document.createElement('strong');
      label.textContent = name;
      const where = document.createElement('span');
      where.className = 'count';
      where.textContent = entry.placement === 'overlay' ? L.overlay : L.pane;
      const remove = document.createElement('button');
      remove.type = 'button';
      remove.textContent = '×';
      remove.setAttribute('aria-label', L.remove(name));
      remove.addEventListener('click', () => {
        removeIndicator(id);
        status.textContent = L.removed(name);
        refresh();
      });
      head.append(label, where, remove);
      li.append(head);

      if (entry.params.length) {
        const box = document.createElement('div');
        box.className = 'params';
        for (const p of entry.params.slice(0, 6)) {
          const lab = document.createElement('label');
          lab.title = p.meaning;
          const input = document.createElement('input');
          input.type = 'number';
          input.min = String(p.min);
          input.max = String(Math.min(p.max, 100000));
          input.step = p.integer ? '1' : 'any';
          input.value = String(params[p.name] ?? p.default);
          input.addEventListener('change', () => {
            const value = Number(input.value);
            if (!Number.isFinite(value)) return;
            // Changed parameters mean a new instance: the chart replaces it under the same id.
            if (addIndicator(name, { ...params, [p.name]: value }, id)) {
              status.textContent = L.param(name, p.name, value);
            }
            refresh();
          });
          lab.append(p.name, input);
          box.append(lab);
        }
        li.append(box);
      }
      list.append(li);
    }
    for (const button of all('#demo-library button[data-name]')) {
      const on = [...active.values()].some((i) => i.name === button.dataset.name);
      button.setAttribute('aria-pressed', on ? 'true' : 'false');
    }
  };
  const refresh = () => renderActive();

  // Library grouped by chartkit's families.
  const library = $('demo-library');
  const families = new Map();
  for (const entry of catalog) {
    if (!families.has(entry.family)) families.set(entry.family, []);
    families.get(entry.family).push(entry);
  }
  for (const [family, entries] of families) {
    const details = document.createElement('details');
    const summary = document.createElement('summary');
    summary.textContent = family;
    const count = document.createElement('span');
    count.className = 'count';
    count.textContent = String(entries.length);
    summary.append(count);
    const ul = document.createElement('ul');
    for (const entry of entries) {
      const li = document.createElement('li');
      li.dataset.search = `${entry.name} ${entry.description}`.toLowerCase();
      const button = document.createElement('button');
      button.type = 'button';
      button.dataset.name = entry.name;
      button.title = entry.description;
      button.setAttribute('aria-pressed', 'false');
      const code = document.createElement('code');
      code.textContent = entry.name;
      const where = document.createElement('span');
      where.className = 'where';
      where.textContent = entry.placement === 'overlay' ? L.overlay : entry.placement === 'pane' ? L.pane : entry.placement;
      button.append(code, where);
      button.addEventListener('click', () => {
        // Every click adds an instance; the x in the list removes one.
        if (addIndicator(entry.name)) status.textContent = `${entry.name}: ${entry.description}`;
        refresh();
      });
      li.append(button);
      ul.append(li);
    }
    details.append(summary, ul);
    library.append(details);
  }
  $('demo-lib-count').textContent = String(catalog.length);
  library.querySelector('details')?.setAttribute('open', '');

  $('demo-search').addEventListener('input', (e) => {
    const q = e.target.value.trim().toLowerCase();
    for (const details of library.querySelectorAll('details')) {
      let hits = 0;
      for (const li of details.querySelectorAll('li')) {
        const show = !q || li.dataset.search.includes(q);
        li.hidden = !show;
        if (show) hits++;
      }
      details.hidden = hits === 0;
      if (q) details.open = hits > 0;
    }
  });

  for (const button of all('[data-preset]')) {
    button.addEventListener('click', () => {
      const preset = PRESETS[button.dataset.preset];
      for (const id of [...active.keys()]) removeIndicator(id);
      const added = preset.indicators.filter(([name, params]) => addIndicator(name, params)).map(([n]) => n);
      if (preset.artifacts !== undefined) setToggle('artifacts', preset.artifacts);
      status.textContent = L.preset(button.textContent.trim(), added.join(', '));
      refresh();
    });
  }

  // --- View switches -----------------------------------------------------------------

  const toggleActions = {
    volume: (on) => chart.view.volume(on),
    scrollbar: (on) => chart.view.scrollbar(on),
    log: (on) => chart.view.logScale(on),
    lock: (on) => chart.view.priceLocked(on),
    artifacts: (on) => chart.indicators.artifacts(on),
    magnet: (on) => chart.tools.magnet(on ? 'strong' : 'off'),
  };
  const toggleInput = (name) => document.querySelector(`[data-toggle="${name}"]`);
  const setToggle = (name, on) => {
    toggleInput(name).checked = on;
    toggleActions[name](on);
  };
  for (const [name, action] of Object.entries(toggleActions)) {
    toggleInput(name).addEventListener('change', (e) => action(e.target.checked));
  }

  // --- Timeframe and chart type ------------------------------------------------------

  const press = (selector, button) => {
    for (const b of all(selector)) b.setAttribute('aria-pressed', b === button ? 'true' : 'false');
  };
  for (const button of all('[data-tf]')) {
    button.addEventListener('click', () => {
      tf = button.dataset.tf;
      press('[data-tf]', button);
      // A new series: indicators restart on it with the same parameters.
      const keep = [...active];
      for (const [id] of keep) removeIndicator(id);
      chart.tools.clear();
      loadBars();
      for (const [id, { name, params }] of keep) addIndicator(name, params, id);
      status.textContent = L.series(bars.length, tf);
      refresh();
    });
  }
  for (const button of all('[data-style]')) {
    button.addEventListener('click', () => {
      try {
        chart.style.set(button.dataset.style);
        press('[data-style]', button);
        status.textContent = L.chartType(button.textContent.trim());
      } catch (err) {
        status.textContent = L.rejectedStyle(button.dataset.style, err);
      }
    });
  }

  // --- Drawing tools -----------------------------------------------------------------

  let tool = 'cursor';
  let anchor = null;
  let toolSeq = 0;
  const hint = $('demo-hint');
  const setHint = (text) => {
    hint.hidden = !text;
    hint.textContent = text ?? '';
  };
  const setTool = (name) => {
    tool = name;
    anchor = null;
    workspace.dataset.toolActive = String(name !== 'cursor');
    press('[data-tool]', document.querySelector(`[data-tool="${name}"]`));
    setHint(TOOL_HINTS[name]?.[0]);
  };
  for (const button of all('[data-tool]')) {
    button.addEventListener('click', () => setTool(button.dataset.tool));
  }

  // The point under the pointer, as the chart reads it: its crosshair follows every
  // mouse move, so its time and price are exactly where the click lands.
  const pointAt = () => {
    const raw = chart.view.crosshair();
    const cross = raw ? (typeof raw === 'string' ? JSON.parse(raw) : raw) : null;
    if (!cross) return null;
    let { time, price } = cross;
    if (toggleInput('magnet').checked) {
      const snapped = chart.tools.snap(time, price);
      const s = typeof snapped === 'string' ? JSON.parse(snapped) : snapped;
      if (s) ({ time, price } = s);
    }
    return { time, price };
  };

  // Capture phase on the chart box: a click while a tool is armed places it and does
  // not reach the chart's own pan handling.
  canvas.parentElement.addEventListener(
    'mousedown',
    (e) => {
      if (tool === 'cursor' || e.button !== 0) return;
      e.stopPropagation();
      e.preventDefault();
      const point = pointAt();
      if (!point) return;
      const id = `${tool}-${++toolSeq}`;
      const twoClicks = ['trend', 'fib', 'rect'].includes(tool);
      if (twoClicks && !anchor) {
        anchor = point;
        setHint(TOOL_HINTS[tool][1]);
        return;
      }
      if (tool === 'trend') chart.tools.trendLine(id, anchor, point);
      if (tool === 'fib') chart.tools.fibonacci(id, anchor, point);
      if (tool === 'rect') chart.tools.rectangle(id, anchor, point);
      if (tool === 'hline') chart.tools.horizontalLine(id, point.price);
      if (tool === 'vline') chart.tools.verticalLine(id, point.time);
      if (tool === 'text') {
        const text = window.prompt(L.labelPrompt, L.labelDefault);
        if (text) chart.tools.textLabel(id, point, text);
      }
      status.textContent = L.drawn(tool, fmt(point.price));
      setTool('cursor');
    },
    true,
  );
  document.addEventListener('keydown', (e) => {
    if (e.key === 'Escape' && tool !== 'cursor') setTool('cursor');
  });

  $('demo-undo').addEventListener('click', () => chart.tools.undo());
  $('demo-redo').addEventListener('click', () => chart.tools.redo());
  $('demo-clear-tools').addEventListener('click', () => {
    chart.tools.clear();
    status.textContent = L.cleared;
  });
  $('demo-fit').addEventListener('click', () => {
    chart.view.fit();
    chart.view.priceLocked(false);
    setToggle('lock', false);
  });

  // --- Start -------------------------------------------------------------------------

  loadBars();
  for (const [name, params] of PRESETS.trend.indicators) addIndicator(name, params);
  refresh();

  for (const el of all('#demo-workspace button, #demo-workspace input')) el.disabled = false;
  workspace.dataset.ready = 'true';
  status.textContent = L.running(bars.length, catalog.length, families.size);
} catch (err) {
  status.textContent = L.failed(err);
  console.error(err);
}
