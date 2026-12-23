use gpui::{Hsla, Rgba, rgb, rgba};

/// Obsidian glass-inspired dark theme tokens modeled after the `designinspo` references.
pub struct Theme;

impl Theme {
    // Layered translucent obsidian surfaces (allows OS glass vibrancy when blurred)
    pub fn bg_window() -> Rgba {
        rgba(0x09090be6)
    }
    pub fn bg_window_opaque() -> Rgba {
        rgb(0x09090b)
    }
    pub fn bg_sidebar() -> Rgba {
        rgba(0x0d0d11d9)
    }
    pub fn bg_canvas() -> Rgba {
        rgba(0x101014d4)
    }
    pub fn bg_card() -> Rgba {
        rgba(0x16161ceb)
    }
    pub fn bg_card_elevated() -> Rgba {
        rgba(0x1b1b23f4)
    }
    pub fn bg_card_subtle() -> Rgba {
        rgba(0x1e1e269e)
    }
    pub fn bg_input() -> Rgba {
        rgba(0x0b0b10d4)
    }
    pub fn bg_hover() -> Rgba {
        rgba(0xffffff0e)
    }
    pub fn bg_selected() -> Rgba {
        rgba(0xffffff18)
    }
    pub fn bg_modal_backdrop() -> Rgba {
        rgba(0x040407c4)
    }

    // Hairline glass borders
    pub fn border_subtle() -> Rgba {
        rgba(0xffffff13)
    }
    pub fn border_default() -> Rgba {
        rgba(0xffffff1f)
    }
    pub fn border_glass() -> Rgba {
        rgba(0xffffff24)
    }
    pub fn border_focus() -> Rgba {
        rgba(0xf9731670)
    }

    // High-contrast monochrome typography
    pub fn text_primary() -> Rgba {
        rgb(0xf4f4f5)
    }
    pub fn text_secondary() -> Rgba {
        rgb(0xa1a1aa)
    }
    pub fn text_muted() -> Rgba {
        rgb(0x71717a)
    }
    pub fn text_dim() -> Rgba {
        rgb(0x52525b)
    }

    // Stark white primary CTA button (signature designinspo look)
    pub fn btn_primary_bg() -> Rgba {
        rgb(0xf4f4f5)
    }
    pub fn btn_primary_hover() -> Rgba {
        rgb(0xffffff)
    }
    pub fn btn_primary_fg() -> Rgba {
        rgb(0x09090b)
    }

    // Secondary frosted ghost button
    pub fn btn_secondary_bg() -> Rgba {
        rgba(0xffffff0b)
    }
    pub fn btn_secondary_hover() -> Rgba {
        rgba(0xffffff15)
    }

    // Semantic accents (restrained)
    pub fn emerald() -> Rgba {
        rgb(0x10b981)
    }
    pub fn emerald_soft() -> Rgba {
        rgba(0x10b98122)
    }
    pub fn amber() -> Rgba {
        rgb(0xf59e0b)
    }
    pub fn amber_soft() -> Rgba {
        rgba(0xf59e0b22)
    }
    pub fn crimson() -> Rgba {
        rgb(0xef4444)
    }
    pub fn crimson_soft() -> Rgba {
        rgba(0xef444424)
    }
    pub fn sky() -> Rgba {
        rgb(0x38bdf8)
    }
    pub fn sky_soft() -> Rgba {
        rgba(0x38bdf822)
    }
    pub fn violet() -> Rgba {
        rgb(0x8b5cf6)
    }
    pub fn violet_soft() -> Rgba {
        rgba(0x8b5cf624)
    }
    pub fn fox_orange() -> Rgba {
        rgb(0xf97316)
    }
    pub fn fox_orange_soft() -> Rgba {
        rgba(0xf9731622)
    }

    pub fn with_alpha(color: Rgba, alpha: f32) -> Hsla {
        let mut hsla: Hsla = color.into();
        hsla.a = alpha.clamp(0.0, 1.0);
        hsla
    }
}
