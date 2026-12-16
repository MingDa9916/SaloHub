use super::gesture::Mode;

#[derive(Clone)]
pub enum Notice {
    Mode(Mode),
    Trail(bool),
    Profile(String),
    Action {
        caption: String,
        description: String,
    },
}
impl Notice {
    pub(super) fn title(&self) -> &str {
        match self {
            Self::Mode(mode) => mode.title(),
            Self::Trail(true) => "荧光笔开启",
            Self::Trail(false) => "荧光笔关闭",
            Self::Profile(name) => name.as_str(),
            Self::Action { description, .. } => description.as_str(),
        }
    }
    pub fn action(caption: String, description: String, previous: Option<Self>) -> Self {
        // Keep the result of mode/profile/trail switches, instead of replacing
        // it with the generic action name that initiated the switch.
        let description = match previous {
            Some(result @ (Self::Mode(_) | Self::Trail(_) | Self::Profile(_))) => {
                result.title().to_owned()
            }
            _ => description,
        };
        Self::Action {
            caption,
            description,
        }
    }
    pub(super) fn caption(&self) -> Option<&str> {
        match self {
            Self::Action { caption, .. } => Some(caption.as_str()),
            _ => None,
        }
    }
}
