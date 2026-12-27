//! Frosted glass: what is behind a window, blurred by Windows, under the parts of its page that ask for it.
//!
//! The blur is drawn into the window itself, between the desktop and the web page, so it moves and hides with the
//! window. Windows' ready-made acrylic can't do this: it always fills the whole rectangle of a window.

use windows::core::{Interface, Result, HSTRING};
use windows::Foundation::Numerics::Vector2;
use windows::Foundation::TimeSpan;
use windows::System::DispatcherQueueController;
use windows::Win32::Foundation::{BOOL, HWND};
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_HOSTBACKDROPBRUSH};
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::Win32::System::WinRT::{CreateDispatcherQueueController, DispatcherQueueOptions, DQTAT_COM_NONE, DQTYPE_THREAD_CURRENT};
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::{CompositionRoundedRectangleGeometry, Compositor, ContainerVisual, SpriteVisual};
use windows::UI::ViewManagement::UISettings;

/// A part of the window, in physical pixels from its top left.
#[derive(Clone, Copy, Debug, PartialEq, serde::Deserialize)]
pub struct Pane {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub radius: f32,
}

/// Whether Windows blurs at all: not with "Transparency effects" off, nor while it saves power.
pub fn is_on() -> bool {
    UISettings::new().and_then(|s| s.AdvancedEffectsEnabled()).unwrap_or(false)
}

/// The blur in one window. Belongs to the thread of that window.
pub struct Frost {
    compositor: Compositor,
    root: ContainerVisual,
    panes: Vec<(SpriteVisual, CompositionRoundedRectangleGeometry)>,
    _target: DesktopWindowTarget,
    _queue: Option<DispatcherQueueController>,
}

impl Frost {
    pub fn new(hwnd: isize) -> Result<Frost> {
        let hwnd = HWND(hwnd as *mut _);
        let options = DispatcherQueueOptions {
            dwSize: std::mem::size_of::<DispatcherQueueOptions>() as u32,
            threadType: DQTYPE_THREAD_CURRENT,
            apartmentType: DQTAT_COM_NONE,
        };
        // The compositor needs one on its thread; it fails when there already is one, which is as good.
        let queue = unsafe { CreateDispatcherQueueController(options) }.ok();
        let compositor = Compositor::new()?;
        let on = BOOL(1);
        unsafe { DwmSetWindowAttribute(hwnd, DWMWA_USE_HOSTBACKDROPBRUSH, &on as *const _ as *const _, std::mem::size_of::<BOOL>() as u32)? };
        // Not topmost: under the web page, which is a child window.
        let target = unsafe { compositor.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(hwnd, false)? };
        let root = compositor.CreateContainerVisual()?;
        root.SetRelativeSizeAdjustment(Vector2 { X: 1.0, Y: 1.0 })?;
        root.SetOpacity(0.0)?;
        target.SetRoot(&root)?;
        Ok(Frost { compositor, root, panes: Vec::new(), _target: target, _queue: queue })
    }

    /// Blur behind these, and nowhere else.
    pub fn set(&mut self, panes: &[Pane]) -> Result<()> {
        while self.panes.len() < panes.len() {
            let sprite = self.compositor.CreateSpriteVisual()?;
            sprite.SetBrush(&self.compositor.CreateHostBackdropBrush()?)?;
            let shape = self.compositor.CreateRoundedRectangleGeometry()?;
            sprite.SetClip(&self.compositor.CreateGeometricClipWithGeometry(&shape)?)?;
            self.root.Children()?.InsertAtTop(&sprite)?;
            self.panes.push((sprite, shape));
        }
        for (i, (sprite, shape)) in self.panes.iter().enumerate() {
            let Some(p) = panes.get(i) else {
                sprite.SetIsVisible(false)?;
                continue;
            };
            let size = Vector2 { X: p.width, Y: p.height };
            sprite.SetOffset(windows::Foundation::Numerics::Vector3 { X: p.x, Y: p.y, Z: 0.0 })?;
            sprite.SetSize(size)?;
            shape.SetSize(size)?;
            shape.SetCornerRadius(Vector2 { X: p.radius, Y: p.radius })?;
            sprite.SetIsVisible(true)?;
        }
        Ok(())
    }

    /// Come in or go within `ms`, after `delay` ms.
    pub fn fade(&self, is_in: bool, delay: u32, ms: u32) -> Result<()> {
        let name = HSTRING::from("Opacity");
        let to = if is_in { 1.0 } else { 0.0 };
        if ms == 0 {
            self.root.StopAnimation(&name)?;
            return self.root.SetOpacity(to);
        }
        let span = |ms: u32| TimeSpan { Duration: i64::from(ms) * 10_000 };
        let fade = self.compositor.CreateScalarKeyFrameAnimation()?;
        if is_in {
            self.root.StopAnimation(&name)?;
            self.root.SetOpacity(0.0)?;
        }
        fade.InsertKeyFrame(1.0, to)?;
        fade.SetDuration(span(ms))?;
        fade.SetDelayTime(span(delay))?;
        self.root.StartAnimation(&name, &fade)
    }
}
