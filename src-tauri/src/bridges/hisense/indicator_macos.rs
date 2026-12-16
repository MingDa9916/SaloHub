use super::visual::{NoticeStyle, Style};
use parking_lot::Mutex;
use tauri::{AppHandle, Emitter};

pub use super::notice::Notice;

pub struct Indicator {
    app: AppHandle,
    notice_style: Mutex<NoticeStyle>,
}

impl Indicator {
    pub fn new(app: &AppHandle) -> Self {
        Self {
            app: app.clone(),
            notice_style: Mutex::new(NoticeStyle::default()),
        }
    }

    pub fn update(&self, _visible: bool, _position: (i32, i32), _pressed: bool) {}

    pub fn set_style(&self, _style: Style) {}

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
            let _ = self.app.emit("hisense-desktop-notice", serde_json::json!({
                "caption": notice.caption(),
                "description": notice.title(),
                "background": rgb(style.background),
                "text": rgb(style.text),
                "opacity": 1.0 - f64::from(style.transparency_percent.min(100)) / 100.0,
            }));
        }
    }
}
