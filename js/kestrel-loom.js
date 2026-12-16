/**
 * Ergonomische Hülle um die WASM-Fassade.
 *
 * `WasmChart` exportiert 86 flache Methoden — das ist die Form, die
 * `wasm-bindgen` gut kann: Gruppierung auf Rust-Seite bräuchte je Bereich einen
 * eigenen exportierten Typ mit `Rc<RefCell<…>>` auf denselben Zustand, also
 * Laufzeit-Borrow-Prüfung für einen rein kosmetischen Gewinn.
 *
 * Deshalb liegt die Gruppierung hier, in einer dünnen JS-Schicht. Sie nimmt
 * zugleich den Kram ab, den sonst jeder Aufrufer selbst schreibt:
 *
 * - Canvas-Größe samt `devicePixelRatio`, inklusive `ResizeObserver`
 * - Maus-, Touch- und Tastaturereignisse
 * - eine Zeichenschleife, die nur rendert, wenn sich etwas geändert hat
 * - JSON hin und zurück (die Fassade tauscht Strings aus)
 * - `BigInt` für Zeitstempel (i64 kommt als BigInt in JavaScript an)
 *
 * Die flache API bleibt über `chart.raw` erreichbar — diese Hülle versteckt
 * nichts, sie ordnet nur.
 */

import init, { WasmChart, renderSvg } from '../pkg/kestrel_loom_wasm.js';

/** Sekunden-Zeitstempel in das BigInt, das die WASM-Grenze erwartet. */
const t = (time) => BigInt(Math.trunc(Number(time)));

const parse = (json, fallback) => {
  try {
    return JSON.parse(json);
  } catch {
    return fallback;
  }
};

/** JSON für die WASM-Grenze; Zeitstempel dürfen BigInt sein. */
const toJson = (value) =>
  JSON.stringify(value, (_key, v) => (typeof v === 'bigint' ? Number(v) : v));

/** Dauer eines Zeitrahmens in Sekunden (für das Verknüpfen von Charts). */
const TIMEFRAME_SECS = {
  '1s': 1, '5s': 5, '15s': 15, '30s': 30, '1m': 60, '5m': 300, '15m': 900, '30m': 1800,
  '1h': 3600, '2h': 7200, '4h': 14400, '6h': 21600, '12h': 43200,
  '1d': 86400, '1w': 604800, '1M': 2592000,
};
const secsOf = (timeframe) => TIMEFRAME_SECS[timeframe] ?? 300;

/**
 * Der Zeitpunkt, den eine Bar für einen Chart anderen Zeitrahmens bedeutet: ihre Mitte.
 * Eine Bar beginnt bei `time` und dauert einen Zeitrahmen; die Gegenseite nimmt die Bar,
 * die diesen Zeitpunkt enthält.
 */
export function linkTime(time, fromTimeframe) {
  return Math.trunc(Number(time)) + Math.floor(secsOf(fromTimeframe) / 2);
}

/**
 * Das sichtbare Zeitfenster `[start, end]` eines Charts, übersetzt für einen anderen
 * Zeitrahmen. Die Ränder eines Fensters liegen auf Bar-Mitten (Index ± ½); die Mitte einer
 * Bar liegt eine halbe Bar nach ihrem Beginn — bei zwei Zeitrahmen verschiebt sich das
 * Fenster um die halbe Differenz, sonst wäre die Ansicht um bis zu eine halbe Bar versetzt.
 */
export function linkRange([start, end], fromTimeframe, toTimeframe) {
  const shift = Math.round((secsOf(fromTimeframe) - secsOf(toTimeframe)) / 2);
  return [Math.trunc(Number(start)) + shift, Math.trunc(Number(end)) + shift];
}

const sameRange = (a, b) => a && b && a[0] === b[0] && a[1] === b[1];

/**
 * Die Verknüpfung von Charts ohne Browser und ohne WASM — eine Tabelle von Gruppen mit
 * Mitgliedern `{ timeframe(), range, setCrosshair(time|null), getRange(), setRange([s, e]) }`.
 * Das Fadenkreuz geht an alle anderen der Gruppe, das Zeitfenster an alle anderen mit
 * `range: true`. Ein Mitglied merkt sich sein zuletzt bekanntes Fenster (`lastRange`):
 * was ihm ein anderes gesetzt hat, zählt nicht als eigene Änderung, also gibt es kein Echo.
 */
export function createLinkHub() {
  const groups = new Map();
  const peers = (member) =>
    [...(groups.get(member.group) ?? [])].filter((other) => other !== member);
  return {
    /** Nimmt `member` in `group` auf (und holt es aus einer anderen). */
    join(group, member) {
      this.leave(member);
      member.group = group;
      if (!groups.has(group)) groups.set(group, new Set());
      // Die Gruppe hat schon ein Zeitfenster: das neue Mitglied übernimmt es.
      const adopted = member.range ? [...groups.get(group)].find((o) => o.range) : null;
      const range = adopted?.getRange();
      if (range) member.setRange(linkRange(range, adopted.timeframe(), member.timeframe()));
      groups.get(group).add(member);
      member.lastRange = member.range ? member.getRange() : null;
    },
    leave(member) {
      const group = member.group;
      if (group === undefined) return;
      const others = peers(member);
      groups.get(group)?.delete(member);
      if (groups.get(group)?.size === 0) groups.delete(group);
      member.group = undefined;
      for (const other of others) other.setCrosshair(null);
    },
    /** Das Fadenkreuz von `member` steht auf `time` (Beginn einer Bar) oder ist weg (`null`). */
    crosshair(member, time) {
      const mapped = time === null || time === undefined ? null : linkTime(time, member.timeframe());
      for (const other of peers(member)) other.setCrosshair(mapped);
    },
    /** `member` hat vielleicht sein Zeitfenster geändert; gibt `true`, wenn es weitergereicht wurde. */
    range(member) {
      if (!member.range || member.group === undefined) return false;
      const range = member.getRange();
      if (!range || sameRange(range, member.lastRange)) return false;
      member.lastRange = range;
      for (const other of peers(member).filter((o) => o.range)) {
        const mapped = linkRange(range, member.timeframe(), other.timeframe());
        if (sameRange(mapped, other.getRange())) continue;
        other.setRange(mapped);
        other.lastRange = other.getRange();
      }
      return true;
    },
  };
}

const linkHub = createLinkHub();

/**
 * Bilder ohne Canvas: eine Beschreibung geht hinein, ein SVG-Dokument kommt heraus.
 * Läuft in Node, Workern und Browsern.
 */
export const snapshot = {
  /**
   * Rendert eine Chart-Beschreibung als SVG-String.
   *
   * @param {object} spec  `{ candles, timeframe?, theme?, palette?, candleStyle?,
   *   showVolume?, showGrid?, showLastPrice?, showScrollbar?, logScale?,
   *   timezoneOffsetMinutes?, indicators?, markers?, priceLines?, regime?, scoreStrip?,
   *   htf?, tools?, visible?, presentation?, candleWidth?, timeLabels?, reveal?, zones?,
   *   focus?, callouts?, source?, numberFormat? }` —
   *   `presentation: { scale?, fontFamily?, quiet? }` vergrößert das ganze Bild gleichmäßig
   *   und beruhigt es für Videos; `reveal: { from?, to? }` zeichnet nur einen Teil der Reihe
   *   — Felder und Formate siehe `docs/guides/snapshots.md`
   * @param {object} [opts]
   * @param {number} [opts.width=800]
   * @param {number} [opts.height=450]
   * @param {*} [opts.wasm]  an `init` weitergereicht (URL, Bytes oder `WebAssembly.Module`) —
   *   nötig dort, wo das Paket seine `.wasm`-Datei nicht selbst per URL laden kann
   * @returns {Promise<string>}
   */
  async svg(spec, { width = 800, height = 450, wasm } = {}) {
    await init(wasm === undefined ? undefined : { module_or_path: wasm });
    return renderSvg(toJson(spec), width, height);
  },
};

/**
 * Baut einen Chart auf dem gegebenen Canvas.
 *
 * @param {HTMLCanvasElement} canvas
 * @param {object} [options]
 * @param {string} [options.timeframe='5m']
 * @param {boolean} [options.dark=true]
 * @param {object} [options.palette]  eigene Farben als Hex (`#rrggbb[aa]`):
 *   `bg`, `grid`, `text`, `up`, `down`, `line`, `crosshair`, `unchanged`; Fehlendes
 *   bleibt beim Theme
 * @param {boolean} [options.autoResize=true]  ResizeObserver anhängen
 * @param {boolean} [options.autoInput=true]   Maus/Touch/Tastatur verdrahten
 * @param {boolean} [options.autoRender=true]  Zeichenschleife starten
 * @param {'chart'|'page'} [options.wheel='chart']  Wem das Rad über dem Plot gehört.
 *   `'chart'`: jedes Rad-Ereignis — senkrechtes Wischen und Pinch zoomen die Zeit,
 *   waagrechtes Wischen verschiebt, die Seite scrollt über dem Chart nicht. `'page'`
 *   für Seiten, die scrollen: nur ⌘/Strg, Pinch und waagrechtes Wischen gehören dem
 *   Chart, senkrechtes Wischen scrollt die Seite. Auf den Achsen verbraucht der Chart
 *   das Rad in beiden Modi (Preisachse: Preis skalieren, Zeitachse: Zeit skalieren).
 * @param {boolean|object} [options.a11y=true]  Zugänglichkeit aus dem Chart-Zustand: der
 *   Canvas bekommt `role="img"`, ein `aria-label` mit einer Zeile Zusammenfassung und ein
 *   `aria-describedby` auf ein visuell verstecktes Element mit der ausführlichen
 *   Beschreibung (`describe()`). Aktualisiert wird entprellt, nachdem sich die Ansicht
 *   beruhigt hat — nie je Frame. `false` schaltet es ab. Als Objekt:
 *   `{ lang?: 'en'|'de', instrument?: string, table?: boolean | { maxRows?: number } }`;
 *   `table` legt zusätzlich eine versteckte Datentabelle der sichtbaren Bars an
 *   (Standard `maxRows` 50). `lang` folgt sonst `<html lang>`, Standard `'en'`.
 */
export async function createChart(canvas, options = {}) {
  const {
    timeframe = '5m',
    dark = true,
    palette,
    autoResize = true,
    autoInput = true,
    autoRender = true,
    wheel = 'chart',
    a11y = true,
  } = options;

  await init();

  // Die Layout-Größe des Canvas in CSS-Pixeln. Nicht `getBoundingClientRect()`: das
  // liefert die Größe nach CSS-Transformationen — in einem Container, der gerade mit
  // `scale()` einblendet oder verkleinert, wäre der Chart zu klein, und das Ende der
  // Animation meldet der ResizeObserver nicht (die Layout-Größe ändert sich nie).
  // Mit Beobachter-Eintrag zählt dessen Inhaltsbox (auch Bruchteile), sonst `clientWidth`.
  const layoutSize = (entry) => {
    const box = entry?.contentBoxSize;
    const size = Array.isArray(box) ? box[0] : box;
    if (size && size.inlineSize > 0) return [size.inlineSize, size.blockSize];
    return [canvas.clientWidth, canvas.clientHeight];
  };
  const [initialWidth, initialHeight] = layoutSize();
  const chart = new WasmChart(initialWidth || canvas.width, initialHeight || canvas.height, timeframe);

  // Zustand der Zeichenschleife (unten); hier oben, weil `applySize` sie schon
  // beim Einrichten weckt.
  let frame = null;
  let running = false;

  const applySize = (entry) => {
    // Auf ganze CSS-Pixel runden: die Fassade nimmt ganze Zahlen und schnitte sonst
    // den Bruchteil ab, sodass der Canvas einen Streifen kleiner als sein Platz wäre.
    const [width, height] = layoutSize(entry).map(Math.round);
    if (width < 1 || height < 1) return;
    // Vor dem Anhängen des Canvas legt nur der Zustand die Maße fest; danach setzt
    // der Renderer die Pixelgröße selbst, mit dem aktuellen Pixelverhältnis.
    // Beides hier zu tun, leerte den Canvas zweimal je Größenwechsel.
    // resize() markiert den Zustand als verändert.
    if (!attached) {
      const dpr = window.devicePixelRatio || 1;
      canvas.width = Math.round(width * dpr);
      canvas.height = Math.round(height * dpr);
    }
    chart.resize(width, height);
    wake();
  };

  let attached = false;

  applySize();
  chart.attachCanvas(canvas);
  attached = true;
  chart.setTheme(dark);
  if (palette) chart.setPalette(JSON.stringify(palette));
  chart.setWheelMode(wheel);

  const teardown = [];

  // Fadenkreuz-Beobachter: gemeldet wird, wenn sich die Bar unter dem Fadenkreuz ändert
  // oder es den Chart verlässt — nicht bei jedem Pixel.
  const crosshairListeners = new Set();
  let crosshairBar; // `undefined` = noch nichts gemeldet, `null` = nicht auf einer Bar
  const valuesAt = (time) => {
    const r = parse(chart.getValuesAt(time === undefined ? undefined : t(time)), null);
    return r ?? { time: null, crosshair: false, bar: null, indicators: [] };
  };
  function notifyCrosshair() {
    if (crosshairListeners.size === 0) return;
    const at = chart.getCrosshairBarTime();
    const bar = at === undefined ? null : Number(at);
    if (bar === crosshairBar) return;
    crosshairBar = bar;
    const r = valuesAt();
    const event = {
      time: r.crosshair ? r.time : null,
      bar: r.crosshair ? r.bar : null,
      indicators: r.indicators,
      scoreStrip: r.scoreStrip ?? null,
      regime: r.regime ?? null,
    };
    for (const cb of [...crosshairListeners]) cb(event);
  }

  // Beobachter der Zeichnungen: `onToolsChange` meldet jede Änderung (Setzen, Ziehen,
  // Löschen, Rückgängig, Wiederholen, Leeren), `onTextRequest` einen gesetzten
  // Textanker, der auf seine Beschriftung wartet. Der Kern zählt die Änderungen;
  // hier wird nur verglichen, nicht gefragt.
  const toolsListeners = new Set();
  const textListeners = new Set();
  let toolsRevision = chart.getToolsRevision();
  let textPending = false;
  function notifyTools() {
    const revision = chart.getToolsRevision();
    if (revision !== toolsRevision) {
      toolsRevision = revision;
      if (toolsListeners.size > 0) {
        const tools = parse(chart.getTools(), []);
        for (const cb of [...toolsListeners]) cb(tools);
      }
    }
    const pending = chart.hasPendingText();
    if (pending !== textPending) {
      textPending = pending;
      if (pending && textListeners.size > 0) {
        const at = parse(chart.getPendingText(), null);
        for (const cb of [...textListeners]) {
          // Eine Antwort (commitText, cancelText) erledigt die Anfrage für alle.
          if (!chart.hasPendingText()) break;
          cb(at);
        }
      }
    }
  }

  // Replay: Zustand und Ablauf liegen im Kern; der Takt fürs Abspielen gehört der Hülle.
  // Der Kern zählt die Änderungen, hier wird nur verglichen. Die Abspielschleife hängt an
  // einem eigenen `requestAnimationFrame` und existiert nur, solange `play` läuft — im
  // Leerlauf ist sie weg, und die Zeichenschleife schläft weiter.
  const replayListeners = new Set();
  let replayRevision = chart.getReplayRevision();
  let playback = null; // { rate, last, carry, id }
  const replayState = () => ({
    ...parse(chart.getReplayState(), { active: false, index: 0, time: null, total: 0 }),
    playing: playback !== null,
  });
  function emitReplay() {
    if (replayListeners.size === 0) return;
    const state = replayState();
    for (const cb of [...replayListeners]) cb(state);
  }
  function stopPlayback() {
    if (!playback) return false;
    cancelAnimationFrame(playback.id);
    playback = null;
    return true;
  }
  function notifyReplay() {
    const revision = chart.getReplayRevision();
    if (revision === replayRevision) return;
    replayRevision = revision;
    // Ein Ende von außen (neue Daten) oder am Ende der Serie hält das Abspielen an.
    const info = parse(chart.getReplayState(), { active: false });
    if (playback && (!info.active || info.index >= info.total - 1)) stopPlayback();
    emitReplay();
  }
  const pump = (now) => {
    if (!playback) return;
    playback.carry += ((now - playback.last) * playback.rate) / 1000;
    playback.last = now;
    const n = Math.floor(playback.carry);
    if (n >= 1) {
      playback.carry -= n;
      chart.replayStep(n);
      settle();
      wake();
      if (!playback) return;
    }
    playback.id = requestAnimationFrame(pump);
  };

  // Beobachter der Preislinien: ein Ziehen meldet `{ id, price, phase }` (`'move'`
  // laufend, `'end'` beim Loslassen). Der Kern sammelt die Meldungen; hier werden sie
  // nur abgeholt.
  const priceLineListeners = new Set();
  function notifyPriceLines() {
    const json = chart.takePriceLineEvents();
    if (json === '[]' || priceLineListeners.size === 0) return;
    for (const event of parse(json, [])) {
      for (const cb of [...priceLineListeners]) cb(event);
    }
  }

  // Cursor-Form unter dem Zeiger: Größenänderung an Trennlinien, Greifhand an
  // Zeitleiste und Ankern, Fadenkreuz bei bereitliegendem Werkzeug. Nach jeder
  // Eingabe und jedem API-Aufruf neu gelesen, damit `tools.arm()` sie auch ohne
  // Mausbewegung ändert.
  let pointer = null;
  function refreshCursor() {
    if (autoInput && pointer) canvas.style.cursor = chart.cursorAt(...pointer);
  }
  // Was nach jeder Eingabe und jedem Aufruf nachzuziehen ist.
  function settle() {
    notifyTools();
    notifyPriceLines();
    notifyReplay();
    notifyRange();
    refreshCursor();
  }

  // Verknüpfung mit anderen Charts (`link`): Fadenkreuz und Zeitfenster gehen über den
  // gemeinsamen `linkHub`. Das Fenster wird nur gelesen, solange es verknüpft ist — zwei
  // Zahlen je Aufruf, kein JSON.
  let linkMember = null;
  const linkCrosshair = (event) => linkHub.crosshair(linkMember, event.time);
  function notifyRange() {
    if (linkMember?.range) linkHub.range(linkMember);
  }

  // Jede Eingabe kann den Zustand ändern: danach einen Frame anfordern. `wake` ist
  // erst weiter unten definiert, wird aber erst beim Ereignis gerufen.
  const on = (target, type, handler, opts) => {
    const wrapped = (e) => {
      handler(e);
      notifyCrosshair();
      settle();
      wake();
    };
    target.addEventListener(type, wrapped, opts);
    teardown.push(() => target.removeEventListener(type, wrapped, opts));
  };
  const local = (e) => {
    const r = canvas.getBoundingClientRect();
    // Unter einer CSS-Transformation (`scale`) ist das Rechteck kleiner oder größer
    // als die Layout-Größe, in der der Chart rechnet.
    const kx = r.width > 0 && canvas.clientWidth > 0 ? canvas.clientWidth / r.width : 1;
    const ky = r.height > 0 && canvas.clientHeight > 0 ? canvas.clientHeight / r.height : 1;
    return [(e.clientX - r.left) * kx, (e.clientY - r.top) * ky];
  };
  const distance = (a, b) => Math.hypot(a.clientX - b.clientX, a.clientY - b.clientY);
  const midpoint = (a, b) => ({
    clientX: (a.clientX + b.clientX) / 2,
    clientY: (a.clientY + b.clientY) / 2,
  });

  if (autoInput) {
    on(canvas, 'mousedown', (e) => chart.onMouseDown(...local(e), e.button));
    on(canvas, 'mousemove', (e) => {
      const [x, y] = local(e);
      pointer = [x, y];
      chart.onMouseMove(x, y);
    });
    on(window, 'mouseup', (e) => chart.onMouseUp(...local(e), e.button));
    on(canvas, 'mouseleave', () => {
      pointer = null;
      chart.onMouseLeave();
    });
    on(canvas, 'dblclick', (e) => chart.onDoubleClick(...local(e)));
    // Der Kern entscheidet nach Zone und Modus, ob der Chart das Rad-Ereignis
    // verbraucht (`onWheel` gibt `true`). Nur dann wird die Seite am Scrollen
    // gehindert — im Modus `'page'` bleibt senkrechtes Wischen über dem Plot bei
    // der Seite. Vollständig durchreichen: erst aus deltaX, ctrlKey, deltaMode und
    // Zeitstempel zusammen lässt sich Trackpad von Mausrad unterscheiden. ⌘ zählt
    // wie Strg: Zoom.
    on(
      canvas,
      'wheel',
      (e) => {
        const consumed = chart.onWheel(
          ...local(e),
          e.deltaX,
          e.deltaY,
          e.ctrlKey || e.metaKey,
          e.deltaMode,
          e.timeStamp,
        );
        if (consumed) e.preventDefault();
      },
      { passive: false },
    );

    // Zwei Finger sind eine Pinch-Geste, ein Finger verschiebt. Der Browser
    // liefert für Touch keinen Zoomfaktor, also wird die Fingerdistanz selbst
    // ins Verhältnis gesetzt.
    let pinchDistance = null;
    on(canvas, 'touchstart', (e) => {
      if (e.touches.length >= 2) {
        pinchDistance = distance(e.touches[0], e.touches[1]);
        return;
      }
      const touch = e.touches[0];
      if (touch) chart.onTouchStart(...local(touch), e.timeStamp);
    });
    on(canvas, 'touchmove', (e) => {
      if (e.touches.length >= 2) {
        const next = distance(e.touches[0], e.touches[1]);
        if (pinchDistance) {
          chart.onTouchPinch(
            ...local(midpoint(e.touches[0], e.touches[1])),
            next / pinchDistance,
            e.timeStamp,
          );
        }
        pinchDistance = next;
        return;
      }
      pinchDistance = null;
      const touch = e.touches[0];
      if (touch) chart.onTouchMove(...local(touch), e.timeStamp);
    });
    on(canvas, 'touchend', (e) => {
      if (e.touches.length === 0) pinchDistance = null;
      const touch = e.changedTouches[0];
      if (touch) chart.onTouchEnd(...local(touch), e.timeStamp);
    });
    // Tasten gelten nur, solange der Chart den Fokus hat. Am Fenster hängend
    // verschoben die Pfeiltasten den Chart auch beim Tippen in einem Eingabefeld.
    if (!canvas.hasAttribute('tabindex')) canvas.tabIndex = 0;
    // Kein `outline: none`: wer mit der Tastatur auf den Chart kommt, muss den Fokus sehen
    // (`:focus-visible` zeigt ihn nicht nach einem Mausklick).
    const chartKeys = new Set([
      'ArrowLeft', 'ArrowRight', 'ArrowUp', 'ArrowDown', '+', '=', '-', '_', 'Home', 'h',
      // Werkzeuge: Esc bricht das Setzen ab, Entf löscht die Auswahl.
      'Escape', 'Delete', 'Backspace',
    ]);
    on(canvas, 'keydown', (e) => {
      if (e.metaKey || e.ctrlKey || e.altKey || !chartKeys.has(e.key)) return;
      e.preventDefault();
      chart.onKeyDown(e.key);
    });
  }

  let observer = null;
  if (autoResize && typeof ResizeObserver !== 'undefined') {
    observer = new ResizeObserver((entries) => applySize(entries[entries.length - 1]));
    observer.observe(canvas);
    teardown.push(() => observer.disconnect());
  }

  // Das Pixelverhältnis ändert sich, wenn das Fenster auf einen anderen Bildschirm
  // wechselt oder der Nutzer zoomt — die Größe in CSS-Pixeln bleibt dabei gleich,
  // der ResizeObserver meldet also nichts, und der Chart wäre unscharf.
  if (autoResize && typeof matchMedia === 'function') {
    let query = null;
    const onRatioChange = () => {
      applySize();
      watchRatio();
    };
    const watchRatio = () => {
      query = matchMedia(`(resolution: ${window.devicePixelRatio}dppx)`);
      query.addEventListener('change', onRatioChange, { once: true });
    };
    watchRatio();
    teardown.push(() => query.removeEventListener('change', onRatioChange));
  }

  // Die Schleife läuft nur, solange es etwas zu tun gibt: nach einer Eingabe oder
  // einem API-Aufruf ein Frame, während eines Nachlaufs so lange, wie er sich
  // bewegt. Ein unberührter Chart fordert keine Frames an.
  // Zugänglichkeit: Text und Tabelle kommen aus dem Kern, nicht aus dem DOM. Geschrieben
  // wird entprellt, erst wenn die Ansicht zur Ruhe gekommen ist, und nur, wenn sich der
  // Text geändert hat — die Schleife schläft dabei weiter, es gibt keinen Zeitgeber im
  // Leerlauf, nur einen einzelnen nach dem letzten gezeichneten Frame.
  const A11Y_DELAY_MS = 400;
  const a11yOptions = {
    enabled: a11y !== false,
    lang: undefined,
    instrument: undefined,
    table: false,
    maxRows: 50,
    ...(a11y && typeof a11y === 'object' ? a11y : {}),
  };
  let a11yTimer = null;
  let a11yNodes = null; // { box, summary, table, previous }
  let a11yLast = '';
  const a11yLang = (lang) => {
    const tag = (lang ?? a11yOptions.lang ?? document.documentElement.lang ?? '')
      .toString()
      .toLowerCase();
    return tag.startsWith('de') ? 'de' : 'en';
  };
  const describeText = ({ lang, instrument, short = false } = {}) =>
    chart.getDescription(a11yLang(lang), instrument ?? a11yOptions.instrument ?? undefined, short);
  const tableData = ({ maxRows, lang } = {}) =>
    parse(chart.getDataTable(Math.max(0, Math.trunc(maxRows ?? a11yOptions.maxRows)), a11yLang(lang)), {
      columns: [],
      rows: [],
      total: 0,
      truncated: false,
    });
  function a11yAttach() {
    if (!a11yOptions.enabled || a11yNodes) return;
    const id = `kestrel-loom-desc-${Math.random().toString(36).slice(2, 8)}`;
    const box = document.createElement('div');
    // Visuell versteckt, für Hilfstechnik lesbar. Über das CSSOM gesetzt: ein
    // `style`-Attribut verböte eine strenge CSP.
    box.style.cssText =
      'position:absolute;width:1px;height:1px;margin:-1px;padding:0;overflow:hidden;clip:rect(0 0 0 0);clip-path:inset(50%);white-space:nowrap;border:0';
    const summary = document.createElement('p');
    summary.id = id;
    box.append(summary);
    let table = null;
    if (a11yOptions.table) {
      table = document.createElement('table');
      box.append(table);
    }
    canvas.after(box);
    a11yNodes = {
      box,
      summary,
      table,
      previous: {
        role: canvas.getAttribute('role'),
        label: canvas.getAttribute('aria-label'),
        describedby: canvas.getAttribute('aria-describedby'),
      },
    };
    canvas.setAttribute('role', 'img');
    canvas.setAttribute('aria-describedby', id);
  }
  function a11yDetach() {
    clearTimeout(a11yTimer);
    a11yTimer = null;
    if (!a11yNodes) return;
    const { box, previous } = a11yNodes;
    box.remove();
    for (const [name, value] of [
      ['role', previous.role],
      ['aria-label', previous.label],
      ['aria-describedby', previous.describedby],
    ]) {
      if (value === null) canvas.removeAttribute(name);
      else canvas.setAttribute(name, value);
    }
    a11yNodes = null;
    a11yLast = '';
  }
  function a11yRefresh() {
    a11yTimer = null;
    if (!a11yNodes) return;
    const label = describeText({ short: true });
    const text = describeText();
    const table = a11yNodes.table ? tableData() : null;
    const signature = `${label}\n${text}\n${table ? JSON.stringify(table) : ''}`;
    if (signature === a11yLast) return;
    a11yLast = signature;
    canvas.setAttribute('aria-label', label);
    a11yNodes.summary.textContent = text;
    if (table) {
      const el = a11yNodes.table;
      const caption = document.createElement('caption');
      caption.textContent = table.truncated
        ? a11yLang() === 'de'
          ? `Sichtbare Bars (die jüngsten ${table.rows.length} von ${table.total})`
          : `Visible bars (the latest ${table.rows.length} of ${table.total})`
        : a11yLang() === 'de'
          ? 'Sichtbare Bars'
          : 'Visible bars';
      const head = document.createElement('tr');
      for (const column of table.columns) {
        const th = document.createElement('th');
        th.scope = 'col';
        th.textContent = column;
        head.append(th);
      }
      const thead = document.createElement('thead');
      thead.append(head);
      const tbody = document.createElement('tbody');
      for (const cells of table.rows) {
        const tr = document.createElement('tr');
        cells.forEach((cell, i) => {
          const td = document.createElement(i === 0 ? 'th' : 'td');
          if (i === 0) td.scope = 'row';
          td.textContent = cell;
          tr.append(td);
        });
        tbody.append(tr);
      }
      el.replaceChildren(caption, thead, tbody);
    }
  }
  function scheduleA11y() {
    if (!a11yNodes) return;
    clearTimeout(a11yTimer);
    a11yTimer = setTimeout(a11yRefresh, A11Y_DELAY_MS);
  }
  a11yAttach();
  teardown.push(a11yDetach);

  const draw = () => {
    chart.render();
    scheduleA11y();
  };
  const loop = () => {
    frame = null;
    if (!running) return;
    // Nachlauf nach einer Wischgeste fortschreiben; markiert den Zustand als
    // verändert, solange er sich bewegt.
    const moving = chart.tick(performance.now());
    notifyRange();
    if (chart.isDirty()) draw();
    if (moving) frame = requestAnimationFrame(loop);
  };
  function wake() {
    if (running && frame === null) frame = requestAnimationFrame(loop);
  }
  if (autoRender) {
    running = true;
    wake();
    scheduleA11y();
  } else {
    draw();
  }

  // Nach jedem Aufruf über die Hülle oder `raw` einen Frame anfordern; die
  // Schleife zeichnet nur, wenn der Aufruf den Zustand wirklich verändert hat.
  const waking = (fn) => (...args) => {
    const result = fn(...args);
    settle();
    wake();
    return result;
  };
  // Reine Abfragen ändern nichts: sie wecken die Schleife nicht. Für `raw` gilt die
  // Namenskonvention der Fassade (`get…`, `is…`, `has…`); für die Gruppen eine
  // ausdrückliche Liste (`getters`, unten) — Funktionen, die lesen oder schreiben,
  // je nach Argument (`view.timeframe`, `view.logScale`), bleiben wach.
  const rawGetter = /^(get|is|has)[A-Z]/;
  const raw = new Proxy(chart, {
    get(target, key) {
      const value = target[key];
      if (typeof value !== 'function') return value;
      const bound = value.bind(target);
      return rawGetter.test(String(key)) ? bound : waking(bound);
    },
  });
  const api = {
    /** Die flache WASM-Fassade, falls etwas fehlt. */
    raw,

    /** Sofort zeichnen, unabhängig von der Schleife. */
    render: draw,

    data: {
      set: (candles) => chart.setCandles(JSON.stringify(candles)),
      append: (candles) => chart.appendCandles(JSON.stringify(candles)),
      add: (c) => chart.addCandle(t(c.time), c.o, c.h, c.l, c.c, c.v),
      updateLast: (c) => chart.updateRunningCandle(JSON.stringify(c)),
      all: () => parse(chart.getCandles(), []),
      at: (x, y) => chart.getCandleAtPosition(x, y),
      ohlcText: () => chart.getOHLCFormatted(),
    },

    view: {
      fit: () => chart.fitToData(),
      resize: () => applySize(),
      theme: (isDark) => chart.setTheme(isDark),
      // Eigene Farben zur Laufzeit; stellt `theme()` danach wieder auf Standard.
      palette: (colors) => chart.setPalette(JSON.stringify(colors)),
      /** Schriftfamilie aller Beschriftungen (CSS); ohne Angabe wieder die Standardschrift. */
      font: (family) => chart.setFontFamily(family ?? undefined),
      /**
       * Erklärbild: `{ zones?, focus?, callouts?, source? }` wie in der Snapshot-Beschreibung;
       * `explain(null)` entfernt alles.
       */
      explain: (layer) => chart.setPresentationLayer(JSON.stringify(layer ?? {})),
      /** Dezimalkomma an Achsen und Marken ein- oder ausschalten. */
      decimalComma: (on) => chart.setDecimalComma(!!on),
      /** Zeitachse `'iso'` (Standard) oder `'de'`. */
      timeLabels: (name) => chart.setTimeLabels(name),
      /**
       * Aufbau: nur Bars `from` … `to` (Bar-Indizes, auch gebrochen) zeichnen, Achsen
       * stehen still. `reveal({ to: n })` baut von links auf, `reveal({ from: n })` von
       * rechts; `reveal(null)` zeigt wieder alles.
       */
      reveal: (range) => chart.setReveal(range?.from ?? NaN, range?.to ?? NaN),
      info: () => parse(chart.getViewportInfo(), null),
      /** Zeitrahmen lesen oder wechseln (`'1m'`, `'5m'`, `'1h'`, …); danach `data.set` mit seinen Kerzen. */
      timeframe: (tf) => (tf === undefined ? chart.getTimeframe() : chart.setTimeframe(tf)),
      crosshair: () => chart.getCrosshairInfo(),
      logScale: (on) => (on === undefined ? chart.isLogScale() : chart.setLogScale(on)),
      priceLocked: (on) => (on === undefined ? chart.isPriceLocked() : chart.setPriceLocked(on)),
      scaleMode: (mode) => (mode === undefined ? chart.getScaleMode() : chart.setScaleMode(mode)),
      barSpacing: (px) => (px === undefined ? chart.getBarSpacing() : chart.setBarSpacing(px)),
      barWidthRatio: (ratio) => chart.setBarWidthRatio(ratio),
      /**
       * Preisformat des Instruments: `{ decimals?, tickSize? }`. `decimals` sind die
       * Nachkommastellen aller Preisbeschriftungen (Achse, Fadenkreuz, letzter Kurs,
       * Preislinien), `tickSize` die kleinste Preisstufe (z. B. `0.25` bei Futures):
       * Marken und Fadenkreuz rasten auf Vielfache, die Stellen ergeben sich daraus,
       * wenn `decimals` fehlt. `null` (oder `{}`) ist automatisch: die Achse folgt dem
       * Markenabstand, Fadenkreuz, letzter Kurs und Preislinien den Stellen, die die
       * geladenen Kurse haben (höchstens 8). Ohne Argument das gesetzte Format oder
       * `null`. Ein ungültiges Format wirft, das alte bleibt.
       */
      priceFormat: (format) =>
        format === undefined
          ? parse(chart.getPriceFormat(), null)
          : chart.setPriceFormat(JSON.stringify(format)),
      timezone: (offsetMinutes) =>
        offsetMinutes === undefined
          ? chart.getTimezoneOffset()
          : chart.setTimezone(offsetMinutes),
      sessions: (sessions) => chart.setSessions(JSON.stringify(sessions)),
      showSessions: (on) => chart.setShowSessions(on),
      resetPriceScale: () => chart.resetPriceScale(),
      resetTimeScale: () => chart.resetTimeScale(),
      /** Leerraum rechts vom letzten Bar, in Bars — Platz für Werkzeuge in die Zukunft. */
      rightOffset: (bars) =>
        bars === undefined ? chart.getRightOffset() : chart.setRightOffset(bars),
      /**
       * Zeitleiste am unteren Rand: Griff ziehen verschiebt, Griffränder zoomen,
       * ein Klick daneben blättert um eine Bildbreite.
       */
      scrollbar: (on) =>
        on === undefined ? chart.getShowScrollbar() : chart.setShowScrollbar(on),
      /** Letzter Schlusskurs als gestrichelte Linie mit Marke an der Preisachse. Standard: an. */
      lastPrice: (on) =>
        on === undefined ? chart.getShowLastPrice() : chart.setShowLastPrice(on),
      /**
       * Volumen unten in der Preis-Pane. Standard: aus. Der Chart weiß nicht, ob die
       * Quelle echtes Börsenvolumen liefert — das entscheidet der Aufrufer.
       */
      volume: (on) => (on === undefined ? chart.getShowVolume() : chart.setShowVolume(on)),
      /** Bildschirm-x eines Zeitstempels — für eigene Marker über dem Chart. */
      timeToX: (time) => chart.timeToX(t(time)),
      /** Zeitstempel an einer Bildschirmposition. */
      xToTime: (x) => chart.xToTime(x),
    },

    style: {
      set: (style) => chart.setCandleStyle(style),
      renkoBrick: (size) => chart.setRenkoBrickSize(size),
    },

    indicators: {
      /** Namen aller Indikatoren aus `kestrel-chartkit`. */
      available: () => parse(WasmChart.availableIndicators(), []),
      /**
       * Katalog mit Familie, Beschreibung, Platz (`overlay`/`pane`) und Zahlenparametern
       * (`{ name, meaning, default, min, max, integer }`) — für eigene Auswahllisten.
       */
      catalog: () => parse(WasmChart.indicatorCatalog(), []),
      /** Eigenes Pane (`true`) oder Overlay auf dem Preis (`false`)? */
      hasOwnPane: (name) => WasmChart.indicatorHasOwnPane(name),
      /**
       * Legt eine Instanz an und gibt ihre ID zurück (auch für ein Overlay). Derselbe
       * Indikator darf mehrfach liegen: `pane-ema`, `pane-ema-2`, … Mit `{ id }` eine eigene
       * ID; gibt es sie schon, wird diese Instanz ersetzt.
       */
      add: (name, params = {}, { id } = {}) =>
        id === undefined
          ? chart.addIndicatorPane(name, JSON.stringify(params))
          : chart.addIndicatorInstance(name, JSON.stringify(params), id),
      /** Entfernt eine Instanz über ihre ID. */
      remove: (id) => chart.removePane(id),
      /**
       * Blendet eine Instanz aus (`false`) oder ein (`true`); `true`, wenn es die ID gibt.
       * Ausgeblendet wird sie nicht gezeichnet, belegt keine Höhe, zählt nicht für die
       * Autoskalierung und fehlt in `valuesAt`, im Fadenkreuz und in der Beschreibung. Sie
       * rechnet weiter; Einblenden wirkt sofort. Gelesen wird `visible` in `lines()`.
       */
      visible: (id, on) => chart.setIndicatorVisible(id, on !== false),
      /** Deckkraft der Linien einer Instanz (0–1); `true`, wenn es die ID gibt. */
      opacity: (id, value) => chart.setIndicatorOpacity(id, Number(value)),
      /**
       * Verschiebt eine Instanz an die Stelle `toIndex` der Liste aus `lines()` (0 = erste,
       * zu große Werte = ans Ende); `true`, wenn es die ID gibt. Bei Overlays ist das die
       * Zeichenreihenfolge (später liegt oben), bei eigenen Panes die senkrechte Reihenfolge.
       * Farben bleiben bei ihrer Instanz.
       */
      move: (id, toIndex) => chart.moveIndicator(id, Math.max(0, Math.trunc(toIndex))),
      height: (id, fraction) => chart.setPaneHeightFraction(id, fraction),
      /** Hauptchart und die sichtbaren eigenen Panes in senkrechter Reihenfolge; ausgeblendete fehlen. */
      layout: () => parse(chart.getPaneLayout(), []),
      /**
       * Alle Indikatoren in der aktuellen Reihenfolge: `[{ id, indicatorId, placement,
       * visible, lines: [{ label, kind, color }] }]` — mit der Farbe, in der die Linien gerade
       * gezeichnet werden, für eine Legende außerhalb des Charts. Nach `view.theme()` neu
       * abfragen.
       */
      lines: () => parse(chart.getIndicatorLines(), []),
      /**
       * Werte aller Instanzen an einer Bar: `[{ id, indicatorId, params, values: [{ label,
       * value, color, kind }] }]`. Ohne `time` die Bar unter dem Fadenkreuz, sonst die
       * letzte; mit `time` (Sekunden) die nächstliegende. Gezeichnete Reihen, gezeichnete
       * Farben; `value` ist `null`, wo die Linie an dieser Bar nichts hat.
       */
      valuesAt: (time) => valuesAt(time).indicators,
      /**
       * Zeichnet die Artefakte der aktiven Indikatoren mit — Zonen, Pivots,
       * Volumenprofile. Sie fallen bei der Berechnung ohnehin an.
       */
      artifacts: (on) => chart.setIndicatorArtifactsEnabled(on !== false),
    },

    /**
     * Replay ohne Blick in die Zukunft. Solange es läuft, kennt der Chart nur die Kerzen
     * bis zum Replay-Punkt (die ganze Serie liegt beiseite): Indikatoren, Marker, Preisachse
     * und Zeitleiste sehen nur die sichtbare Vergangenheit; Zeichnungen bleiben. Die Ansicht
     * folgt der neuesten Bar wie bei Live-Daten. Neue Daten (`data.set`, `data.append`,
     * `data.add`, `data.updateLast`) beenden das Replay; `data.all()` liefert währenddessen
     * nur die sichtbaren Kerzen.
     */
    replay: {
      /**
       * Beginnt bei der Bar, die `fromTime` (Sekunden) enthält. Wirft, wenn es bis dahin
       * keine Kerze gibt. Läuft schon eines, springt es auf den neuen Punkt.
       */
      start: (fromTime) => {
        stopPlayback();
        chart.replayStart(t(fromTime));
      },
      /** `n` Bars weiter; `true`, wenn sich etwas bewegt hat (am Ende der Serie nicht). */
      step: (n = 1) => chart.replayStep(Math.max(1, Math.trunc(n))),
      /** `n` Bars zurück (mindestens eine bleibt); die Indikatoren bauen sich neu auf. */
      back: (n = 1) => chart.replayBack(Math.max(1, Math.trunc(n))),
      /** Spielt mit `barsPerSecond` Bars je Sekunde ab, bis `pause`, `stop` oder das Ende. */
      play: (barsPerSecond = 1) => {
        const rate = Number(barsPerSecond);
        if (!(rate > 0) || !Number.isFinite(rate)) throw new Error('barsPerSecond muss > 0 sein');
        const info = parse(chart.getReplayState(), { active: false });
        if (!info.active) throw new Error('Kein Replay aktiv');
        const wasPlaying = playback !== null;
        stopPlayback();
        if (info.index >= info.total - 1) {
          if (wasPlaying) emitReplay();
          return;
        }
        playback = { rate, last: performance.now(), carry: 0, id: requestAnimationFrame(pump) };
        if (!wasPlaying) emitReplay();
      },
      /** Hält das Abspielen an; der Replay-Punkt bleibt. */
      pause: () => {
        if (stopPlayback()) emitReplay();
      },
      /** Beendet das Replay: ganze Serie und frühere Ansicht kommen zurück. */
      stop: () => {
        const wasPlaying = stopPlayback();
        chart.replayStop();
        // Ohne laufendes Replay ändert sich der Zähler nicht, das Anhalten aber schon.
        if (wasPlaying && chart.getReplayRevision() === replayRevision) emitReplay();
      },
      /** `{ active, playing, index, time, total }` — `index` der neueste sichtbare Bar der ganzen Serie. */
      state: () => replayState(),
    },

    scene: {
      /** Legt eine Chartkit-Szene über den Chart (Objekt oder JSON-String). */
      set: (scene) =>
        chart.setScene(typeof scene === 'string' ? scene : JSON.stringify(scene)),
      /** Entfernt sie wieder. */
      clear: () => chart.setScene(''),
    },

    tools: {
      trendLine: (id, from, to) => chart.createTrendLine(id, t(from.time), from.price, t(to.time), to.price),
      horizontalLine: (id, price) => chart.createHorizontalLine(id, price),
      verticalLine: (id, time) => chart.createVerticalLine(id, t(time)),
      rectangle: (id, from, to) => chart.createRectangle(id, t(from.time), from.price, t(to.time), to.price),
      ellipse: (id, from, to) => chart.createEllipse(id, t(from.time), from.price, t(to.time), to.price),
      fibonacci: (id, from, to) => chart.createFibonacci(id, t(from.time), from.price, t(to.time), to.price),
      textLabel: (id, at, text) => chart.createTextLabel(id, t(at.time), at.price, text),
      /**
       * Legt ein Werkzeug bereit: die nächsten Klicks setzen es, eine Vorschau folgt dem
       * Zeiger, der Magnet (`magnet()`) rastet auf Kerzenpunkte. `kind`: `'trend'`,
       * `'hline'`, `'vline'`, `'rect'`, `'fib'`, `'ellipse'` oder `'text'`; `null` nimmt es
       * weg. Esc bricht ab. Nach dem Setzen ist das Werkzeug wieder weg und die neue
       * Zeichnung ausgewählt. Gewählte Zeichnungen zeigen Anker; ein Anker zieht den
       * Punkt, der Körper die ganze Zeichnung, Entf löscht. Jede Änderung ist ein
       * Schritt für `undo()`.
       */
      arm: (kind) => chart.armTool(kind ?? undefined),
      /** Das bereitliegende Werkzeug mit der Zahl schon gesetzter Klicks (`{ kind, placed }`) oder `null`. */
      armed: () => {
        const kind = chart.getArmedTool();
        return kind ? { kind, placed: chart.getArmedProgress() } : null;
      },
      /**
       * Der Textanker, der auf seine Beschriftung wartet (`{ time, price }`), oder `null`.
       * Das Textwerkzeug setzt erst mit `commitText`; `onTextRequest` meldet den Anker.
       */
      pendingText: () => parse(chart.getPendingText(), null),
      /** Setzt den wartenden Textanker mit dieser Beschriftung; gibt die ID oder `null` (leerer Text). */
      commitText: (text) => chart.commitText(text) || null,
      /** Verwirft den wartenden Textanker. */
      cancelText: () => chart.cancelText(),
      remove: (id) => chart.removeTool(id),
      clear: () => chart.clearTools(),
      all: () => parse(chart.getTools(), []),
      selectAt: (x, y, additive = false) => chart.selectDrawingAt(x, y, additive),
      selectInRect: (x1, y1, x2, y2, additive = false) =>
        parse(chart.selectDrawingsInRect(x1, y1, x2, y2, additive), []),
      selected: () => parse(chart.getSelectedDrawings(), []),
      deleteSelected: () => chart.deleteSelectedDrawings(),
      magnet: (mode) => (mode === undefined ? chart.getMagnetMode() : chart.setMagnetMode(mode)),
      snap: (time, price) => chart.snapToCandle(t(time), price),
      undo: () => chart.undo(),
      redo: () => chart.redo(),
    },

    markers: {
      /**
       * Ersetzt alle Marker an Kerzen: `[{ time, position, shape, color, text?, detail?, id? }]`.
       * `time` in Sekunden — der Marker sitzt an der Bar, die diese Zeit enthält, und
       * fehlt, wo es keine gibt. `detail` ist die mehrzeilige Begründung (`'\n'`), die
       * `at()` mitliefert — der Chart zeichnet sie nicht, der Einbettende zeigt sie als
       * Hinweis. `position`: `'above'` (über dem Hoch), `'below'`
       * (unter dem Tief) oder `'at'` (auf dem Schlusskurs); mehrere auf derselben Bar
       * und Seite stapeln sich. `shape`: `'arrowUp'`, `'arrowDown'`, `'circle'` oder
       * `'square'`; `color` als Hex (`#rrggbb[aa]`). Ein ungültiger Eintrag wirft, und
       * die alten Marker bleiben.
       */
      set: (list) =>
        chart.setMarkers(JSON.stringify(list.map((m) => ({ ...m, time: Math.trunc(Number(m.time)) })))),
      clear: () => chart.clearMarkers(),
      /** Die gesetzten Marker. */
      get: () => parse(chart.getMarkers(), []),
      /** Die Marker unter einem Punkt in Chart-Pixeln — für einen Hinweis beim Überfahren. */
      at: (x, y) => parse(chart.markersAt(x, y), []),
    },

    regime: {
      /**
       * Ersetzt alle Regime-Bänder: `[{ from, to, kind, color?, label? }]`. Durchscheinende
       * senkrechte Flächen hinter den Kerzen. `from`/`to` in Sekunden, `to` ausschließlich:
       * ein Band rastet auf die Bars ein, die es berührt, und zwei Bänder, bei denen das
       * zweite endet, wo das erste beginnt, überlappen nicht. `kind`: `'trend-up'`,
       * `'trend-down'`, `'range'`, `'volatile'` (Farben aus der Palette, mit `view.theme()`
       * und `setPalette` austauschbar) oder ein eigener Name; `color` als Hex — ohne
       * Alphawert (`#rrggbb`) mit 14 % Deckkraft; `label` steht oben im Band, soweit er
       * hineinpasst. Ein ungültiger Eintrag wirft, und die alten Bänder bleiben.
       */
      set: (bands) =>
        chart.setRegime(
          JSON.stringify(
            bands.map((b) => ({ ...b, from: Math.trunc(Number(b.from)), to: Math.trunc(Number(b.to)) })),
          ),
        ),
      clear: () => chart.clearRegime(),
      /** Die gesetzten Bänder. */
      get: () => parse(chart.getRegime(), []),
      /**
       * Leitet die Bänder aus dem Zustand eines Chartkit-Indikators ab und setzt sie; gibt
       * sie zurück. Heute meldet `market_state_chain` einen Zustand (`up_trend`,
       * `down_trend`, `compression`, `chaos`, `up_weak`, `down_weak`): ohne `mapping` werden
       * die ersten vier zu `trend-up`, `trend-down`, `range` und `volatile`, die schwachen
       * bleiben ohne Band. `mapping` ordnet Zustände neu zu: `{ zustand: 'art' | { kind,
       * color?, label? } }`; was nicht darin steht, bleibt ohne Band. Eine Momentaufnahme
       * der jetzigen Kerzen — nach neuen Daten erneut aufrufen.
       */
      fromIndicator: (name, params = {}, mapping = {}) =>
        parse(
          chart.setRegimeFromIndicator(name, JSON.stringify(params), JSON.stringify(mapping)),
          [],
        ),
    },

    htf: {
      /**
       * Legt die Kerzen eines höheren Zeitrahmens über den Chart: `{ timeframe, style?,
       * levels?, color? }`. `timeframe` (`'1h'`, `'4h'`, `'1d'`, `'1w'`, `'1M'` …) muss höher
       * sein als der des Charts, sonst wirft der Aufruf. Der Chart rechnet selbst aus seinen
       * Kerzen: Tage beginnen um Mitternacht der Chart-Zeitzone (`view.timezone`), Wochen am
       * Montag; der laufende Abschnitt ist unvollständig und wächst mit neuen Bars mit — in
       * einem Replay kennt er nur die sichtbare Vergangenheit. `style`: `'boxes'` (Standard,
       * durchscheinende Kästen von Hoch bis Tief mit kräftigerem Körper) oder `'outline'`
       * (Umrisse); gefärbt nach Richtung (Bull-/Bär-Farbe der Palette). `levels`: Auswahl aus
       * `'prevHigh'`, `'prevLow'`, `'prevClose'` (Hoch, Tief, Schluss des vorigen Abschnitts)
       * und `'open'` (Eröffnung des laufenden) — waagrechte Linien ab dem laufenden Abschnitt
       * bis zum rechten Rand, beschriftet `PDH`, `PDL`, `PDC`, `D open` (Woche `W`, Monat `M`,
       * sonst `P4h H`, `4h open`). `color` als Hex färbt alles in einer Farbe. Ein Wechsel auf
       * einen Zeitrahmen, der nicht mehr höher ist (`view.timeframe`), nimmt sie weg.
       */
      set: (options) => chart.setHtf(JSON.stringify(options)),
      clear: () => chart.clearHtf(),
      /** Die gesetzte Überlagerung oder `null`. */
      get: () => parse(chart.getHtf(), null),
    },

    scoreStrip: {
      /**
       * Setzt den Score-Streifen: ein dünnes Pane zwischen Preischart und Indikator-Panes,
       * eine Zelle je Bar auf einer divergierenden Farbskala. `{ values: [{ time, value }],
       * min, max, colors?, height? }`; `time` in Sekunden (die Bar, die sie enthält; bei
       * mehreren Werten gilt der letzte), `min`/`max` die Enden der Skala, `colors`
       * `[niedrig, Mitte, hoch]` als Hex (sonst Bär-Farbe, neutral, Bull-Farbe der Palette),
       * `height` in Pixeln (4–40, Standard 12). Der Streifen nimmt seine Höhe vom
       * Preischart; Indikator-Panes und ihre Trennlinien bleiben, wie sie sind. Ein
       * ungültiger Wert wirft, und der alte Streifen bleibt.
       */
      set: (strip) =>
        chart.setScoreStrip(
          JSON.stringify({
            ...strip,
            values: strip.values.map((v) => ({ time: Math.trunc(Number(v.time)), value: v.value })),
          }),
        ),
      clear: () => chart.clearScoreStrip(),
      /** Der gesetzte Streifen oder `null`. */
      get: () => parse(chart.getScoreStrip(), null),
      /** Wert an der Bar, die `time` enthält: `{ time, value, color, min, max }` oder `null`. */
      at: (time) => parse(chart.scoreAt(t(time)), null),
    },

    priceLines: {
      /**
       * Ersetzt alle Preislinien: `[{ id, price, color, style?, width?, label?,
       * axisLabel?, draggable? }]`. `style`: `'solid'` (Standard), `'dashed'` oder
       * `'dotted'`; `label` steht links über der Linie; `axisLabel` (Standard `true`)
       * setzt eine Marke mit dem Preis an die Preisachse; `draggable` erlaubt, die Linie
       * senkrecht zu ziehen (`onPriceLineDrag`; mit `tools.magnet()` rastet sie auf
       * OHLC-Punkte). Preislinien gehen nicht in die Auto-Skalierung ein: eine Linie
       * außerhalb des Preisbereichs ist nicht zu sehen. Fehlende oder doppelte `id`
       * werfen, die alten Linien bleiben.
       */
      set: (lines) => chart.setPriceLines(JSON.stringify(lines)),
      /** Ändert Felder einer Linie (`label: null` nimmt die Beschriftung weg); `false`, wenn es die `id` nicht gibt. */
      update: (id, partial) => chart.updatePriceLine(id, JSON.stringify(partial)),
      /** Entfernt eine Linie; `false`, wenn es die `id` nicht gibt. */
      remove: (id) => chart.removePriceLine(id),
      clear: () => chart.clearPriceLines(),
      /** Die Linien, mit den Preisen, auf die sie gezogen wurden. */
      get: () => parse(chart.getPriceLines(), []),
    },

    compare: {
      add: (symbol, candles, color) =>
        chart.addCompareSymbol(symbol, JSON.stringify(candles), color),
      remove: (symbol) => chart.removeCompareSymbol(symbol),
      all: () => parse(chart.getCompareSymbols(), []),
    },

    snapshot: {
      /** Der aktuelle Chart als SVG-String — gleiche Größe, gleicher Ausschnitt. */
      svg: () => chart.snapshotSvg(),
    },

    /**
     * Teilbarer Zustand ohne Daten. `export()` liefert JSON (Schema 2): `{ v: 2, view,
     * indicators, tools, markers, priceLines, theme, palette? }` — Felder in
     * `docs/reference/api.mdx`. `import(json)` nimmt Schema 2 (auch nur Teile, etwa nur
     * `indicators`) und das frühere Format mit Kerzen; ein String oder ein Objekt. Ein
     * Fehler ändert nichts. Erst die Kerzen setzen (`data.set`), dann importieren: der
     * Zeitbereich bezieht sich auf sie. `toUrl()` ist die kurze Linkform (Base64url ohne `#`,
     * für `location.hash`), `fromUrl(text)` liest sie. Während eines Replays liefert
     * `export()` den Zustand ohne `view.range`, `import` und `fromUrl` werfen.
     */
    state: {
      export: () => chart.exportState(),
      import: (json) => chart.importState(typeof json === 'string' ? json : JSON.stringify(json)),
      toUrl: () => chart.exportStateUrl(),
      fromUrl: (text) => chart.importStateUrl(String(text).replace(/^#/, '').replace(/^s=/, '')),
    },

    /**
     * Zugänglichkeit: `set({ lang?, instrument?, table? })` ändert die Angaben der
     * Beschreibung, `refresh()` schreibt sie sofort statt entprellt.
     */
    a11y: {
      set: (opts = {}) => {
        Object.assign(a11yOptions, opts);
        if (!a11yNodes && a11yOptions.enabled) a11yAttach();
        a11yLast = '';
        a11yRefresh();
      },
      refresh: () => {
        clearTimeout(a11yTimer);
        a11yRefresh();
      },
    },

    /**
     * Der sichtbare Ausschnitt als Text, aus dem Zustand gerechnet: Zeitraum, Eröffnung und
     * Schluss, Hoch und Tief mit Zeit, Änderung in Prozent, Trend (aufwärts, abwärts,
     * seitwärts), Indikatoren mit ihrem letzten Wert, Zahl der Marker und Preislinien im Bild.
     * `{ lang: 'en'|'de', instrument?, short? }`; `short` ist eine Zeile.
     */
    describe: (opts) => describeText(opts),

    /**
     * Die sichtbaren Bars als Tabelle: `{ columns, rows, total, truncated }` — Zeit, O, H, L, C,
     * Volumen und eine Spalte je Indikatorlinie; Zellen sind formatierter Text, `rows` die
     * jüngsten `maxRows` (Standard 50, älteste zuerst).
     */
    dataTable: (opts) => tableData(opts),

    /**
     * Verknüpft diesen Chart mit allen anderen derselben `group` (ein Name). Sie teilen die
     * **Zeit des Fadenkreuzes**: fährt man über einen Chart, steht auf den anderen eine
     * senkrechte Linie bei derselben Zeit (ohne Preis- und Zeitmarke). Mit `{ range: true }`
     * teilen sie auch das **sichtbare Zeitfenster**: Verschieben und Zoomen eines Charts
     * bringt die anderen (mit `range: true`) auf dieselbe Zeitspanne. Gerechnet wird in
     * Zeit, nicht in Bar-Indizes — Charts mit anderem Zeitrahmen oder Instrument passen
     * zusammen (15m mit 4h). Wer beitritt, übernimmt das Zeitfenster der Gruppe. Eine
     * Änderung, die ein anderer Chart gesetzt hat, wird nicht zurückgemeldet; ein ruhender
     * Chart zeichnet nur, wenn sich bei ihm etwas ändert. `link(null)` löst die
     * Verknüpfung (auch `destroy()` tut es). Gibt eine Funktion zum Lösen zurück.
     *
     * @param {string|null} group
     * @param {{ range?: boolean }} [options]
     */
    link(group, { range = false } = {}) {
      if (linkMember) {
        crosshairListeners.delete(linkCrosshair);
        linkHub.leave(linkMember);
        chart.setCrosshairTime(undefined);
        linkMember = null;
        wake();
      }
      if (group === null || group === undefined) return () => {};
      const readRange = () => {
        const r = chart.getVisibleTimeRange();
        return [Number(r[0]), Number(r[1])];
      };
      const member = {
        range: Boolean(range),
        timeframe: () => chart.getTimeframe(),
        getRange: readRange,
        // Nur zeichnen lassen, was sich geändert hat: ein ruhender Chart bleibt ruhig.
        setCrosshair: (time) => {
          chart.setCrosshairTime(time === null ? undefined : t(time));
          if (chart.isDirty()) wake();
        },
        setRange: ([start, end]) => {
          chart.setVisibleTimeRange(t(start), t(end));
          wake();
        },
      };
      linkMember = member;
      linkHub.join(String(group), member);
      crosshairListeners.add(linkCrosshair);
      crosshairBar = undefined;
      return () => {
        if (linkMember === member) api.link(null);
      };
    },

    /**
     * Ruft `cb({ time, bar, indicators })`, sobald die Bar unter dem Fadenkreuz wechselt
     * oder das Fadenkreuz den Chart verlässt. `bar` ist `{ open, high, low, close, volume }`;
     * `indicators` wie `indicators.valuesAt()`, `scoreStrip` wie `scoreStrip.at()` und `regime`
     * das Band über der Bar (oder `null`). Außerhalb des Charts sind `time` und `bar`
     * `null`, `indicators` gelten für die letzte Bar. Gibt eine Funktion zum Abmelden zurück.
     */
    onCrosshair(cb) {
      crosshairListeners.add(cb);
      crosshairBar = undefined;
      return () => crosshairListeners.delete(cb);
    },

    /**
     * Ruft `cb(tools)` mit allen Zeichnungen (wie `tools.all()`), nachdem sich etwas an
     * ihnen geändert hat: Setzen, Ziehen eines Ankers oder einer Zeichnung, Löschen,
     * `undo`, `redo`, `clear`. Zum Speichern ohne Abfragen. Gibt eine Funktion zum
     * Abmelden zurück.
     */
    onToolsChange(cb) {
      toolsListeners.add(cb);
      return () => toolsListeners.delete(cb);
    },

    /**
     * Ruft `cb({ time, price })`, wenn das Textwerkzeug einen Anker gesetzt hat und die
     * Beschriftung fehlt. Antwort mit `tools.commitText(text)` oder `tools.cancelText()`.
     * Der Chart kann selbst keine Eingabe öffnen. Gibt eine Funktion zum Abmelden zurück.
     */
    onTextRequest(cb) {
      textListeners.add(cb);
      return () => textListeners.delete(cb);
    },

    /**
     * Ruft `cb({ id, price, phase })`, wenn eine ziehbare Preislinie bewegt wird:
     * `phase` ist `'move'` laufend und `'end'` beim Loslassen (nur, wenn sich die Linie
     * bewegt hat). `price` ist der neue Preis. Gibt eine Funktion zum Abmelden zurück.
     */
    onPriceLineDrag(cb) {
      priceLineListeners.add(cb);
      return () => priceLineListeners.delete(cb);
    },

    /**
     * Ruft `cb({ active, playing, index, time, total })` bei jedem Start, Schritt, Zurück,
     * Ende und Wechsel zwischen Abspielen und Pause des Replays (wie `replay.state()`),
     * auch wenn neue Daten es beenden. Gibt eine Funktion zum Abmelden zurück.
     */
    onReplay(cb) {
      replayListeners.add(cb);
      return () => replayListeners.delete(cb);
    },

    /** Ereignisse abhängen, Schleife stoppen, WASM-Objekt freigeben. */
    destroy() {
      running = false;
      crosshairListeners.clear();
      toolsListeners.clear();
      textListeners.clear();
      priceLineListeners.clear();
      replayListeners.clear();
      api.link(null);
      stopPlayback();
      if (frame !== null) cancelAnimationFrame(frame);
      for (const off of teardown) off();
      chart.free();
    },
  };
  const getters = {
    view: ['info', 'crosshair', 'timeToX', 'xToTime'],
    data: ['all', 'at', 'ohlcText'],
    indicators: ['available', 'catalog', 'hasOwnPane', 'layout', 'lines', 'valuesAt'],
    tools: ['armed', 'pendingText', 'all', 'selected', 'snap'],
    markers: ['get', 'at'],
    regime: ['get'],
    htf: ['get'],
    scoreStrip: ['get', 'at'],
    priceLines: ['get'],
    compare: ['all'],
    replay: ['state'],
    state: ['export', 'toUrl'],
  };
  for (const [name, group] of Object.entries(api)) {
    if (group === raw || typeof group !== 'object') continue;
    for (const [key, fn] of Object.entries(group)) {
      if (typeof fn === 'function' && !getters[name]?.includes(key)) group[key] = waking(fn);
    }
  }
  return api;
}
