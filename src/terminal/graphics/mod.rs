//! Terminal graphics shared by the contrast and drawing paths.
mod paint;
pub use paint::paint;
/// ⏺ (Claude Code marks every step with it): few terminal fonts have it, and
/// the fallback may draw nothing.
const RECORD: char = '\u{23FA}';

/// Classify a single cell without building the paths used to paint it.
pub fn is_sprite(text: &str) -> bool {
    let mut chars = text.chars();
    matches!(
        (chars.next(), chars.next()),
        (
            Some(
                '\u{2500}'..='\u{2570}'
                | '\u{2574}'..='\u{259f}'
                | '\u{2800}'..='\u{28ff}'
                | '\u{e0b0}'..='\u{e0bf}'
                | RECORD,
            ),
            None,
        )
    )
}
