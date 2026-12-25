use crate::ui::{Colors, DARK, LIGHT};

// Persisted indices 0..=2 belong to System, Light and Dark. Append only.
pub const FIRST: u8 = 3;
pub const NAMES: [&str; 10] = [
    "BlackAndWhite",
    "BlurBlack",
    "BlurWhite",
    "Dark",
    "Gray",
    "Light",
    "Metro Server",
    "Pink",
    "System Dark",
    "System Light",
];

// Convert HTML RGB to a Win32 COLORREF (and vice versa).
pub const fn rgb(value: u32) -> u32 {
    value.swap_bytes() >> 8
}

pub fn dark(color: u32) -> bool {
    (color & 255) * 299 + ((color >> 8) & 255) * 587 + (color >> 16) * 114 < 140000
}

#[test]
fn theme_round_trip() {
    let mut cfg = crate::config::Config::default();
    for i in 0..NAMES.len() {
        cfg.theme = FIRST + i as u8;
        cfg.validate().unwrap();
        let saved = serde_json::to_vec(&cfg).unwrap();
        let loaded: crate::config::Config = serde_json::from_slice(&saved).unwrap();
        assert_eq!(loaded.theme, cfg.theme);
        let c = palette(loaded.theme).unwrap();
        assert_ne!(c.input, c.query);
        assert_ne!(c.selection, c.active);
        assert_ne!(c.highlight, c.active);
    }
    cfg.theme += 1;
    assert!(cfg.validate().is_err());
}

pub fn palette(mode: u8) -> Option<Colors> {
    let index = mode.checked_sub(FIRST)? as usize;
    let mut tint = 0;
    if matches!(index, 8 | 9) {
        let mut opaque = 0;
        unsafe {
            windows_sys::Win32::Graphics::Dwm::DwmGetColorizationColor(&mut tint, &mut opaque);
        }
        tint &= 0xffffff;
        if tint == 0 {
            tint = 0x0078d4;
        }
    }
    // Wox 1.4.1129: background, input, input text, title, subtitle, selection, match.
    let (bg, input, query, text, subtitle, selection, accent) = match index {
        0 => (
            0x000000, 0x000000, 0xffffff, 0xfffff8, 0xd9d9d4, 0x4f6180, 0x91cfff,
        ),
        1 => (
            0x222222, 0x222222, 0xffffff, 0xffffff, 0xcecece, 0x356ef3, 0x9ccaff,
        ),
        2 => (
            0xf5f5f5, 0xf5f5f5, 0x000000, 0x000000, 0x626262, 0x356ef3, 0x165ac8,
        ),
        3 => (
            0x424242, 0x616161, 0xe3e0e3, 0xfffff8, 0xd9d9d4, 0x4f6180, 0x9edaff,
        ),
        4 => (
            0xededed, 0xededed, 0x222222, 0x333333, 0x686868, 0x00aaf6, 0x006696,
        ),
        5 => (
            0xffffff, 0xebebeb, 0x000000, 0x000000, 0x626262, 0x3875d7, 0x165db6,
        ),
        6 => (
            0x001e4e, 0xffffff, 0x000000, 0xf5f5f5, 0xc2c2c2, 0x006ac1, 0x8ad6ff,
        ),
        7 => (
            0x1f1d1f, 0x1f1d1f, 0xcc1081, 0xf5f5f5, 0xc2c2c2, 0xcc1081, 0xff85cc,
        ),
        8 => (
            0x141414, 0x141414, 0xffffff, 0xffffff, 0xcecece, tint, 0x94d5ff,
        ),
        9 => (
            0xffffff, 0xffffff, 0x000000, 0x000000, 0x606060, tint, 0x005cae,
        ),
        _ => return None,
    };
    let base = if dark(rgb(bg)) { DARK } else { LIGHT };
    let (active, highlight) = if dark(rgb(selection)) {
        (0xffffff, 0xffed91)
    } else {
        (0x101820, 0x402060)
    };
    Some(Colors {
        bg: rgb(bg),
        input: rgb(input),
        query: rgb(query),
        text: rgb(text),
        subtitle: rgb(subtitle),
        muted: rgb(subtitle),
        selection: rgb(selection),
        accent: rgb(accent),
        active: rgb(active),
        highlight: rgb(highlight),
        blur: matches!(index, 1 | 2 | 8 | 9),
        edge: if index >= 8 { rgb(tint) } else { base.edge },
        ..base
    })
}
