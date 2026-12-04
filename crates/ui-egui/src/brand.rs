//! The Beholding Christ emblem, drawn from `docs/bc-brand/bc-emblem.svg`. The pictures come from the framework's SVG source, which bounds the decode and draws
//! nothing for bytes it cannot read.

use craft::ui::contract::Show as _;
use craft::ui::display::{Picture, PictureSize};

const MARK: &[u8] = include_bytes!("../../../docs/bc-brand/bc-emblem.svg");

/// The square Beholding Christ emblem at `size`.
pub(crate) fn mark(ui: &mut egui::Ui, size: PictureSize) {
    let _ = Picture::svg("Beholding Christ".to_string(), MARK).extent(size).show(ui);
}
