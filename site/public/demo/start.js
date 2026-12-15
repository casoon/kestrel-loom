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
      hide: (n) => `${n} ausblenden`,
      show: (n) => `${n} einblenden`,
      settings: (n) => `Einstellungen von ${n}`,
      hideText: 'Ausblenden',
      showText: 'Einblenden',
      removeText: 'Entfernen',
      duplicateText: 'Duplizieren',
      moveUpText: 'Nach oben',
      moveDownText: 'Nach unten',
      moveUp: (n) => `${n} nach oben`,
      moveDown: (n) => `${n} nach unten`,
      hidden: (n) => `${n} ausgeblendet.`,
      shown: (n) => `${n} eingeblendet.`,
      moved: (n) => `${n} verschoben.`,
      duplicated: (n, id) => `${n} dupliziert (${id}).`,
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
      entry: 'Einstieg',
      stop: 'Stop',
      target: 'Ziel',
      positionSet: (r, risk, reward) =>
        `Position: ${r} R (Risiko ${risk}, Ertrag ${reward}). Linien ziehen, um sie zu ändern.`,
      positionOff: 'Position entfernt.',
      signalsSet: (n) => `${n} Signale: Kreuzungen von EMA 20 und EMA 50.`,
      signalsOff: 'Signale entfernt.',
      explainSet: (bands, hits) =>
        `Erklären: ${bands} Regime-Bänder, ${hits} Signale mit Begründung (Maus darüber). Demo-Heuristik, kein Indikator: Effizienzquotient über 20 Bars und Steigung der EMA 20; der Score ist der Abstand des Schlusses zur EMA 20.`,
      explainOff: 'Erklärung entfernt.',
      htfSet: (tf, levels) =>
        `Höherer Zeitrahmen ${tf}: Kästen von Hoch bis Tief mit Körper${levels ? ', dazu Hoch, Tief, Schluss des vorigen und Eröffnung des laufenden Abschnitts' : ''}. Der Chart rechnet sie aus seinen Bars; der letzte Kasten wächst mit.`,
      htfOff: 'Höherer Zeitrahmen entfernt.',
      linkedOn:
        'Verknüpfte 1h-Ansicht: dieselben Bars zu Stundenkerzen zusammengefasst. Fadenkreuz und Zeitfenster beider Charts laufen gemeinsam, nach Zeit gerechnet.',
      linkedOff: 'Verknüpfte Ansicht entfernt.',
      regimeTrendUp: 'Trend ↑',
      regimeTrendDown: 'Trend ↓',
      regimeRange: 'Range',
      crossedUp: 'EMA 20 kreuzt über EMA 50',
      crossedDown: 'EMA 20 kreuzt unter EMA 50',
      scoreWord: 'Score',
      long: 'Long',
      short: 'Short',
      play: 'Abspielen',
      pause: 'Pause',
      replayAt: (time, left) =>
        `Replay ${time}: ${left === 0 ? 'Ende der Serie' : `noch ${left} Bars`}. Indikatoren kennen nur die Vergangenheit.`,
      replayEnded: 'Replay beendet, alle Bars sind wieder da.',
      running: (b, c, f) => `Läuft: ${b} Bars, ${c} Indikatoren in ${f} Familien aus kestrel-chartkit.`,
      failed: (e) => `Der Chart konnte nicht starten: ${e}`,
      linkCopied: 'Link kopiert. Er stellt Indikatoren, Zeichnungen, Ansicht und Zeitrahmen wieder her.',
      linkInBar: 'Der Link steht in der Adresszeile; das Kopieren ging nicht.',
      linkRestored: 'Zustand aus dem Link wiederhergestellt.',
      linkIgnored: (e) => `Der Link im Adressfeld wurde ignoriert: ${e}`,
      tableCaption: (shown, total) =>
        shown < total ? `Sichtbare Bars (die jüngsten ${shown} von ${total})` : `Sichtbare Bars (${total})`,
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
      hide: (n) => `Hide ${n}`,
      show: (n) => `Show ${n}`,
      settings: (n) => `Settings of ${n}`,
      hideText: 'Hide',
      showText: 'Show',
      removeText: 'Remove',
      duplicateText: 'Duplicate',
      moveUpText: 'Move up',
      moveDownText: 'Move down',
      moveUp: (n) => `Move ${n} up`,
      moveDown: (n) => `Move ${n} down`,
      hidden: (n) => `${n} hidden.`,
      shown: (n) => `${n} shown.`,
      moved: (n) => `${n} moved.`,
      duplicated: (n, id) => `${n} duplicated (${id}).`,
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
      entry: 'Entry',
      stop: 'Stop',
      target: 'Target',
      positionSet: (r, risk, reward) =>
        `Position: ${r} R (risk ${risk}, reward ${reward}). Drag the lines to change them.`,
      positionOff: 'Position removed.',
      signalsSet: (n) => `${n} signals: crossings of EMA 20 and EMA 50.`,
      signalsOff: 'Signals removed.',
      explainSet: (bands, hits) =>
        `Explain: ${bands} regime bands, ${hits} signals with their reason (hover a marker). A demo heuristic, not an indicator: efficiency ratio over 20 bars and the slope of EMA 20; the score is the distance of the close from EMA 20.`,
      explainOff: 'Explanation removed.',
      htfSet: (tf, levels) =>
        `Higher timeframe ${tf}: boxes from high to low with the body${levels ? ', plus the previous high, low and close and the current open' : ''}. The chart aggregates them from its own bars; the last box grows with them.`,
      htfOff: 'Higher timeframe removed.',
      linkedOn:
        'Linked 1h view: the same bars folded into hourly candles. Crosshair and time range of both charts move together, mapped by time.',
      linkedOff: 'Linked view removed.',
      regimeTrendUp: 'Trend ↑',
      regimeTrendDown: 'Trend ↓',
      regimeRange: 'Range',
      crossedUp: 'EMA 20 crossed above EMA 50',
      crossedDown: 'EMA 20 crossed below EMA 50',
      scoreWord: 'Score',
      long: 'Long',
      short: 'Short',
      play: 'Play',
      pause: 'Pause',
      replayAt: (time, left) =>
        `Replay ${time}: ${left === 0 ? 'end of the series' : `${left} bars left`}. Indicators know only the past.`,
      replayEnded: 'Replay ended, all bars are back.',
      running: (b, c, f) => `Running: ${b} bars, ${c} indicators in ${f} families from kestrel-chartkit.`,
      failed: (e) => `The chart could not start: ${e}`,
      linkCopied: 'Link copied. It restores indicators, drawings, view and timeframe.',
      linkInBar: 'The link is in the address bar; copying did not work.',
      linkRestored: 'State restored from the link.',
      linkIgnored: (e) => `The link in the address bar was ignored: ${e}`,
      tableCaption: (shown, total) =>
        shown < total ? `Visible bars (the latest ${shown} of ${total})` : `Visible bars (${total})`,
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
// The higher timeframes the select offers; only those above the chart's own apply.
const HTF_SECONDS = { '1h': 3600, '4h': 14400, '1d': 86400 };

// Folds bars into hourly candles (hour boundaries in UTC, like the chart's default zone).
function hourly(source) {
  const out = [];
  for (const bar of source) {
    const time = Math.floor(bar.time / 3600) * 3600;
    const last = out.at(-1);
    if (last?.time === time) {
      last.h = Math.max(last.h, bar.h);
      last.l = Math.min(last.l, bar.l);
      last.c = bar.c;
      last.v += bar.v;
    } else {
      out.push({ ...bar, time });
    }
  }
  return out;
}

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
  // Two decimals, like a real feed: the crosshair shows the precision of the data.
  const px = (x) => Math.round(x * 100) / 100;
  for (let i = 0; i < n; i++) {
    // A slowly wandering drift gives trends and ranges instead of pure noise.
    drift = drift * 0.96 + (rnd() - 0.5) * 0.04;
    const o = price;
    const c = px(Math.max(1, o + (rnd() - 0.5 + drift) * vol * 2));
    const wick = vol * (0.3 + rnd());
    out.push({
      time,
      o,
      h: px(Math.max(o, c) + rnd() * wick),
      l: px(Math.min(o, c) - rnd() * wick),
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
const ema = (values, period) => {
  const k = 2 / (period + 1);
  const out = [];
  for (const v of values) out.push(out.length ? out[out.length - 1] + k * (v - out[out.length - 1]) : v);
  return out;
};
const timeText = (t) =>
  new Date(t * 1000).toISOString().replace('T', ' ').slice(0, 16) + ' UTC';

try {
  // `a11y`: the wrapper labels the canvas and keeps a hidden description of the visible range
  // up to date; the language follows <html lang>.
  const chart = await createChart(canvas, {
    timeframe: '5m',
    dark: isDark(),
    palette: palette(),
    a11y: { instrument: 'LOOM/DEMO' },
  });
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
    pointerTime = null;
    placeLinkedData();
    placeHtf();
    showQuote();
    placePosition();
    placeExplain();
    placeSignals();
  };

  const followTheme = () => {
    chart.view.theme(isDark());
    chart.view.palette(palette());
    if (linked) {
      linked.view.theme(isDark());
      linked.view.palette(palette());
    }
    renderActive();
  };
  new MutationObserver(followTheme).observe(document.documentElement, {
    attributes: true,
    attributeFilter: ['data-theme'],
  });
  media.addEventListener('change', followTheme);

  // --- Quote and legend --------------------------------------------------------------

  // The newest bar the chart shows: the replay point while a replay runs.
  const shownCount = () => {
    const replay = chart.replay.state();
    return replay.active ? replay.index + 1 : bars.length;
  };
  const showQuote = () => {
    const last = bars[shownCount() - 1];
    const prev = bars[shownCount() - 2] ?? last;
    const change = ((last.c - prev.c) / prev.c) * 100;
    $('demo-last').textContent = fmt(last.c);
    const el = $('demo-change');
    el.textContent = `${change >= 0 ? '+' : ''}${fmt(change)}%`;
    el.className = `change ${change >= 0 ? 'up' : 'down'}`;
  };

  const legendOhlc = $('demo-ohlc');
  const legendRows = $('demo-legend-rows');
  // instance id -> element of its values in the legend; rebuilt with the rows
  const rowValues = new Map();
  // The last chart.onCrosshair event, or null while the pointer is off the chart.
  let hover = null;
  let pointerTime = null; // time of the last bar the pointer touched
  const esc = (text) => String(text).replace(/[&<>"]/g, (c) => `&#${c.charCodeAt(0)};`);
  // Only the numbers change with the pointer: the rows with their buttons stay, so a focused
  // button keeps its focus.
  const updateLegend = () => {
    const last = bars[shownCount() - 1];
    if (!last) return;
    // The chart supplies bar and indicator values; off the chart they are those of the last bar.
    const bar = hover?.bar ?? { open: last.o, high: last.h, low: last.l, close: last.c, volume: last.v };
    const time = hover?.time ?? last.time;
    const values = hover?.indicators ?? chart.indicators.valuesAt();
    const dir = bar.close >= bar.open ? 'up' : 'down';
    legendOhlc.innerHTML =
      `${timeText(time)} · O <b>${fmt(bar.open)}</b> H <b>${fmt(bar.high)}</b> ` +
      `L <b>${fmt(bar.low)}</b> C <b class="change ${dir}">${fmt(bar.close)}</b> V <b>${Math.round(bar.volume ?? 0)}</b>`;
    // Hidden instances have no values: their cell stays empty.
    for (const [id, cell] of rowValues) {
      const ind = values.find((v) => v.id === id);
      cell.innerHTML = (ind?.values ?? [])
        .slice(0, 4)
        .map(
          (v) =>
            `<i style="background:${v.color}" title="${esc(v.label)}"></i><span style="color:${v.color}">${fmt(v.value)}</span>`,
        )
        .join('');
    }
  };
  chart.onCrosshair((event) => {
    hover = event.time === null ? null : event;
    // The toolbar is off the chart: remember where the pointer was for the replay start.
    if (hover) pointerTime = hover.time;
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

  // Small line icons for the row buttons; the buttons carry the accessible names.
  const ICONS = {
    eye: '<path d="M1.5 8s2.4-4.5 6.5-4.5S14.5 8 14.5 8 12.1 12.5 8 12.5 1.5 8 1.5 8Z"/><circle cx="8" cy="8" r="2"/>',
    eyeOff:
      '<path d="M1.5 8s2.4-4.5 6.5-4.5S14.5 8 14.5 8 12.1 12.5 8 12.5 1.5 8 1.5 8Z"/><circle cx="8" cy="8" r="2"/><path d="M2.5 13.5l11-11"/>',
    gear: '<circle cx="8" cy="8" r="2.2"/><path d="M8 1.5v2M8 12.5v2M1.5 8h2M12.5 8h2M3.4 3.4l1.4 1.4M11.2 11.2l1.4 1.4M12.6 3.4l-1.4 1.4M4.8 11.2l-1.4 1.4"/>',
    x: '<path d="M3.5 3.5l9 9M12.5 3.5l-9 9"/>',
    up: '<path d="M4 10l4-4 4 4"/>',
    down: '<path d="M4 6l4 4 4-4"/>',
  };
  const iconButton = (icon, label, onClick, className = '') => {
    const button = document.createElement('button');
    button.type = 'button';
    if (className) button.className = className;
    button.setAttribute('aria-label', label);
    button.title = label;
    button.innerHTML = `<svg viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true" focusable="false">${ICONS[icon]}</svg>`;
    button.addEventListener('click', onClick);
    return button;
  };

  // The chart owns the order and the visibility; the page adds name and parameters. Instances
  // in the chart's order, with the entry of the catalog.
  const instances = () =>
    activeLines
      .filter((l) => active.has(l.id))
      .map((l) => {
        const { name, params } = active.get(l.id);
        const shown = Object.values(params);
        const text = shown.length > 4 ? `${shown.slice(0, 4).join(', ')}, …` : shown.join(', ');
        return {
          id: l.id,
          name,
          params,
          visible: l.visible !== false,
          lines: l.lines,
          placement: l.placement,
          entry: byName.get(name),
          label: text ? `${name}(${text})` : name,
        };
      });

  // Changed parameters mean a new instance: the chart replaces it under the same id and
  // keeps its colour, place and visibility.
  const setParam = (inst, p, value) => {
    if (addIndicator(inst.name, { ...inst.params, [p.name]: value }, inst.id)) {
      status.textContent = L.param(inst.name, p.name, value);
    }
    refresh();
  };
  // All numeric parameters of an instance; label = name, title = meaning.
  const paramFields = (inst) => {
    const box = document.createElement('div');
    box.className = 'params';
    for (const p of inst.entry.params) {
      const lab = document.createElement('label');
      lab.title = p.meaning;
      const input = document.createElement('input');
      input.type = 'number';
      input.min = String(p.min);
      input.max = String(Math.min(p.max, 100000));
      input.step = p.integer ? '1' : 'any';
      input.value = String(inst.params[p.name] ?? p.default);
      input.addEventListener('change', () => {
        const value = Number(input.value);
        if (Number.isFinite(value)) setParam(inst, p, value);
      });
      lab.append(p.name, input);
      box.append(lab);
    }
    return box;
  };

  const toggleVisible = (inst) => {
    chart.indicators.visible(inst.id, !inst.visible);
    status.textContent = (inst.visible ? L.hidden : L.shown)(inst.label);
    refresh();
  };
  const removeInstance = (inst) => {
    removeIndicator(inst.id);
    status.textContent = L.removed(inst.name);
    refresh();
  };
  // One step in the chart's order, among instances of the same kind: overlays are drawn in
  // that order, own panes stack in it. `delta` is -1 (up) or +1 (down).
  const neighbour = (inst, delta) => {
    const list = instances();
    const at = list.findIndex((i) => i.id === inst.id);
    for (let i = at + delta; i >= 0 && i < list.length; i += delta) {
      if (list[i].placement === inst.placement) return list[i];
    }
    return null;
  };
  const moveInstance = (inst, delta) => {
    const target = neighbour(inst, delta);
    if (!target) return;
    const index = activeLines.findIndex((l) => l.id === target.id);
    chart.indicators.move(inst.id, index);
    status.textContent = L.moved(inst.label);
    refresh();
  };
  // Same parameters, next to the original: SMA 20 and SMA 50 side by side.
  const duplicateInstance = (inst) => {
    const made = addIndicator(inst.name, inst.params);
    if (!made) return;
    const at = activeLines.findIndex((l) => l.id === inst.id);
    chart.indicators.move(made, at + 1);
    status.textContent = L.duplicated(inst.label, made);
    refresh();
  };

  // --- Settings popover: opened from the legend, anchored to its row ------------------

  const pop = $('demo-settings');
  let settingsId = null;
  const placePopover = () => {
    const row = legendRows.querySelector(`[data-id="${CSS.escape(settingsId)}"]`);
    if (!row) return;
    const r = row.getBoundingClientRect();
    const width = pop.offsetWidth;
    pop.style.left = `${Math.max(8, Math.min(r.left, window.innerWidth - width - 8))}px`;
    pop.style.top = `${Math.min(r.bottom + 4, Math.max(8, window.innerHeight - pop.offsetHeight - 8))}px`;
  };
  const renderSettings = () => {
    const inst = instances().find((i) => i.id === settingsId);
    if (!inst) {
      if (pop.matches(':popover-open')) pop.hidePopover();
      return;
    }
    pop.setAttribute('aria-label', L.settings(inst.label));
    const title = document.createElement('p');
    title.className = 'title';
    title.textContent = inst.label;
    title.title = inst.entry.description;
    const actions = document.createElement('div');
    actions.className = 'actions';
    const action = (text, onClick, disabled = false) => {
      const b = document.createElement('button');
      b.type = 'button';
      b.textContent = text;
      b.disabled = disabled;
      b.addEventListener('click', onClick);
      return b;
    };
    actions.append(
      action(`↑ ${L.moveUpText}`, () => moveInstance(inst, -1), !neighbour(inst, -1)),
      action(`↓ ${L.moveDownText}`, () => moveInstance(inst, 1), !neighbour(inst, 1)),
      action(inst.visible ? L.hideText : L.showText, () => toggleVisible(inst)),
      action(L.duplicateText, () => duplicateInstance(inst)),
      action(L.removeText, () => removeInstance(inst)),
    );
    pop.replaceChildren(title, ...(inst.entry.params.length ? [paramFields(inst)] : []), actions);
  };
  // Content is rebuilt after structural changes (move, hide, new parameters), never while a
  // number is being typed: a parameter change keeps the field, only the title follows.
  const openSettings = (id) => {
    settingsId = id;
    renderSettings();
    if (!pop.matches(':popover-open')) pop.showPopover();
    placePopover();
    (pop.querySelector('input') ?? pop.querySelector('button:not(:disabled)'))?.focus();
  };
  pop.addEventListener('toggle', (e) => {
    if (e.newState !== 'closed') return;
    const id = settingsId;
    settingsId = null;
    // Esc and the buttons return the focus to the row's name (the gear is invisible until the
    // row is hovered or focused, and an invisible button takes no focus); a click elsewhere
    // keeps its own.
    if (document.activeElement === document.body || pop.contains(document.activeElement)) {
      legendRows.querySelector(`[data-id="${CSS.escape(id)}"] .name`)?.focus();
    }
  });

  const renderActive = () => {
    activeLines = chart.indicators.lines();
    // Values of an event may predate this change (new instance, theme colours): ask again.
    if (hover) hover = { ...hover, indicators: chart.indicators.valuesAt(hover.time) };
    const list = instances();

    // Legend rows above the chart: name with parameters and values, buttons on hover or focus.
    legendRows.replaceChildren();
    rowValues.clear();
    for (const inst of list) {
      const li = document.createElement('li');
      li.className = inst.visible ? 'row' : 'row off';
      li.dataset.id = inst.id;
      const swatches = document.createElement('span');
      swatches.className = 'swatches';
      for (const line of inst.lines.slice(0, 4)) {
        const sw = document.createElement('i');
        sw.style.background = line.color;
        sw.title = line.label;
        swatches.append(sw);
      }
      const name = document.createElement('button');
      name.type = 'button';
      name.className = 'name';
      name.textContent = inst.label;
      name.title = inst.entry.description;
      name.setAttribute('aria-label', L.settings(inst.label));
      name.addEventListener('click', () => openSettings(inst.id));
      const values = document.createElement('span');
      values.className = 'vals';
      values.setAttribute('aria-hidden', 'true');
      rowValues.set(inst.id, values);
      const tools = document.createElement('span');
      tools.className = 'tools';
      tools.append(
        iconButton(inst.visible ? 'eye' : 'eyeOff', (inst.visible ? L.hide : L.show)(inst.label), () =>
          toggleVisible(inst),
        ),
        iconButton('gear', L.settings(inst.label), () => openSettings(inst.id), 'gear'),
        iconButton('x', L.remove(inst.label), () => removeInstance(inst)),
      );
      li.append(swatches, name, values, tools);
      legendRows.append(li);
    }
    updateLegend();
    if (settingsId !== null) {
      // The popover follows its row; its fields stay while a number is being edited.
      if (pop.contains(document.activeElement) && document.activeElement.tagName === 'INPUT') {
        const inst = list.find((i) => i.id === settingsId);
        if (inst) pop.querySelector('.title').textContent = inst.label;
      } else {
        renderSettings();
      }
      placePopover();
    }

    // The side list mirrors the legend: same order, same controls, parameters inline.
    const panel = $('demo-active');
    $('demo-active-count').textContent = String(list.length);
    panel.replaceChildren();
    if (list.length === 0) {
      const li = document.createElement('li');
      li.className = 'empty';
      li.textContent = L.noIndicators;
      panel.append(li);
    }
    for (const inst of list) {
      const li = document.createElement('li');
      li.className = inst.visible ? 'item' : 'item off';
      li.title = inst.entry.description;
      const head = document.createElement('div');
      head.className = 'head';
      for (const line of inst.lines.slice(0, 4)) {
        const sw = document.createElement('span');
        sw.className = 'swatch';
        sw.style.background = line.color;
        sw.title = line.label;
        head.append(sw);
      }
      const label = document.createElement('strong');
      label.textContent = inst.label;
      const where = document.createElement('span');
      where.className = 'count';
      where.textContent = inst.entry.placement === 'overlay' ? L.overlay : L.pane;
      const up = iconButton('up', L.moveUp(inst.label), () => moveInstance(inst, -1));
      const down = iconButton('down', L.moveDown(inst.label), () => moveInstance(inst, 1));
      up.disabled = !neighbour(inst, -1);
      down.disabled = !neighbour(inst, 1);
      head.append(
        label,
        where,
        up,
        down,
        iconButton(inst.visible ? 'eye' : 'eyeOff', (inst.visible ? L.hide : L.show)(inst.label), () =>
          toggleVisible(inst),
        ),
        iconButton('x', L.remove(inst.label), () => removeInstance(inst)),
      );
      li.append(head);
      if (inst.entry.params.length) li.append(paramFields(inst));
      panel.append(li);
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

  // --- Position and signals ----------------------------------------------------------

  // A long position: entry at the last close, stop 1.5 and target 3 times the average
  // bar range (14 bars) away. The three lines can be dragged; the status line shows the
  // R multiple, reward over risk.
  let positionOn = false;
  const showPosition = () => {
    const price = Object.fromEntries(chart.priceLines.get().map((l) => [l.id, l.price]));
    if (price.entry === undefined) return;
    const long = price.target > price.entry;
    const risk = Math.abs(price.entry - price.stop);
    const reward = Math.abs(price.target - price.entry);
    // Stop and target must lie on opposite sides of the entry; otherwise there is no R.
    const valid = long ? price.stop < price.entry : price.stop > price.entry;
    const r = valid && risk > 0 ? reward / risk : NaN;
    chart.priceLines.update('target', {
      label: Number.isFinite(r) ? `${L.target} ${fmt(r, 1)}R` : L.target,
    });
    status.textContent = L.positionSet(fmt(r, 1), fmt(risk), fmt(reward));
  };
  function placePosition() {
    if (!positionOn) {
      chart.priceLines.clear();
      return;
    }
    const recent = bars.slice(-14);
    const range = recent.reduce((sum, b) => sum + (b.h - b.l), 0) / recent.length;
    const entry = bars.at(-1).c;
    chart.priceLines.set([
      { id: 'entry', price: entry, color: '#4f8ff7', label: L.entry, draggable: true },
      { id: 'stop', price: entry - 1.5 * range, color: '#d1494b', style: 'dashed', label: L.stop, draggable: true },
      { id: 'target', price: entry + 3 * range, color: '#2e9e6a', style: 'dashed', label: L.target, draggable: true },
    ]);
    showPosition();
  }
  chart.onPriceLineDrag(showPosition);

  // --- Explain: when and why ---------------------------------------------------------

  // A demo heuristic, computed from the bars here and clearly not a chartkit indicator:
  // the efficiency ratio over 20 bars (net move over the path travelled, 0 = pure noise,
  // 1 = a straight line) and the slope of EMA 20 in average bar ranges tell trend from
  // range. The score is the distance of the close from EMA 20, squashed to -1..1.
  const ER_BARS = 20;
  const MIN_DWELL = 6; // a regime must hold this many bars before the band switches
  function analyse() {
    const closes = bars.map((b) => b.c);
    const fast = ema(closes, 20);
    const slow = ema(closes, 50);
    const range = bars.map((_, i) => {
      const from = Math.max(0, i - 13);
      let sum = 0;
      for (let j = from; j <= i; j++) sum += bars[j].h - bars[j].l;
      return sum / (i - from + 1) || 1e-9;
    });
    const er = closes.map((c, i) => {
      if (i < ER_BARS) return NaN;
      let path = 0;
      for (let j = i - ER_BARS + 1; j <= i; j++) path += Math.abs(closes[j] - closes[j - 1]);
      return path > 0 ? Math.abs(c - closes[i - ER_BARS]) / path : 0;
    });
    const raw = closes.map((_, i) => {
      if (!Number.isFinite(er[i]) || i < 10) return 'range';
      const slope = (fast[i] - fast[i - 10]) / range[i];
      if (er[i] >= 0.3 && slope > 0.4) return 'trend-up';
      if (er[i] >= 0.3 && slope < -0.4) return 'trend-down';
      return 'range';
    });
    // Debounce: switch only after the new regime held for MIN_DWELL bars in a row.
    const kind = [];
    let current = raw[0];
    let candidate = current;
    let held = 0;
    for (let i = 0; i < raw.length; i++) {
      if (raw[i] === current) {
        held = 0;
      } else {
        if (raw[i] === candidate) held++;
        else {
          candidate = raw[i];
          held = 1;
        }
        if (held >= MIN_DWELL) {
          // Take the switch back to where it began, so the band starts on the first bar.
          for (let j = i - held + 1; j <= i; j++) kind[j] = raw[i];
          current = raw[i];
          held = 0;
          continue;
        }
      }
      kind[i] = current;
    }
    const score = closes.map((c, i) => Math.tanh((c - fast[i]) / (2 * range[i])));
    return { fast, slow, er, kind, score };
  }

  const KIND_LABEL = {
    'trend-up': L.regimeTrendUp,
    'trend-down': L.regimeTrendDown,
    range: L.regimeRange,
  };
  let explainOn = false;
  function placeExplain() {
    if (!explainOn) {
      chart.regime.clear();
      chart.scoreStrip.clear();
      return;
    }
    const { kind, score } = analyse();
    const step = SECONDS[tf];
    const bands = [];
    for (let i = 0; i < bars.length; i++) {
      const last = bands.at(-1);
      if (last && last.kind === kind[i]) {
        last.to = bars[i].time + step;
      } else {
        bands.push({ from: bars[i].time, to: bars[i].time + step, kind: kind[i], label: KIND_LABEL[kind[i]] });
      }
    }
    chart.regime.set(bands);
    chart.scoreStrip.set({
      values: bars.map((b, i) => ({ time: b.time, value: score[i] })),
      min: -1,
      max: 1,
      height: 12,
    });
  }

  // Signals: every crossing of EMA 20 over EMA 50 is a long, every crossing under a
  // short. Computed from the bars here, not from the chart's indicators, so the
  // markers do not depend on which indicators are shown. With Explain on, every
  // marker carries its reason: the crossing, the efficiency ratio, the regime and the
  // score at that bar.
  let signalsOn = false;
  function placeSignals() {
    if (!signalsOn && !explainOn) {
      chart.markers.clear();
      return;
    }
    const { fast, slow, er, kind, score } = analyse();
    const reason = (i, crossing) =>
      explainOn
        ? {
            detail: `${crossing}\nER ${fmt(er[i])} · ${KIND_LABEL[kind[i]]} · ${L.scoreWord} ${fmt(score[i])}`,
          }
        : {};
    const markers = [];
    // The first 50 bars are the EMAs' warm-up.
    for (let i = 51; i < bars.length; i++) {
      const was = fast[i - 1] - slow[i - 1];
      const now = fast[i] - slow[i];
      if (was <= 0 && now > 0) {
        markers.push({ time: bars[i].time, position: 'below', shape: 'arrowUp', color: '#2e9e6a', text: L.long, id: `long-${i}`, ...reason(i, L.crossedUp) });
      } else if (was >= 0 && now < 0) {
        markers.push({ time: bars[i].time, position: 'above', shape: 'arrowDown', color: '#d1494b', text: L.short, id: `short-${i}`, ...reason(i, L.crossedDown) });
      }
    }
    chart.markers.set(markers);
  }
  // Hovering a marker with a reason shows it in a tooltip next to the pointer; a marker
  // without one (Signals alone) shows its label and bar time as the canvas tooltip.
  const tip = $('demo-tip');
  const hideTip = () => {
    tip.hidden = true;
  };
  canvas.addEventListener('mouseleave', hideTip);
  canvas.addEventListener('mousemove', (e) => {
    if (!signalsOn && !explainOn) return;
    const box = canvas.getBoundingClientRect();
    const x = e.clientX - box.left;
    const y = e.clientY - box.top;
    const [hit] = chart.markers.at(x, y);
    canvas.title = hit && !hit.detail ? `${hit.text} · ${timeText(hit.time)}` : '';
    if (!hit?.detail) return hideTip();
    tip.textContent = `${hit.text ?? ''} · ${timeText(hit.time)}\n${hit.detail}`;
    tip.hidden = false;
    // Keep it inside the chart: flip to the left of the pointer near the right edge.
    const flip = x + 16 + tip.offsetWidth > box.width;
    tip.style.left = `${flip ? Math.max(4, x - 12 - tip.offsetWidth) : x + 16}px`;
    tip.style.top = `${Math.max(4, Math.min(y + 16, box.height - tip.offsetHeight - 4))}px`;
  });

  // --- Higher timeframe --------------------------------------------------------------

  // The chart aggregates the higher timeframe from its own bars (days start at midnight
  // of the chart's time zone, weeks on Monday); the page only picks which one to show.
  // Timeframes that are not above the chart's are disabled, and the chart itself drops an
  // overlay that stops being higher when the timeframe changes.
  const htfSelect = $('demo-htf');
  let htfLevelsOn = false;
  function placeHtf() {
    for (const option of htfSelect.options) {
      option.disabled = option.value !== 'off' && HTF_SECONDS[option.value] <= SECONDS[tf];
    }
    if (htfSelect.selectedOptions[0]?.disabled) htfSelect.value = 'off';
    if (htfSelect.value === 'off') {
      chart.htf.clear();
      return;
    }
    chart.htf.set({
      timeframe: htfSelect.value,
      style: 'boxes',
      levels: htfLevelsOn ? ['prevHigh', 'prevLow', 'prevClose', 'open'] : [],
    });
  }
  htfSelect.addEventListener('change', () => {
    placeHtf();
    status.textContent = htfSelect.value === 'off' ? L.htfOff : L.htfSet(htfSelect.value, htfLevelsOn);
  });

  // --- Linked 1h view ----------------------------------------------------------------

  // A second chart under the first, created on demand: the same bars as hourly candles.
  // `link` shares the crosshair time and the visible time range; the ranges are mapped
  // by time, so 5-minute bars and hourly bars line up.
  let linked = null;
  const linkedBox = $('demo-linked-box');
  function placeLinkedData() {
    if (!linked) return;
    linked.data.set(hourly(bars));
    linked.view.fit();
  }
  async function showLinked() {
    linkedBox.hidden = false;
    linked = await createChart($('demo-chart-linked'), {
      timeframe: '1h',
      dark: isDark(),
      palette: palette(),
    });
    linked.view.rightOffset(4);
    placeLinkedData();
    // Both join after their data is there: the newcomer takes over the main chart's range.
    chart.link('demo', { range: true });
    linked.link('demo', { range: true });
  }
  function hideLinked() {
    chart.link(null);
    linked?.destroy();
    linked = null;
    linkedBox.hidden = true;
  }

  // --- View switches -----------------------------------------------------------------

  const toggleActions = {
    volume: (on) => chart.view.volume(on),
    scrollbar: (on) => chart.view.scrollbar(on),
    log: (on) => chart.view.logScale(on),
    lock: (on) => chart.view.priceLocked(on),
    artifacts: (on) => chart.indicators.artifacts(on),
    magnet: (on) => chart.tools.magnet(on ? 'strong' : 'off'),
    position: (on) => {
      positionOn = on;
      placePosition();
    },
    signals: (on) => {
      signalsOn = on;
      placeSignals();
    },
    htfLevels: (on) => {
      htfLevelsOn = on;
      placeHtf();
      if (htfSelect.value !== 'off') status.textContent = L.htfSet(htfSelect.value, on);
    },
    linked: async (on) => {
      if (on) {
        try {
          await showLinked();
          status.textContent = L.linkedOn;
        } catch (err) {
          hideLinked();
          toggleInput('linked').checked = false;
          status.textContent = L.failed(err);
        }
      } else {
        hideLinked();
        status.textContent = L.linkedOff;
      }
    },
    explain: (on) => {
      explainOn = on;
      placeExplain();
      placeSignals();
      hideTip();
      $('demo-explain-note').hidden = !on;
    },
  };
  const toggleInput = (name) => document.querySelector(`[data-toggle="${name}"]`);
  const setToggle = (name, on) => {
    toggleInput(name).checked = on;
    toggleActions[name](on);
  };
  for (const [name, action] of Object.entries(toggleActions)) {
    toggleInput(name).addEventListener('change', (e) => {
      action(e.target.checked);
      if (name === 'position' && !e.target.checked) status.textContent = L.positionOff;
      if (name === 'signals') {
        status.textContent = e.target.checked ? L.signalsSet(chart.markers.get().length) : L.signalsOff;
      }
      if (name === 'explain') {
        status.textContent = e.target.checked
          ? L.explainSet(chart.regime.get().length, chart.markers.get().length)
          : L.explainOff;
      }
    });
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
      // Replacing under the same id keeps colour, order and visibility.
      const keep = [...active];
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
  const hint = $('demo-hint');
  const setHint = (text) => {
    hint.hidden = !text;
    hint.textContent = text ?? '';
  };
  // Show the toolbar the way the chart is: the button of the armed tool is pressed,
  // the hint follows the clicks already placed. The chart disarms itself after the
  // last click or on Esc, so the toolbar reads it back instead of keeping a copy.
  const syncTool = () => {
    const armed = chart.tools.armed();
    const name = armed ? armed.kind : 'cursor';
    if (name !== tool) {
      tool = name;
      workspace.dataset.toolActive = String(name !== 'cursor');
      press('[data-tool]', document.querySelector(`[data-tool="${name}"]`));
    }
    setHint(armed ? TOOL_HINTS[armed.kind]?.[armed.placed] : null);
  };
  for (const button of all('[data-tool]')) {
    button.addEventListener('click', () => {
      chart.tools.arm(button.dataset.tool === 'cursor' ? null : button.dataset.tool);
      syncTool();
    });
  }
  // The second click of a two-click tool, and Esc, change the armed state without
  // changing the drawings.
  canvas.addEventListener('mouseup', syncTool);
  document.addEventListener('keydown', (e) => {
    if (e.key === 'Escape') {
      chart.tools.arm(null);
      syncTool();
    }
  });

  // A finished drawing: say what was drawn and return to the cursor.
  chart.onToolsChange((drawings) => {
    if (tool !== 'cursor' && !chart.tools.armed()) {
      const last = drawings[drawings.length - 1];
      status.textContent = L.drawn(tool, fmt(last?.nodes?.[0]?.price));
    }
    syncTool();
  });

  // The text tool places its anchor and asks for the label: the chart cannot open a
  // prompt itself.
  chart.onTextRequest(() => {
    const text = window.prompt(L.labelPrompt, L.labelDefault);
    if (text) chart.tools.commitText(text);
    else chart.tools.cancelText();
    syncTool();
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

  // --- Replay ------------------------------------------------------------------------

  // The chart holds the full series aside and shows only the bars up to the replay point,
  // so indicators, markers and the scales see just the past. The wrapper owns the clock
  // for "play"; this section only drives the buttons and reads the state back.
  let speed = 1;
  const replayButton = (name) => document.querySelector(`[data-replay="${name}"]`);
  const syncReplay = (state = chart.replay.state()) => {
    const { active, playing, index, total, time } = state;
    for (const name of ['back', 'step', 'play', 'stop']) replayButton(name).disabled = !active;
    const play = replayButton('play');
    play.textContent = playing ? L.pause : L.play;
    play.setAttribute('aria-pressed', playing ? 'true' : 'false');
    // Fast playback would flood a live region.
    status.setAttribute('aria-live', playing ? 'off' : 'polite');
    if (active) status.textContent = L.replayAt(timeText(time), total - 1 - index);
    showQuote();
    updateLegend();
  };
  let wasActive = false;
  chart.onReplay((state) => {
    if (wasActive && !state.active) status.textContent = L.replayEnded;
    wasActive = state.active;
    syncReplay(state);
    if (!state.active) status.setAttribute('aria-live', 'polite');
  });
  replayButton('start').addEventListener('click', () => {
    // Where the pointer last was, else 100 bars back.
    const from = pointerTime ?? bars[Math.max(0, bars.length - 101)].time;
    chart.replay.start(from);
  });
  replayButton('back').addEventListener('click', () => chart.replay.back());
  replayButton('step').addEventListener('click', () => chart.replay.step());
  replayButton('play').addEventListener('click', () => {
    if (chart.replay.state().playing) chart.replay.pause();
    else chart.replay.play(speed);
  });
  replayButton('stop').addEventListener('click', () => chart.replay.stop());
  for (const button of all('[data-speed]')) {
    button.addEventListener('click', () => {
      speed = Number(button.dataset.speed);
      press('[data-speed]', button);
      // A running playback takes the new speed at once.
      if (chart.replay.state().playing) chart.replay.play(speed);
    });
  }

  // --- Data table --------------------------------------------------------------------

  // The bars in view, from chart.dataTable(). Built only while the disclosure is open and
  // after the view has settled: no work per frame.
  const tableBox = $('demo-table-box');
  const tableEl = $('demo-table');
  let tableTimer = null;
  const renderTable = () => {
    tableTimer = null;
    if (!tableBox.open) return;
    const data = chart.dataTable({ maxRows: 100 });
    const caption = document.createElement('caption');
    caption.textContent = L.tableCaption(data.rows.length, data.total);
    const head = document.createElement('tr');
    for (const column of data.columns) {
      const th = document.createElement('th');
      th.scope = 'col';
      th.textContent = column;
      head.append(th);
    }
    const thead = document.createElement('thead');
    thead.append(head);
    const tbody = document.createElement('tbody');
    for (const cells of data.rows) {
      const tr = document.createElement('tr');
      cells.forEach((cell, i) => {
        const td = document.createElement(i === 0 ? 'th' : 'td');
        if (i === 0) td.scope = 'row';
        td.textContent = cell;
        tr.append(td);
      });
      tbody.append(tr);
    }
    tableEl.replaceChildren(caption, thead, tbody);
  };
  const scheduleTable = () => {
    if (!tableBox.open) return;
    clearTimeout(tableTimer);
    tableTimer = setTimeout(renderTable, 300);
  };
  tableBox.addEventListener('toggle', () => (tableBox.open ? renderTable() : clearTimeout(tableTimer)));
  // Pan, zoom and keys on the canvas, and every toolbar or panel action, may change the view.
  for (const type of ['pointerup', 'wheel', 'keyup', 'touchend', 'dblclick']) {
    canvas.addEventListener(type, scheduleTable, { passive: true });
  }
  workspace.addEventListener('click', scheduleTable);
  workspace.addEventListener('change', scheduleTable);

  // --- Link ----------------------------------------------------------------------------

  // `#s=<state>`: chart.state.toUrl(), the state without bars. Restored on load after the
  // bars of its timeframe are in; a bad hash is ignored with a message.
  const hashState = () => (location.hash.startsWith('#s=') ? location.hash.slice(3) : null);
  const flip = (name, on) => {
    const input = toggleInput(name);
    if (input) input.checked = on;
  };
  // Bring the page's own bookkeeping (indicator list, switches, buttons) in line with the chart.
  const syncFromChart = () => {
    const state = JSON.parse(chart.state.export());
    active.clear();
    for (const ind of state.indicators ?? []) {
      const entry = byName.get(ind.name);
      if (!entry) continue;
      active.set(ind.id, {
        name: ind.name,
        params: { ...Object.fromEntries(entry.params.map((p) => [p.name, p.default])), ...ind.params },
      });
    }
    const view = state.view ?? {};
    flip('volume', !!view.volume);
    flip('scrollbar', !!view.scrollbar);
    flip('log', !!view.logScale);
    flip('lock', !!view.priceLocked);
    flip('artifacts', !!view.artifacts);
    flip('magnet', view.magnet !== undefined && view.magnet !== 'off');
    positionOn = (state.priceLines ?? []).some((l) => l.id === 'entry');
    signalsOn = (state.markers ?? []).length > 0;
    flip('position', positionOn);
    flip('signals', signalsOn);
    press('[data-tf]', document.querySelector(`[data-tf="${view.timeframe}"]`));
    press('[data-style]', document.querySelector(`[data-style="${view.candleStyle}"]`));
    refresh();
    if (positionOn) showPosition();
  };
  $('demo-copy-link').addEventListener('click', async () => {
    const link = new URL(location.href);
    link.hash = `s=${chart.state.toUrl()}`;
    history.replaceState(null, '', link);
    try {
      await navigator.clipboard.writeText(link.href);
      status.textContent = L.linkCopied;
    } catch {
      status.textContent = L.linkInBar;
    }
  });

  // --- Start -------------------------------------------------------------------------

  // A link brings its timeframe: read it first (a bad link is ignored later, with a message),
  // load that series, then lay the state over the bars.
  const fromLink = hashState();
  if (fromLink) {
    try {
      chart.state.fromUrl(fromLink);
      const wanted = chart.view.timeframe();
      if (SECONDS[wanted]) tf = wanted;
    } catch {
      // reported below
    }
  }
  loadBars();
  let startMessage = null;
  let restored = false;
  if (fromLink !== null) {
    try {
      chart.state.fromUrl(fromLink);
      syncFromChart();
      restored = true;
      startMessage = L.linkRestored;
    } catch (err) {
      // An import changes nothing when it fails: the page starts as without a link.
      startMessage = L.linkIgnored(err);
    }
  }
  if (!restored) {
    for (const [name, params] of PRESETS.trend.indicators) addIndicator(name, params);
    refresh();
  }

  for (const el of all('#demo-workspace button, #demo-workspace input, #demo-workspace select')) el.disabled = false;
  refresh(); // sets the disabled state of the move buttons again
  workspace.dataset.ready = 'true';
  syncReplay();
  status.textContent = startMessage ?? L.running(bars.length, catalog.length, families.size);
} catch (err) {
  status.textContent = L.failed(err);
  console.error(err);
}
