//! Help ▸ About: the framework's hosted About dialog over the app's info and the baked credits.

use craft::behavior::IconId;
use craft::ui::patterns::form_dialogs::{AboutImage, AboutInfo, AboutLink, AboutTab, HostedAbout};

use crate::PdfCraftApp;

/// The Beholding Christ emblem; the framework draws it through its SVG picture.
const MARK: &[u8] = include_bytes!("../../../../docs/bc-brand/bc-emblem.svg");
/// The emblem's version for a dark theme.
const MARK_DARK: &[u8] = include_bytes!("../../../../docs/bc-brand/bc-emblem-dark.svg");

/// What the About tab shows: the app's name, blurb and version, the Beholding Christ emblem, and the links.
fn info() -> AboutInfo {
    let info = AboutInfo::new(
        "Beholding Christ PDF Studio",
        tl!("A PDF workbench with Claude built in, based on the open-source PdfCraft (MIT OR Apache-2.0)."),
        pdfcraft_engine::build_info::version(),
    )
    .mark(AboutImage::svg("Beholding Christ", MARK))
    .part_of(AboutImage::svg("Beholding Christ", MARK).dark(MARK_DARK))
    .built_with("Rendering: hayro (bootstrap) · UI: egui · Icons: Lucide (ISC) · Fonts: Inter, JetBrains Mono, Dancing Script (OFL)");
    info.links(pdfcraft_engine::links::LINKS.iter().enumerate().map(|(i, l)| {
        let label = tl!(l.label);
        AboutLink::new(label.to_string(), l.url).icon(IconId::new(l.icon))
    }))
}

impl PdfCraftApp {
    /// Opens the About window on `tab` (Help ▸ About, `help.about`).
    pub(crate) fn open_about(&mut self, tab: AboutTab) {
        crate::dialogs::host::open(self, HostedAbout::new(info(), crate::credits_data::credits()).tab(tab));
    }

    /// Opens the link the user activated in the About window, the way the `help.*` link commands do.
    pub(crate) fn about_pass(&mut self, _ctx: &egui::Context) {
        let Some(url) = self.dialogs.get_mut::<HostedAbout>().and_then(HostedAbout::take_link) else {
            return;
        };
        self.open_url(&url);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn about_community_links_keep_their_icons_and_destinations() {
        let info = super::info();
        assert_eq!(info.links.len(), pdfcraft_engine::links::LINKS.len());
        for (shown, expected) in info.links.iter().zip(pdfcraft_engine::links::LINKS) {
            assert_eq!(shown.url, expected.url);
            assert_eq!(shown.icon, Some(craft::behavior::IconId::new(expected.icon)));
        }
    }
}
