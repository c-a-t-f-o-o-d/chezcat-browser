//! Rectangles around the content of elements and ranges.
//! https://drafts.csswg.org/cssom-view/#extension-to-the-element-interface
//! https://drafts.csswg.org/cssom-view/#extensions-to-the-range-interface
use super::super::{range_interface, Fault, Host, Runtime, Value};
use super::ScriptedOperation;

impl ScriptedOperation {
    pub(crate) const CLIENT_RECTS: Self = Self(client_rects);
    pub(crate) const BOUNDING_RECT: Self = Self(bounding_rect);

    /// The operations of a range that measure its content.
    pub(crate) fn of_range(method: &str) -> Option<Self> {
        match method {
            range_interface::CLIENT_RECTS => Some(Self::CLIENT_RECTS),
            range_interface::BOUNDING_RECT => Some(Self::BOUNDING_RECT),
            _ => None,
        }
    }
}

fn client_rects(runtime: &mut Runtime, object: u32, _: &[Value], host: &mut dyn Host) -> Result<Value, Fault> {
    let rects = host.client_rects(object).map_err(Fault::new)?;
    in_realm_of(runtime, object, host, |runtime| runtime.new_rect_list(rects))
}

fn bounding_rect(runtime: &mut Runtime, object: u32, _: &[Value], host: &mut dyn Host) -> Result<Value, Fault> {
    let rect = match host.bounding_rect_snapshot(object) {
        Some(rect) => rect.map_err(Fault::new)?,
        None => united(&host.client_rects(object).map_err(Fault::new)?),
    };
    in_realm_of(runtime, object, host, |runtime| runtime.new_rect_value(rect, true))
}

/// The objects belong to the window of the element or the range.
fn in_realm_of(runtime: &mut Runtime, object: u32, host: &mut dyn Host, make: impl FnOnce(&mut Runtime) -> Result<Value, Fault>) -> Result<Value, Fault> {
    let Some(ancestry) = host.instance_ancestry(object) else { return make(runtime) };
    let caller = runtime.native_access_caller.unwrap_or_else(|| runtime.browser_global.map(|(window, _)| window));
    if caller != Some(ancestry.window) { host.validate_window_access(caller, ancestry.window).map_err(Fault::new)?; }
    let realm = runtime.window_realms.get(&ancestry.window).copied().ok_or_else(|| Fault::new("Rectangle owner realm is unavailable."))?;
    runtime.with_intrinsic_realm(realm, make)
}

/// The smallest rectangle around all that have a width or a height. If there
/// is none of these, it is the first one.
fn united(rects: &[[f64; 4]]) -> [f64; 4] {
    let mut sized = rects.iter().filter(|rect| rect[2] != 0. || rect[3] != 0.);
    let Some(&[x, y, width, height]) = sized.next() else { return rects.first().copied().unwrap_or_default() };
    let (mut left, mut top, mut right, mut bottom) = (x, y, x + width, y + height);
    for &[x, y, width, height] in sized {
        (left, top) = (left.min(x), top.min(y));
        (right, bottom) = (right.max(x + width), bottom.max(y + height));
    }
    [left, top, right - left, bottom - top]
}
