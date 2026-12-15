//! `scroll_anchor` — T3(C6c) port of the SCROLL ROOT ANCHOR lifecycle
//! (app/ui/js/settings-scroll-lifecycle.js:7-77, T3a inventory #21): the keyed reading position the
//! agenda/14-day-weather re-render transactions keep across a list wipe, replayed decision-exact by
//! `tests/layout_scroll_policy.rs` against fixtures/layout/scroll_anchor.json.
//!
//! Policy (kept 1:1, no WebKit mechanics here): capture remembers the first item crossing the
//! viewport band (`bottom > rootTop+1 && top < rootBottom-1`, strict) plus its viewport offset and
//! the numeric position; the restore runs one frame after the rebuild commit — unless a NEWER
//! restore claimed the token, or the root was disconnected; a user gesture during the rebuild drops
//! the element anchor but still restores the numeric offset when the wipe clamped the list to the
//! top (`gestureActive && scrollTop > 4` skips, otherwise numeric fallback clamped to the new
//! scroll range). scrollTop writes replay as the raw f64 the JS computed; the native scroll engine's
//! integer snap/clamp (T4) is applied downstream of these decisions.
use serde_json::{json, Value};

#[derive(Clone, Debug)]
pub struct AItem {
    pub key: Option<String>,
    pub top: f64,
    pub bottom: f64,
}

#[derive(Clone, Debug)]
pub struct ARoot {
    pub rect_top: f64,
    pub rect_bottom: f64,
    pub scroll_top: f64,
    pub scroll_height: f64,
    pub client_height: f64,
    pub connected: bool,
    pub items: Vec<AItem>,
}

impl Default for ARoot {
    fn default() -> Self {
        ARoot { rect_top: 0.0, rect_bottom: 0.0, scroll_top: 0.0, scroll_height: 0.0, client_height: 0.0, connected: true, items: vec![] }
    }
}

#[derive(Clone, Debug)]
pub struct Snapshot {
    pub key: String,
    pub relative_top: f64,
    pub fallback_top: f64,
    pub input_epoch: u64,
}

/// Per-root module state (DASH_SCROLL_ROOT_STATE entry): input epoch from pointerdown/touchstart/
/// wheel, plus the restore token generation counter.
#[derive(Default)]
pub struct AnchorCtl {
    epoch: u64,
    restore_token: u64,
    /// `scrollRootState` only attaches the mark listeners on first use (capture, or a
    /// restore with a snapshot); inputs before that are not counted by the module.
    armed: bool,
}

impl AnchorCtl {
    /// `scrollRootState(root).mark` — any user-input event on the root bumps the epoch.
    pub fn input_event(&mut self) {
        if self.armed {
            self.epoch += 1;
        }
    }
    fn arm(&mut self) {
        self.armed = true;
    }
    pub fn epoch(&self) -> u64 {
        self.epoch
    }
    /// `state.restoreToken = ++token` at restore-call time (the defer closure captures it).
    pub fn take_restore_token(&mut self) -> u64 {
        self.arm(); // scrollRootState(root) runs before ++token
        self.restore_token += 1;
        self.restore_token
    }
    pub fn current_token(&self) -> u64 {
        self.restore_token
    }

    /// `captureScrollAnchor` (:25-41). Root is non-null at every recorded call site.
    pub fn capture(&mut self, root: &ARoot) -> Snapshot {
        self.arm();
        let mut snap = Snapshot { key: String::new(), relative_top: 0.0, fallback_top: root.scroll_top, input_epoch: self.epoch };
        for it in &root.items {
            let key = it.key.clone().unwrap_or_default(); // item.dataset?item.dataset[keyName]:""
            if key.is_empty() {
                continue;
            }
            if it.bottom > root.rect_top + 1.0 && it.top < root.rect_bottom - 1.0 {
                snap.key = key;
                snap.relative_top = it.top - root.rect_top;
                break;
            }
        }
        snap
    }
}

/// The rAF-deferred body of `restoreScrollAnchor` (:51-76), run when the frame fires.
/// `has_complete` = an onComplete callback was passed (the anchor preset always does; the idle
/// preset's integrated restores do not). `reconcile` = the root has an idle controller
/// (`scrollIdleReturnReconcile` runs first inside complete()).
pub fn run_deferred_restore(ctl: &AnchorCtl, root: &mut ARoot, token: u64, snap: &Snapshot, has_complete: bool, reconcile: bool, out: &mut Vec<Value>) {
    out.push(json!({"t": "rafFire"}));
    if !root.connected || ctl.current_token() != token {
        return; // :52  root gone or a newer restore claimed it: no decisions
    }
    let gesture_active = ctl.epoch() != snap.input_epoch; // :59
    if gesture_active && root.scroll_top > 4.0 {
        complete(reconcile, has_complete, out); // :60 skip anchor, keep the caller's completion
        return;
    }
    let mut target: Option<&AItem> = None;
    if !gesture_active && !snap.key.is_empty() {
        target = root.items.iter().find(|i| i.key.as_deref() == Some(snap.key.as_str()));
    }
    if let Some(t) = target {
        let next = root.scroll_top + (t.top - root.rect_top - snap.relative_top); // :69 +=, raw f64
        root.scroll_top = next;
        out.push(json!({"t": "st", "v": next}));
        complete(reconcile, has_complete, out);
        return;
    }
    let max = (root.scroll_height - root.client_height).max(0.0); // :73-74
    let v = max.min(snap.fallback_top).max(0.0);
    root.scroll_top = v;
    out.push(json!({"t": "st", "v": v}));
    complete(reconcile, has_complete, out);
}

fn complete(reconcile: bool, has_complete: bool, out: &mut Vec<Value>) {
    if reconcile {
        out.push(json!({"t": "__reconcile"})); // host replays controller.reconcile() here
    }
    if has_complete {
        out.push(json!({"t": "ok"}));
    }
}
