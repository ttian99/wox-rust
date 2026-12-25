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

pub fn parse(raw: &str) -> Result<Option<[u32; 3]>, String> {
    if raw.trim().is_empty() {
        return Ok(None);
    }
    let invalid = "请填写三个颜色值 / Expected #RRGGBB #RRGGBB #RRGGBB";
    let mut words = raw.split_whitespace();
    let mut colors = [0; 3];
    for c in &mut colors {
        let hex = words
            .next()
            .and_then(|x| x.strip_prefix('#'))
            .filter(|s| s.len() == 6 && s.bytes().all(|b| b.is_ascii_hexdigit()))
            .ok_or(invalid)?;
        *c = rgb(u32::from_str_radix(hex, 16).map_err(|_| invalid)?);
    }
    if words.next().is_some() {
        return Err(invalid.into());
    }
    if dark(colors[0]) == dark(colors[1]) {
        return Err("请使用明暗不同的背景和文字 / Choose contrasting text".into());
    }
    Ok(Some(colors))
}
fn blend(a: u32, b: u32, percent: u32) -> u32 {
    [0, 8, 16]
        .into_iter()
        .map(|s| (((a >> s & 255) * percent + (b >> s & 255) * (100 - percent)) / 100) << s)
        .sum()
}
pub fn preview(mut c: Colors, raw: &str, alpha: u32, base: u32) -> Colors {
    if let Ok(Some([bg, fg, accent])) = parse(raw) {
        c.bg = bg;
        c.input = bg;
        c.text = fg;
        c.query = fg;
        c.accent = accent;
        c.side = blend(accent, bg, 12);
        c.selection = blend(accent, bg, 28);
        c.active = fg;
        c.highlight = accent;
        c.subtitle = blend(fg, bg, 80);
        c.muted = c.subtitle;
        c.edge = blend(fg, bg, 25);
    }
    for color in [
        &mut c.bg,
        &mut c.input,
        &mut c.text,
        &mut c.query,
        &mut c.accent,
        &mut c.side,
        &mut c.selection,
        &mut c.active,
        &mut c.highlight,
        &mut c.subtitle,
        &mut c.muted,
        &mut c.edge,
    ] {
        *color = blend(*color, base, alpha);
    }
    c
}
