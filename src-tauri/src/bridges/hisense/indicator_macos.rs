use super::visual::{NoticeStyle, Rgb, Snapshot, Style, Trail};
use objc2::{define_class, msg_send, rc::Retained, DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSBackingStoreType, NSBezierPath, NSColor, NSCompositingOperation, NSLineCapStyle, NSPanel,
    NSRectFillUsingOperation, NSStatusWindowLevel, NSView, NSWindowAnimationBehavior,
    NSWindowCollectionBehavior, NSWindowStyleMask,
};
use objc2_foundation::{NSPoint, NSRect, NSSize};
use parking_lot::Mutex;
use std::{cell::RefCell, sync::Arc, time::Instant};
use tauri::{AppHandle, Emitter};

pub use super::notice::Notice;

pub struct Indicator {
    app: AppHandle,
    notice_style: Mutex<NoticeStyle>,
    frame: Arc<Mutex<Frame>>,
}

#[derive(Default)]
struct Frame {
    style: Style,
    trail: Trail,
    pulse: Option<Instant>,
    pressed: bool,
    showing: bool,
    scheduled: bool,
    latest: Option<Drawing>,
}

struct Drawing {
    dot: Option<((i32, i32), bool, Option<f64>)>,
    trail: Option<Snapshot>,
    style: Style,
}

impl Indicator {
    pub fn new(app: &AppHandle) -> Self {
        Self {
            app: app.clone(),
            notice_style: Mutex::new(NoticeStyle::default()),
            frame: Arc::new(Mutex::new(Frame::default())),
        }
    }

    pub fn update(&self, _visible: bool, _position: (i32, i32), _pressed: bool) {
        self.update_pointer(false, None, false, false);
    }

    pub fn update_pointer(
        &self,
        dot_visible: bool,
        motion: Option<(i32, i32)>,
        pointing: bool,
        pressed: bool,
    ) {
        let now = Instant::now();
        let mut frame = self.frame.lock();
        let style = frame.style;
        frame.trail.configure(style.trail);
        if !pointing || !style.trail_enabled {
            frame.trail.clear();
        } else if let Some(point) = motion {
            frame.trail.update(true, point, now);
        }
        if dot_visible && pressed && !frame.pressed {
            frame.pulse = Some(now);
        } else if !dot_visible {
            frame.pulse = None;
        }
        frame.pressed = dot_visible && pressed;
        let dot = dot_visible.then(|| {
            let pulse = frame
                .pulse
                .map(|at| now.duration_since(at).as_secs_f64() / 0.32)
                .filter(|progress| *progress < 1.);
            (
                motion.unwrap_or_else(crate::macos::input::cursor),
                pressed,
                pulse,
            )
        });
        let trail = frame.trail.snapshot(now);
        let visible = dot.is_some() || trail.is_some();
        let redraw = visible || frame.showing;
        frame.showing = visible;
        if !redraw {
            return;
        }
        frame.latest = Some(Drawing { dot, trail, style });
        if frame.scheduled {
            return;
        }
        frame.scheduled = true;
        drop(frame);

        let pending = Arc::clone(&self.frame);
        if let Err(error) = self.app.run_on_main_thread(move || {
            let drawing = {
                let mut frame = pending.lock();
                frame.scheduled = false;
                frame.latest.take()
            };
            if let (Some(drawing), Some(mtm)) = (drawing, MainThreadMarker::new()) {
                PANELS.with(|panels| {
                    let mut panels = panels.borrow_mut();
                    if drawing.dot.is_none() && drawing.trail.is_none() && panels.is_none() {
                        return;
                    }
                    panels.get_or_insert_with(|| Panels::new(mtm)).draw(drawing);
                });
            }
        }) {
            self.frame.lock().scheduled = false;
            log::warn!("HISENSE overlay could not be scheduled: {error}");
        }
    }

    pub fn set_style(&self, style: Style) {
        self.frame.lock().style = style;
    }

    pub fn take_error(&self) -> Option<String> {
        None
    }

    pub fn set_notice_style(&self, style: NoticeStyle) {
        *self.notice_style.lock() = style;
    }

    pub fn notice(&self, notice: Notice) {
        let style = *self.notice_style.lock();
        if style.enabled {
            let rgb = |super::visual::Rgb(r, g, b)| format!("#{r:02x}{g:02x}{b:02x}");
            let _ = self.app.emit(
                "hisense-desktop-notice",
                serde_json::json!({
                    "caption": notice.caption(),
                    "description": notice.title(),
                    "background": rgb(style.background),
                    "text": rgb(style.text),
                    "opacity": 1.0 - f64::from(style.transparency_percent.min(100)) / 100.0,
                }),
            );
        }
    }
}

impl Drop for Indicator {
    fn drop(&mut self) {
        self.update_pointer(false, None, false, false);
    }
}

thread_local! {
    static PANELS: RefCell<Option<Panels>> = const { RefCell::new(None) };
}

struct Panels {
    dot: Panel,
    trail: Panel,
}

impl Panels {
    fn new(mtm: MainThreadMarker) -> Self {
        Self {
            dot: Panel::new(mtm, NSStatusWindowLevel + 1),
            trail: Panel::new(mtm, NSStatusWindowLevel),
        }
    }

    fn draw(&self, drawing: Drawing) {
        let Drawing { dot, trail, style } = drawing;
        self.trail
            .draw(trail.map(|trail| (trail.origin, trail.size, Paint::Trail(trail, style))));
        self.dot.draw(dot.map(|((x, y), pressed, pulse)| {
            (
                (x - 32, y - 32),
                (64, 64),
                Paint::Dot(style, pressed, pulse),
            )
        }));
    }
}

struct Panel {
    window: Retained<NSPanel>,
    view: Retained<PointerView>,
}

impl Panel {
    fn new(mtm: MainThreadMarker, level: isize) -> Self {
        let window = NSPanel::initWithContentRect_styleMask_backing_defer(
            NSPanel::alloc(mtm),
            rect(0., 0., 1., 1.),
            NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel,
            NSBackingStoreType::Buffered,
            false,
        );
        window.setOpaque(false);
        window.setBackgroundColor(Some(&NSColor::clearColor()));
        window.setHasShadow(false);
        window.setHidesOnDeactivate(false);
        window.setIgnoresMouseEvents(true);
        window.setAnimationBehavior(NSWindowAnimationBehavior::None);
        window.setLevel(level);
        window.setCollectionBehavior(
            NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::Stationary
                | NSWindowCollectionBehavior::IgnoresCycle
                | NSWindowCollectionBehavior::FullScreenAuxiliary,
        );
        let view: Retained<PointerView> = unsafe {
            msg_send![super(PointerView::alloc(mtm).set_ivars(RefCell::new(None))), initWithFrame: rect(0., 0., 1., 1.)]
        };
        window.setContentView(Some(&view));
        Self { window, view }
    }

    fn draw(&self, drawing: Option<((i32, i32), (i32, i32), Paint)>) {
        let Some(((x, y), (width, height), drawing)) = drawing else {
            if self.window.isVisible() {
                self.window.orderOut(None);
            }
            self.view.ivars().replace(None);
            return;
        };
        let (x, y, width, height) = (x as f64, y as f64, width as f64, height as f64);
        // Quartz uses a top-left origin. AppKit window frames are bottom-left.
        let top = crate::macos::input::main_display_top();
        self.view.ivars().replace(Some(drawing));
        self.window
            .setFrame_display(rect(x, top - y - height, width, height), false);
        self.view.setNeedsDisplay(true);
        if !self.window.isVisible() {
            self.window.orderFrontRegardless();
        }
    }
}

enum Paint {
    Dot(Style, bool, Option<f64>),
    Trail(Snapshot, Style),
}

define_class!(
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[ivars = RefCell<Option<Paint>>]
    struct PointerView;

    impl PointerView {
        #[unsafe(method(isFlipped))]
        fn flipped(&self) -> bool {
            true
        }

        #[unsafe(method(drawRect:))]
        fn draw(&self, dirty: NSRect) {
            NSRectFillUsingOperation(dirty, NSCompositingOperation::Clear);
            match self.ivars().borrow().as_ref() {
                Some(Paint::Dot(style, pressed, pulse)) => draw_dot(*style, *pressed, *pulse),
                Some(Paint::Trail(trail, style)) => draw_trail(trail, *style),
                None => {}
            }
        }
    }
);

fn rect(x: f64, y: f64, width: f64, height: f64) -> NSRect {
    NSRect::new(NSPoint::new(x, y), NSSize::new(width, height))
}

fn color(Rgb(r, g, b): Rgb, alpha: f64) -> Retained<NSColor> {
    NSColor::colorWithSRGBRed_green_blue_alpha(
        r as f64 / 255.,
        g as f64 / 255.,
        b as f64 / 255.,
        alpha,
    )
}

fn circle(x: f64, y: f64, radius: f64) -> Retained<NSBezierPath> {
    NSBezierPath::bezierPathWithOvalInRect(rect(x - radius, y - radius, radius * 2., radius * 2.))
}

fn draw_dot(style: Style, pressed: bool, pulse: Option<f64>) {
    color(Rgb(15, 23, 42), 0.45).setFill();
    circle(32., 32., 8.).fill();
    color(style.color, 0.98).setFill();
    circle(32., 32., 6.5).fill();
    if pressed {
        color(style.pressed_color, 1.).setFill();
        circle(32., 32., 5.).fill();
    }
    if let Some(progress) = pulse {
        color(style.pressed_color, (1. - progress) * 0.8).setStroke();
        let ring = circle(32., 32., 10. + 17. * progress);
        ring.setLineWidth(1.5);
        ring.stroke();
    }
}

fn draw_trail(trail: &Snapshot, style: Style) {
    let options = style.trail.normalized();
    let opacity = options.opacity_percent as f64 / 100.;
    if let [(x, y, life)] = trail.points.as_slice() {
        color(style.trail_color, *life as f64 * opacity).setFill();
        circle(*x as f64, *y as f64, options.radius() as f64).fill();
        return;
    }
    let glow = options.glow_percent as f64 / 100.;
    let widths = [
        (options.glow_radius() as f64 * 2., glow * 0.08),
        (options.width_px as f64 * 2., glow * 0.15),
        (options.width_px as f64, 1.),
    ];
    for (width, strength) in widths.into_iter().filter(|(_, strength)| *strength > 0.) {
        for pair in trail.points.windows(2) {
            let (x1, y1, life1) = pair[0];
            let (x2, y2, life2) = pair[1];
            let path = NSBezierPath::bezierPath();
            path.moveToPoint(NSPoint::new(x1 as f64, y1 as f64));
            path.lineToPoint(NSPoint::new(x2 as f64, y2 as f64));
            path.setLineWidth(width);
            path.setLineCapStyle(NSLineCapStyle::Round);
            color(
                style.trail_color,
                (life1 + life2) as f64 * 0.5 * opacity * strength,
            )
            .setStroke();
            path.stroke();
        }
    }
}
