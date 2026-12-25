//! Exact text measurement helpers backed by GPUI's shaped line-layout cache.

use gpui_kit::*;

/// Unwrapped width of `text` in its single-line shaped layout. Newlines are
/// measured separately and the widest line is returned, matching a single-line
/// or naturally wrapping text block's max-content width.
pub(crate) fn measure_text_width(
    window: &Window,
    text: &str,
    size: Pixels,
    weight: FontWeight,
) -> Pixels {
    let mut font = Font::default();
    font.weight = weight;
    let mut widest = px(0.);
    for line in text.split('\n') {
        if line.is_empty() {
            continue;
        }
        let run = TextRun {
            len: line.len(),
            font: font.clone(),
            color: hsla(0., 0., 0., 1.),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let layout = window
            .text_system()
            .layout_line(line.to_string(), size, &[run], None);
        widest = widest.max(layout.width);
    }
    widest
}

/// Widest unwrapped width among a set of labels, for sizing shared containers
/// (menus, dropdown cards) to their longest visible option instead of a
/// language-specific fixed pixel width.
pub(crate) fn max_text_width<I, S>(
    window: &Window,
    labels: I,
    size: Pixels,
    weight: FontWeight,
) -> Pixels
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    labels
        .into_iter()
        .map(|label| measure_text_width(window, label.as_ref(), size, weight))
        .fold(px(0.), |acc, w| acc.max(w))
}
