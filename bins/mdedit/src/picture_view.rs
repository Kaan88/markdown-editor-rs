//! A picture of the preview opened whole (work plan phase 3, item 1; D-345): a click on a
//! picture in the Markdown preview shows it over the window, the window dimmed behind it by the
//! toolkit's scrim, at its own size or shrunk to fit. Escape or any click closes it. Nothing is
//! read here: the preview's server gives the picture's pixels with the click
//! (`mdshared-md-preview`'s `Update::picture`).

use mdshared_ui::gfx::{Painter, Rect};
use mdshared_ui::theme::Palette;
use mdview_preview::Picture;

/// The room kept round the picture, logical px.
pub const MARGIN: f32 = 24.0;

/// The picture on show, with a number of its own so the frame knows a new one from the last.
pub struct PictureView {
    pub picture: Picture,
    pub serial: u64,
}

/// Where a picture `width` by `height` device pixels stands in a window `w` by `h` logical px at
/// `scale`: at its own size (one pixel of it on one pixel of the screen), shrunk to fit inside
/// [`MARGIN`] when it is larger, its proportions kept, in the middle. Never enlarged.
pub fn place(width: u32, height: u32, w: f32, h: f32, scale: f32) -> Rect {
    let scale = if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    };
    let (pw, ph) = (width.max(1) as f32 / scale, height.max(1) as f32 / scale);
    let (aw, ah) = ((w - 2.0 * MARGIN).max(1.0), (h - 2.0 * MARGIN).max(1.0));
    let k = (aw / pw).min(ah / ph).min(1.0);
    let (dw, dh) = (pw * k, ph * k);
    // On whole device pixels, so a picture at its own size is not resampled.
    let snap = |v: f32| (v * scale).round() / scale;
    Rect::new(snap((w - dw) / 2.0), snap((h - dh) / 2.0), dw, dh)
}

/// Draws the view over everything: the scrim over the whole window, then the picture.
pub fn draw(p: &mut Painter, pal: &Palette, view: &PictureView, w: f32, h: f32, scale: f32) {
    let window = Rect::new(0.0, 0.0, w, h);
    mdshared_ui::overlay::draw_scrim(p, pal, window, 0.0, 1.0);
    let pic = &view.picture;
    let r = place(pic.width, pic.height, w, h, scale);
    p.image(&pic.rgba, pic.width, pic.height, r, 0.0, 1.0);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_is_shown_at_its_own_size_or_shrunk_to_fit_never_enlarged() {
        // Small: its own size, in the middle.
        let r = place(200, 100, 1280.0, 800.0, 1.0);
        assert_eq!((r.w, r.h), (200.0, 100.0));
        assert_eq!((r.x, r.y), (540.0, 350.0));
        // At scale 2 one pixel of it is one pixel of the screen: half as many logical px.
        let r = place(200, 100, 1280.0, 800.0, 2.0);
        assert_eq!((r.w, r.h), (100.0, 50.0));
        // Large: shrunk inside the margin, its proportions kept.
        let r = place(3200, 1800, 1280.0, 800.0, 1.0);
        assert!((r.w - (1280.0 - 2.0 * MARGIN)).abs() < 0.01, "{r:?}");
        assert!((r.w / r.h - 16.0 / 9.0).abs() < 0.01, "{r:?}");
        let r = place(900, 3000, 1280.0, 800.0, 1.0);
        assert!((r.h - (800.0 - 2.0 * MARGIN)).abs() < 0.01, "{r:?}");
        // A window smaller than the margins, or a scale that is no number, still places it.
        let r = place(100, 100, 10.0, 10.0, f32::NAN);
        assert!(r.w > 0.0 && r.h > 0.0, "{r:?}");
    }
}
