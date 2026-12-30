//! Where the folders stand and what their buttons show: BuildViewSection of
//! settings_folders.cpp

use crate::{
    kit::lang::t,
    settings::window::{choice, head},
    ui::Rustgram,
};
use gpui::{AnyElement, Context, Div, div, prelude::*, px};

/// ChatsFiltersTabsMode
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Look {
    #[default]
    Usual,
    Text,
    Both,
    Icons,
}

impl Look {
    pub const ALL: [Self; 4] = [Self::Usual, Self::Text, Self::Both, Self::Icons];

    /// Its name in layout.txt
    pub fn name(self) -> &'static str {
        match self {
            Self::Usual => "usual",
            Self::Text => "text",
            Self::Both => "text_and_icons",
            Self::Icons => "icons",
        }
    }

    pub fn parse(name: &str) -> Self {
        Self::ALL.into_iter().find(|look| look.name() == name).unwrap_or_default()
    }

    /// Whether a button shows its icon and its name. The tabs above the chats
    /// have no icons until they are asked for.
    pub fn parts(self, above: bool) -> (bool, bool) {
        match self {
            Self::Usual => (!above, true),
            Self::Text => (false, true),
            Self::Both => (true, true),
            Self::Icons => (true, false),
        }
    }

    fn words(self) -> &'static str {
        match self {
            Self::Usual => t("lng_filters_tabs_default"),
            Self::Text => t("lng_filters_tabs_text"),
            Self::Both => t("lng_filters_tabs_text_icons"),
            Self::Icons => t("lng_filters_tabs_icons"),
        }
    }
}

impl Rustgram {
    /// The rows of the choice. They fit a page of the settings as well.
    pub fn folder_look_rows(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let (above, now) = (self.layout.folders_on_top, self.layout.folders_look);
        let mut rows = vec![head(t("lng_filters_view_subtitle")).into_any_element()];
        for (id, words, on_top) in [
            ("folders-left", t("lng_filters_vertical"), false),
            ("folders-above", t("lng_filters_horizontal"), true),
        ] {
            let row = choice(id, words, above == on_top);
            let row = row.on_click(cx.listener(move |this, _, _, cx| {
                this.change_layout(|layout| layout.folders_on_top = on_top, cx)
            }));
            rows.push(row.into_any_element());
        }
        rows.push(head(t("lng_filters_tabs_subtitle")).into_any_element());
        for look in Look::ALL {
            let row = choice(format!("folders-{}", look.name()), look.words(), now == look);
            let row = row.on_click(cx.listener(move |this, _, _, cx| {
                this.change_layout(|layout| layout.folders_look = look, cx)
            }));
            rows.push(row.into_any_element());
        }
        rows
    }

    pub fn folder_look_box(&self, cx: &mut Context<Self>) -> Div {
        div().mx(px(-22.)).children(self.folder_look_rows(cx))
    }
}
