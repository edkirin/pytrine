//! Installed font families, for the font pickers in the settings.

use std::sync::OnceLock;
use std::time::Instant;

use gpui_kit::*;

/// Characters whose advances are equal in a monospace font.
const PROBE: [char; 4] = ['i', 'm', 'W', '0'];

/// Monospace font families installed on the system, sorted. Detected once
/// (by comparing glyph advances) and cached for the rest of the session.
pub fn monospace_families(cx: &App) -> &'static [String] {
    static CACHE: OnceLock<Vec<String>> = OnceLock::new();
    CACHE.get_or_init(|| {
        let started = Instant::now();
        let text_system = cx.text_system();
        let families: Vec<String> = text_system
            .all_font_names()
            .into_iter()
            .filter(|name| !name.starts_with('.') && is_monospace(text_system, name))
            .collect();
        log::info!(
            "found {} monospace font families in {:?}",
            families.len(),
            started.elapsed()
        );
        families
    })
}

fn is_monospace(text_system: &TextSystem, family: &str) -> bool {
    let id = text_system.resolve_font(&font(family.to_string()));
    // `resolve_font` falls back to another font when the family fails to
    // load; only a direct match is measured.
    if text_system
        .get_font_for_id(id)
        .is_none_or(|f| f.family.as_ref() != family)
    {
        return false;
    }
    let size = px(16.);
    let mut widths = PROBE
        .iter()
        .map(|&ch| text_system.advance(id, size, ch).map(|s| s.width));
    let Some(Ok(first)) = widths.next() else {
        return false;
    };
    widths.all(|w| w.is_ok_and(|w| (w - first).abs() < px(0.01)))
}
