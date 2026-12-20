use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

use anyhow::Result;
use pathfinder_geometry::rect::RectF;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::DirectComposition::{
    DCompositionCreateDevice2, IDCompositionDevice, IDCompositionTarget, IDCompositionVisual,
};
use windows::core::IUnknown;

/// The UI surface and browser visuals share one tree so UI overlays can appear above web content.
pub(crate) struct BrowserComposition {
    device: IDCompositionDevice,
    _target: IDCompositionTarget,
    _root: IDCompositionVisual,
    pages: IDCompositionVisual,
    pub(crate) ui: IDCompositionVisual,
    /// A page that was not painted into the last presented scene is hidden.
    frames: Cell<FrameClock>,
    visuals: RefCell<Vec<Weak<VisualState>>>,
}

/// Shared between a page's visual and its composition so presented frames can hide pages that
/// left the UI tree without being detached (another workspace tab, a collapsed split).
struct VisualState {
    visual: IDCompositionVisual,
    /// The page wants to be shown.
    wanted: Cell<bool>,
    /// The page was not painted into the last presented scene.
    suppressed: Cell<bool>,
    in_tree: Cell<bool>,
    painted: Cell<u64>,
}

impl BrowserComposition {
    pub(crate) fn new(parent: HWND) -> Result<Rc<Self>> {
        unsafe {
            let device: IDCompositionDevice = DCompositionCreateDevice2(None::<&IUnknown>)?;
            // wgpu may already own the lower HWND target until its old surface is replaced.
            let target = device.CreateTargetForHwnd(parent, true)?;
            let root = device.CreateVisual()?;
            let pages = device.CreateVisual()?;
            let ui = device.CreateVisual()?;
            root.AddVisual(&pages, false, None::<&IDCompositionVisual>)?;
            root.AddVisual(&ui, true, Some(&pages))?;
            target.SetRoot(&root)?;
            device.Commit()?;
            Ok(Rc::new(Self {
                device,
                _target: target,
                _root: root,
                pages,
                ui,
                frames: Cell::new(FrameClock::default()),
                visuals: RefCell::new(Vec::new()),
            }))
        }
    }

    pub(crate) fn commit(&self) -> windows::core::Result<()> {
        unsafe { self.device.Commit() }
    }

    pub(crate) fn page(self: &Rc<Self>) -> Result<BrowserVisual> {
        let visual: IDCompositionVisual = unsafe { self.device.CreateVisual()? };
        let state = Rc::new(VisualState {
            visual: visual.clone(),
            wanted: Cell::new(false),
            suppressed: Cell::new(false),
            in_tree: Cell::new(false),
            painted: Cell::new(self.frames.get().current()),
        });
        self.visuals.borrow_mut().push(Rc::downgrade(&state));
        // The visual joins the tree only when shown: WebView2 has not painted into it yet.
        Ok(BrowserVisual {
            owner: self.clone(),
            visual,
            state,
            bounds: Cell::new(None),
            clip: Cell::new(None),
        })
    }

    /// Call when a newly painted scene is installed, before it is presented.
    pub(crate) fn install_frame(&self) {
        let mut frames = self.frames.get();
        frames.install();
        self.frames.set(frames);
    }

    /// Call after the installed scene was presented. Pages it did not paint are removed from the
    /// tree until they are painted again. Removing them earlier would compose the previous UI
    /// frame, with its transparent hole, over no page.
    pub(crate) fn finish_frame(&self) -> Result<()> {
        let mut frames = self.frames.get();
        let presented = frames.take_presented();
        self.frames.set(frames);
        let Some(presented) = presented else {
            return Ok(());
        };
        let states = {
            let mut visuals = self.visuals.borrow_mut();
            visuals.retain(|state| state.strong_count() > 0);
            visuals.iter().filter_map(Weak::upgrade).collect::<Vec<_>>()
        };
        let mut changed = false;
        for state in states {
            if state.wanted.get()
                && !state.suppressed.get()
                && left_presented_scene(state.painted.get(), presented)
            {
                state.suppressed.set(true);
                changed |= self.sync(&state)?;
            }
        }
        if changed {
            self.commit()?;
        }
        Ok(())
    }

    fn sync(&self, state: &VisualState) -> Result<bool> {
        let in_tree = state.wanted.get() && !state.suppressed.get();
        if state.in_tree.get() == in_tree {
            return Ok(false);
        }
        unsafe {
            if in_tree {
                // A null reference requires FALSE to append in front of existing pages.
                self.pages
                    .AddVisual(&state.visual, false, None::<&IDCompositionVisual>)?;
            } else {
                self.pages.RemoveVisual(&state.visual)?;
            }
        }
        state.in_tree.set(in_tree);
        Ok(true)
    }
}

/// Numbers scenes: pages record the number of the scene they are painted into, and presenting
/// a scene settles which pages it left out.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct FrameClock {
    current: u64,
    /// The newest installed scene that has not been presented yet.
    unpresented: Option<u64>,
}

impl FrameClock {
    /// The number of the scene currently being painted.
    fn current(&self) -> u64 {
        self.current
    }

    fn install(&mut self) {
        self.unpresented = Some(self.current);
        self.current += 1;
    }

    /// The newest scene installed since the last call, if any.
    fn take_presented(&mut self) -> Option<u64> {
        self.unpresented.take()
    }
}

/// A page painted into a scene newer than the presented one is still on its way to the screen.
fn left_presented_scene(painted: u64, presented: u64) -> bool {
    painted < presented
}

pub(crate) struct BrowserVisual {
    owner: Rc<BrowserComposition>,
    pub(crate) visual: IDCompositionVisual,
    state: Rc<VisualState>,
    bounds: Cell<Option<RectF>>,
    clip: Cell<Option<RectF>>,
}

impl BrowserVisual {
    pub(crate) fn set_viewport(&self, bounds: RectF, visible_clip: RectF) -> Result<()> {
        self.state.painted.set(self.owner.frames.get().current());
        if self.state.suppressed.replace(false) && self.owner.sync(&self.state)? {
            self.owner.commit()?;
        }
        if self.bounds.get() == Some(bounds) && self.clip.get() == Some(visible_clip) {
            return Ok(());
        }
        let clip = D2D_RECT_F {
            left: visible_clip.origin_x(),
            top: visible_clip.origin_y(),
            right: visible_clip.max_x(),
            bottom: visible_clip.max_y(),
        };
        unsafe {
            self.visual.SetOffsetX2(bounds.origin().x())?;
            self.visual.SetOffsetY2(bounds.origin().y())?;
            self.visual.SetClip2(&clip)?;
        }
        self.owner.commit()?;
        self.bounds.set(Some(bounds));
        self.clip.set(Some(visible_clip));
        Ok(())
    }

    pub(crate) fn set_visible(&self, visible: bool) -> Result<()> {
        self.state.wanted.set(visible);
        if self.owner.sync(&self.state)? {
            self.owner.commit()?;
        }
        Ok(())
    }
}

impl Drop for BrowserVisual {
    fn drop(&mut self) {
        if self.state.in_tree.get() {
            let _ = unsafe { self.owner.pages.RemoveVisual(&self.visual) };
            let _ = self.owner.commit();
        }
    }
}

#[cfg(test)]
#[path = "browser_composition_tests.rs"]
mod tests;
