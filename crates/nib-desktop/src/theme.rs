//! Screen colours. Values are 0x00RRGGBB, the format softbuffer expects.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Theme {
    pub name: &'static str,
    pub background: u32,
    pub text: u32,
    pub dim: u32,
    pub selection: u32,
    /// Draw scanlines and a glow over the text, like a CRT screen.
    pub crt: bool,
}

pub const SAND: Theme = Theme {
    name: "Sand",
    background: 0xCDBE9E,
    text: 0x3A2E22,
    dim: 0x564734,
    selection: 0xA9966F,
    crt: false,
};

pub const PAPER: Theme = Theme {
    name: "Paper",
    background: 0xF4F1EA,
    text: 0x22201C,
    dim: 0x6A645A,
    selection: 0xCFC6B4,
    crt: false,
};

pub const MOSS: Theme = Theme {
    name: "Moss",
    background: 0xB9C4A0,
    text: 0x232B1C,
    dim: 0x465238,
    selection: 0x93A273,
    crt: false,
};

pub const NIGHT: Theme = Theme {
    name: "Night",
    background: 0x16181A,
    text: 0xD8D2C4,
    dim: 0x8F8A7E,
    selection: 0x3B4046,
    crt: false,
};

/// Green phosphor on black, like an old CRT terminal.
pub const PHOSPHOR: Theme = Theme {
    name: "Phosphor",
    background: 0x0A0F0A,
    text: 0x33FF66,
    dim: 0x1E9E46,
    selection: 0x1F4A2A,
    crt: false,
};

/// Phosphor on a CRT: the same colours with scanlines and a glow.
pub const CRT: Theme = Theme {
    name: "CRT",
    crt: true,
    ..PHOSPHOR
};

/// Every theme, for the contrast test.
#[cfg(test)]
pub const THEMES: [Theme; 6] = [SAND, PAPER, MOSS, NIGHT, PHOSPHOR, CRT];

/// The colours for a theme chosen in the core.
pub fn for_choice(choice: nib_core::config::ThemeChoice) -> Theme {
    use nib_core::config::ThemeChoice::*;
    match choice {
        Sand => SAND,
        Paper => PAPER,
        Moss => MOSS,
        Night => NIGHT,
        Phosphor => PHOSPHOR,
        Crt => CRT,
    }
}

impl Theme {
    /// Background for inline code and fenced blocks: halfway to the selection colour.
    pub fn code_background(&self) -> u32 {
        mix(self.background, self.selection, 128)
    }
}

/// Blend `b` over `a` with coverage `t` (0 to 255).
pub fn mix(a: u32, b: u32, t: u8) -> u32 {
    let t = t as u32;
    let ch = |shift: u32| {
        let x = (a >> shift) & 0xFF;
        let y = (b >> shift) & 0xFF;
        ((x * (255 - t) + y * t + 127) / 255) << shift
    };
    ch(16) | ch(8) | ch(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn luminance(c: u32) -> f64 {
        let lin = |v: u32| {
            let s = v as f64 / 255.0;
            if s <= 0.03928 {
                s / 12.92
            } else {
                ((s + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * lin((c >> 16) & 0xFF) + 0.7152 * lin((c >> 8) & 0xFF) + 0.0722 * lin(c & 0xFF)
    }

    fn contrast(a: u32, b: u32) -> f64 {
        let (x, y) = (luminance(a), luminance(b));
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    }

    #[test]
    fn themes_meet_contrast_targets() {
        for t in THEMES {
            assert!(contrast(t.text, t.background) >= 4.5, "{} text", t.name);
            assert!(contrast(t.dim, t.background) >= 4.5, "{} dim", t.name);
            assert!(contrast(t.text, t.selection) >= 4.5, "{} selection", t.name);
        }
    }

    #[test]
    fn mixing() {
        assert_eq!(mix(0x000000, 0xFFFFFF, 0), 0x000000);
        assert_eq!(mix(0x000000, 0xFFFFFF, 255), 0xFFFFFF);
    }
}
