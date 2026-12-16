// Core types and chart state management

mod adaptive_fps;
mod annotations;
mod bar_index;
mod buffer;
mod candle_buffer;
mod candle_lifecycle;
mod chart;
mod chart_renderer;
pub mod indicators;

mod chart_state;
mod config;
mod describe;
mod events;
mod explain;
pub mod footprint;
mod generator;
pub mod heikin_ashi;
mod htf;
pub mod presentation;

mod invalidation;
pub mod overlay;
pub mod overlays;
mod pane;
mod pane_resize;
pub mod renko;
mod replay;
mod scale;
pub mod scene;
pub mod scrollbar;
pub mod time_axis;
mod tool_interaction;
mod types;
mod viewport;
mod wheel;

pub use adaptive_fps::{AdaptiveFPSConfig, AdaptiveFrameScheduler, FPSStats, RenderComplexity};
pub use annotations::{
    Marker, MarkerPosition, MarkerShape, PriceLine, PriceLineEvent, PriceLinePhase, PriceLineStyle,
};
pub use bar_index::BarIndex;
pub use buffer::ChartBuffer;
pub use candle_buffer::CandleBuffer;
pub use candle_lifecycle::{CandleEvent, CandleStore};
pub use chart::Chart;
pub use chart_renderer::{
    assign_color_slot, color_slot_of, next_pane_id, pane_height_total, render_chart,
    scene_from_indicator_panes, update_indicator_panes, CompareSymbol, IndicatorPane, LineValue,
    RenderExtras,
};
pub(crate) use chart_state::padded_price_range;
pub use chart_state::{
    ChartOptions, ChartState, CrosshairState, InteractionState, MagnetMode, Palette, PriceFormat,
    Reveal, EXTRA_LINE_COLORS,
};
pub use config::ChartConfig;
pub use describe::{data_table, describe_chart, DataTable, Detail, Lang};
pub use events::{EventHandler, KeyboardEvent, MouseButton, MouseEvent, TouchEvent, WheelMode};
pub use explain::{
    regime_bands_from_indicator, score_color, RegimeBand, RegimeTarget, ScoreReading, ScoreStrip,
    ScoreValue, SCORE_STRIP_DEFAULT_HEIGHT_PX, SCORE_STRIP_MAX_HEIGHT_PX,
    SCORE_STRIP_MIN_HEIGHT_PX,
};
pub use footprint::{FootprintCandle, FootprintConfig, FootprintLevel, FootprintRenderer};
pub use generator::{
    CandleGenerator, GeneratorConfig, MarketType, Scenario, Trend, VolatilityRegime,
};
pub use htf::{bucket_start, htf_bars, htf_tail, HtfBar, HtfLevel, HtfOverlay, HtfStyle};
pub use indicators::{
    catalog as indicator_catalog, line_kind_for, placement_for, CatalogEntry, CatalogParam,
    IndicatorLine, IndicatorPlacement, IndicatorSeries, LineKind,
};
pub use invalidation::{
    InvalidationLevel, InvalidationLevels, InvalidationMask, LayeredInvalidation, RenderLayer,
};
pub use kestrel_chartkit::viz::scene::Scene;
pub use overlay::{ChartOverlay, OverlayRegistry};
pub use pane::{Pane, PaneLayout};
pub use pane_resize::{
    normalize_pane_heights, reset_pane_heights, separator_at, separator_positions, PaneDrag,
    DEFAULT_PANE_FRACTION, MAIN_MIN_SHARE, MAX_PANES_SHARE, PANE_MIN_HEIGHT_PX,
};
pub use presentation::{Anchor, Callout, Focus, PaneFrame, PresentationLayer, ValueZone};
pub use replay::ReplayInfo;
pub use scale::{PriceScale, ScaleMode};
pub use scrollbar::{ScrollbarGeometry, ScrollbarHit, Thumb, SCROLLBAR_HEIGHT};
pub use time_axis::{axis_ticks, AxisTick, TickUnit, TimeLabels};
pub use types::{Candle, Point, Seconds, SessionConfig, Timeframe};
pub use viewport::{Dimensions, PriceRange, TimeRange, Viewport, ViewportScaleMode};
pub use wheel::{zoom_factor as wheel_zoom_factor, WheelGesture, WheelInput, WheelInterpreter};
