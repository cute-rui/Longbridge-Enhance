use enhance_engine::demo;
use enhance_scheduler::{select, Desktop};
use nsh_core::prelude::*;

#[native_module("enhance-native")]
fn native(registry: &mut Registry) {
    registry
        .class::<Workspace>()
        .module::<Desk>()
        .register::<PerformanceChart>()
        .register::<PayoffChart>();
}

/// Local desktop data source.
#[module]
pub struct Desk;

#[module]
impl Desk {
    /// Distribution metadata only. A CI process never checks the public feed.
    pub fn distribution() -> String {
        serde_json::json!({
            "version": env!("CARGO_PKG_VERSION"),
            "arch": std::env::consts::ARCH,
            "isolated": std::env::var_os("CI").is_some()
        })
        .to_string()
    }

    /// Route an on-device question without sending its text to a service.
    pub fn route(question: String) -> String {
        let (page, reply) = enhance_engine::gateway::intent(&question);
        serde_json::json!({"page":page,"reply":reply}).to_string()
    }

    /// Reprice selected spot holdings, retaining explicit coverage.
    pub fn stress(positions: String, symbol: String, shock: f64) -> String {
        let Ok(items) = serde_json::from_str::<Vec<enhance_engine::ledger::Holding>>(&positions)
        else {
            return "null".into();
        };
        let target = (!symbol.is_empty()).then_some(symbol.as_str());
        serde_json::to_string(&enhance_engine::risk::shock(&items, target, shock))
            .unwrap_or_default()
    }

    /// Simulate a cash-funded change and a common shock to translated holdings.
    pub fn allocation(raw: String, symbol: String, weight: f64, fx: f64) -> String {
        let Ok(frame) = serde_json::from_str(&raw) else {
            return "null".into();
        };
        serde_json::json!(enhance_engine::risk::allocation(
            &frame, &symbol, weight, fx
        ))
        .to_string()
    }
    /// Calculate expiry scenarios from explicit local terms.
    pub fn payoff(raw: String) -> String {
        use enhance_engine::options::{Book, Problem};
        let result = serde_json::from_str::<Book>(&raw)
            .map_err(|_| Problem::MissingTerms)
            .and_then(|b| b.analyze());
        serde_json::to_string(&result).unwrap_or_default()
    }

    /// Inclusive range of stored frames, or a preset when the index is negative.
    pub fn overview(start: i32, end: i32) -> String {
        select(demo::shared_history(), start, end)
            .unwrap_or_default()
            .to_string()
    }
}

/// An independent local session. Disposal cancels both CLI processes.
#[class]
pub struct Workspace {
    inner: Desktop,
}

#[class]
impl Workspace {
    /// Start read-only background probes.
    pub fn new() -> Self {
        Self {
            inner: Desktop::launch(),
        }
    }

    /// Poll connection health and market updates.
    pub fn status(&self) -> String {
        self.inner.status().to_string()
    }

    /// Skip this tick if a database update owns the workspace.
    pub fn poll(&self) -> String {
        self.inner.poll().map(|v| v.to_string()).unwrap_or_default()
    }

    /// Read a local snapshot range. This never substitutes synthetic records.
    pub fn overview(&self, from: i32, to: i32) -> String {
        self.inner
            .overview_json(from, to)
            .unwrap_or_else(|| "null".into())
    }

    /// Resolve an inclusive UTC date window to snapshot indices.
    pub fn indices(&self, real: bool, from: String, to: String) -> String {
        serde_json::json!(self.inner.indices(real, &from, &to)).to_string()
    }

    /// Inspect projected inputs, request or interrupt an analysis, and open encrypted reports.
    pub fn analysis(&self, action: String, param: String) -> String {
        self.inner
            .analysis(&action, &param)
            .unwrap_or_default()
            .to_string()
    }

    /// Execute the local policy against the requested snapshot.
    pub fn checks(&self, real: bool, end: u32) -> String {
        self.inner.checks(real, end).unwrap_or_default().to_string()
    }

    /// Study a draft or explicitly operate a simulation. No real order interface exists.
    pub fn strategy(&self, real: bool, request: String) -> String {
        self.inner.strategy_json(real, &request)
    }

    /// Apply an explicit local journal edit or read the current version.
    pub fn journal(&self, real: bool, raw: String) -> String {
        self.inner
            .journal(real, &raw)
            .unwrap_or_default()
            .to_string()
    }

    /// Calculate technical indicators using only completed daily candles.
    pub fn technical(&self, real: bool, symbol: String) -> String {
        self.inner
            .technical(real, &symbol)
            .unwrap_or_default()
            .to_string()
    }

    /// Read independent exposure bases and manage user-controlled risk inputs.
    pub fn exposure(&self, real: bool, end: u32, raw: String) -> String {
        self.inner
            .exposure(real, end, &raw)
            .unwrap_or_default()
            .to_string()
    }

    /// Compare the last month of observations against a frozen portfolio.
    pub fn behavior(&self, real: bool) -> String {
        self.inner.behavior(real).unwrap_or_default().to_string()
    }

    /// Read upcoming events or edit the account's reminder offsets.
    pub fn timeline(&self, real: bool, settings: String) -> String {
        self.inner
            .timeline(real, &settings)
            .unwrap_or_default()
            .to_string()
    }

    /// Read only completed, cached daily bars.
    pub fn bars(&self, real: bool, symbol: String) -> String {
        self.inner
            .bars(real, &symbol)
            .unwrap_or_default()
            .to_string()
    }

    /// Request a fresh sync.
    pub fn refresh(&self) {
        self.inner.refresh()
    }

    /// Schedule a checked backup restore at next startup or cancel with an empty ID.
    pub fn recover(&self, id: String) {
        self.inner.recover(id)
    }

    /// Create a timestamped, encrypted copy in the application data directory.
    pub fn backup(&self) {
        self.inner.backup()
    }
}

#[derive(Debug, Clone, PartialEq, Props)]
pub struct PerformanceChartProps {
    /// JSON-encoded numeric lines rebased to the same initial value.
    pub series: Prop<SharedString>,
}

/// Two rebased series, plotted on a shared vertical range. No WebView or image fetches.
#[component]
pub fn PerformanceChart(props: PerformanceChartProps) -> impl IntoElement {
    let area = signal((0_f32, 0_f32));
    canvas(move || {
        let (w, h) = area.get();
        let data = props.series.get();
        let mut p = Painter::new();
        let Ok(lines) = serde_json::from_str::<Vec<Vec<f32>>>(&data) else {
            return p;
        };
        let low = lines
            .iter()
            .flatten()
            .copied()
            .fold(f32::INFINITY, f32::min);
        let high = lines
            .iter()
            .flatten()
            .copied()
            .fold(f32::NEG_INFINITY, f32::max);
        if w <= 0. || h <= 16. || !low.is_finite() || !high.is_finite() {
            return p;
        }
        let y = |v: f32| {
            if high == low {
                h / 2.
            } else {
                8. + (high - v) * (h - 16.) / (high - low)
            }
        };
        for i in 0..5 {
            let level = 8. + i as f32 * (h - 16.) / 4.;
            p = p
                .begin_path()
                .move_to(0., level)
                .line_to(w, level)
                .stroke_color(rgb(0xe8edf0))
                .line_width(1.)
                .stroke();
        }
        for (i, line) in lines.iter().enumerate().rev() {
            if line.len() < 2 {
                continue;
            }
            let x = |n: usize| n as f32 * (w - 8.) / (line.len() - 1) as f32 + 4.;
            p = p.begin_path().move_to(x(0), y(line[0]));
            for (n, v) in line.iter().enumerate().skip(1) {
                p = p.line_to(x(n), y(*v));
            }
            let ink = if i == 0 { 0x007969 } else { 0x8b9bb3 };
            p = p
                .stroke_color(rgb(ink))
                .line_width(if i == 0 { 2.8 } else { 1.8 })
                .stroke();
            let last = line.len() - 1;
            p = p
                .begin_path()
                .arc(x(last), y(line[last]), 3.3, 0., std::f32::consts::TAU)
                .fill_color(rgb(ink))
                .fill();
        }
        p
    })
    .h(px(166.))
    .on_layout(move |frame: &Bounds<Points>| area.set((frame.size.width.0, frame.size.height.0)))
}

#[derive(Debug, Clone, PartialEq, Props)]
pub struct PayoffChartProps {
    /// Local pairs of underlying price and profit or loss.
    pub points: Prop<SharedString>,
}

/// Draw a piecewise expiry curve with a zero line and proportional strike spacing.
#[component]
pub fn PayoffChart(props: PayoffChartProps) -> impl IntoElement {
    let size = signal((0_f32, 0_f32));
    canvas(move || {
        let (w, h) = size.get();
        let mut p = Painter::new();
        let Ok(points) = serde_json::from_str::<Vec<[f32; 2]>>(&props.points.get()) else {
            return p;
        };
        let Some([right, _]) = points.last() else {
            return p;
        };
        if *right <= 0. || w < 10. || h < 20. {
            return p;
        }
        let low = points.iter().map(|v| v[1]).fold(0., f32::min);
        let high = points.iter().map(|v| v[1]).fold(0., f32::max);
        let x = |v| 4. + v * (w - 8.) / right;
        let y = |v| 8. + (high - v) * (h - 16.) / (high - low).max(0.01);
        p = p
            .begin_path()
            .move_to(0., y(0.))
            .line_to(w, y(0.))
            .stroke_color(rgb(0x90a6b4))
            .line_width(1.)
            .stroke();
        for line in points.windows(2) {
            let [[a, b], [c, d]] = [line[0], line[1]];
            let ink = if b + d >= 0. { 0x007969 } else { 0xc1473c };
            p = p
                .begin_path()
                .move_to(x(a), y(b))
                .line_to(x(c), y(d))
                .stroke_color(rgb(ink))
                .line_width(2.8)
                .stroke();
        }
        p
    })
    .h(px(165.))
    .on_layout(move |r: &Bounds<Points>| size.set((r.size.width.0, r.size.height.0)))
}
