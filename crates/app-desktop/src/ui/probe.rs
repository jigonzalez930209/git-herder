//! Layout probe for end-to-end tests: while enabled, views record the rectangles they
//! draw (rows, lanes, badges, columns, panels) so tests can check layout rules — nothing
//! overlaps, text starts after the lanes, content fits or scrolls — without comparing
//! screenshots. Disabled (the default) it costs one flag lookup per call.
use crisol::egui::{Context, Id, Rect};

/// One recorded rectangle: what it is (`kind`), which item (`key`, e.g. a commit id).
#[derive(Clone, Debug, PartialEq)]
pub struct Shape {
    pub kind: &'static str,
    pub key: String,
    pub rect: Rect,
}

fn on_id() -> Id {
    Id::unique("layout-probe-on")
}

fn shapes_id() -> Id {
    Id::unique("layout-probe-shapes")
}

/// Starts recording (tests only).
pub fn enable(ctx: &Context) {
    ctx.data_mut(|d| d.insert_temp(on_id(), true));
}

pub fn enabled(ctx: &Context) -> bool {
    ctx.data(|d| d.get_temp::<bool>(on_id()).unwrap_or(false))
}

/// Forgets the previous frame's shapes; called once at the start of every frame.
pub fn begin_frame(ctx: &Context) {
    if enabled(ctx) {
        ctx.data_mut(|d| d.insert_temp(shapes_id(), Vec::<Shape>::new()));
    }
}

pub fn record(ctx: &Context, kind: &'static str, key: impl Into<String>, rect: Rect) {
    if !enabled(ctx) {
        return;
    }
    let s = Shape {
        kind,
        key: key.into(),
        rect,
    };
    ctx.data_mut(|d| d.get_temp_mut_or_default::<Vec<Shape>>(shapes_id()).push(s));
}

/// The shapes recorded during the last frame.
pub fn shapes(ctx: &Context) -> Vec<Shape> {
    ctx.data(|d| d.get_temp::<Vec<Shape>>(shapes_id()).unwrap_or_default())
}
