use super::*;
use std::cell::RefCell;
use windows_sys::Win32::UI::{Controls::*, Shell::*};

thread_local! {
    static OPEN_CHOICE: Cell<Option<(HWND,isize)>> = const {Cell::new(None)};
    static ITEMS: RefCell<Vec<(i32, RECT)>> = const {RefCell::new(Vec::new())};
    static PREVIEW: Cell<u8> = const {Cell::new(0)};
}
pub(super) unsafe fn fonts(h: HWND) {
    let d = GetDpiForWindow(h) as i32;
    let create = |size: i32, weight| {
        CreateFontW(
            -size * d / 96,
            0,
            0,
            0,
            weight,
            0,
            0,
            0,
            1,
            0,
            0,
            5,
            0,
            w!("Microsoft YaHei UI"),
        )
    };
    let body = create(14, 400);
    let heading = create(21, 600);
    let hint = create(12, 400);
    let group = create(15, 600);
    if [body, heading, hint, group].iter().any(|f| f.is_null()) {
        for f in [body, heading, hint, group] {
            DeleteObject(f);
        }
        return;
    }
    let mut previous = Vec::new();
    for (window, font) in [
        (h, body),
        (GetDlgItem(h, 61), heading),
        (GetDlgItem(h, 64), hint),
        (GetDlgItem(h, 73), group),
    ] {
        previous.push(SetWindowLongPtrW(window, GWLP_USERDATA, font as _));
    }
    let items = ITEMS.with_borrow(|v| v.clone());
    for (id, _) in items {
        let font = match id {
            61 | 62 => heading,
            64 | 65 | 200..=206 | 151 | 121 | 78 => hint,
            73 | 74 | 150 | 152 | 153 => group,
            _ => body,
        };
        SendDlgItemMessageW(h, id, WM_SETFONT, font as _, 1);
        if matches!(id, 12 | 20 | 35 | 193 | 198) {
            SendDlgItemMessageW(h, id, CB_SETITEMHEIGHT, 0, (32 * d / 96) as _);
            SendDlgItemMessageW(h, id, CB_SETITEMHEIGHT, usize::MAX, (26 * d / 96) as _);
        }
        if matches!(id, 90 | 110 | 130) {
            SendDlgItemMessageW(h, id, LB_SETITEMHEIGHT, 0, (32 * d / 96) as _);
        }
    }
    for old in previous {
        if old != 0 {
            DeleteObject(old as _);
        }
    }
}
pub(super) unsafe fn list_menu(h: HWND, list: HWND, coords: isize) -> Result<(), String> {
    let editor = match GetDlgCtrlID(list) {
        90 => ALIAS,
        110 => WEB,
        130 => PLUGIN,
        _ => return Ok(()),
    };
    let mut pt = POINT {
        x: coords as i16 as i32,
        y: (coords >> 16) as i16 as i32,
    };
    if coords == -1 {
        let index = SendMessageW(list, LB_GETCURSEL, 0, 0);
        if index < 0 {
            return Ok(());
        }
        let mut r: RECT = std::mem::zeroed();
        SendMessageW(list, LB_GETITEMRECT, index as _, &mut r as *mut _ as _);
        pt = POINT {
            x: r.left + 16,
            y: r.bottom,
        };
        ClientToScreen(list, &mut pt);
    } else {
        let mut local = pt;
        ScreenToClient(list, &mut local);
        let pos = (local.x as u16 as isize) | ((local.y as u16 as isize) << 16);
        let hit = SendMessageW(list, LB_ITEMFROMPOINT, 0, pos);
        if hit >> 16 != 0 {
            return Ok(());
        }
        let mut r: RECT = std::mem::zeroed();
        if SendMessageW(list, LB_GETITEMRECT, hit as _, &mut r as *mut _ as _) < 0
            || local.y >= r.bottom
        {
            return Ok(());
        }
        SendMessageW(list, LB_SETCURSEL, hit as _, 0);
        editor.edit(h, 0)?;
    }
    let en = panel::appearance(|cfg| cfg.english);
    let menu = CreatePopupMenu();
    if menu.is_null() {
        return Ok(());
    }
    for (i, title) in (if en {
        ["Edit", "Duplicate", "Delete"]
    } else {
        ["编辑", "创建副本", "删除"]
    })
    .iter()
    .enumerate()
    {
        AppendMenuW(menu, MF_STRING, i + 1, wide(title).as_ptr());
    }
    if editor.base == 130 {
        AppendMenuW(
            menu,
            MF_STRING,
            4,
            if en {
                w!("Open folder")
            } else {
                w!("打开所在目录")
            },
        );
    }
    let id = TrackPopupMenu(
        menu,
        TPM_RETURNCMD | TPM_RIGHTBUTTON,
        pt.x,
        pt.y,
        0,
        h,
        null(),
    );
    DestroyMenu(menu);
    match id {
        1 => {
            SetFocus(GetDlgItem(h, editor.base + 2));
        }
        2 => {
            let value = text(h, editor.base + 2);
            editor.edit(h, 6)?;
            SetDlgItemTextW(h, editor.base + 2, wide(&value).as_ptr());
        }
        3 => editor.edit(h, 4)?,
        4 => open_folder(
            std::path::Path::new(&text(h, 132))
                .parent()
                .map(|p| p.to_owned()),
        )?,
        _ => {}
    }
    Ok(())
}
unsafe extern "system" fn slider(h: HWND, m: u32, a: usize, b: isize, _: usize, _: usize) -> isize {
    if matches!(m, WM_PAINT | WM_PRINTCLIENT) {
        paint_dc(h, m, a, |dc, r| {
            let c = THEME.get();
            let d = GetDpiForWindow(h) as i32;
            let px = |n: i32| n * d / 96;
            SetDCBrushColor(dc, c.bg);
            FillRect(dc, &r, GetStockObject(DC_BRUSH));
            let mut thumb: RECT = std::mem::zeroed();
            SendMessageW(h, TBM_GETTHUMBRECT, 0, &mut thumb as *mut _ as _);
            let x = (thumb.left + thumb.right) / 2;
            let y = r.bottom / 2;
            let line = RECT {
                left: px(6),
                right: r.right - px(6),
                top: y - px(2),
                bottom: y + px(2),
            };
            panel::pill(dc, line, px(4), c.edge);
            if x > line.left {
                panel::pill(dc, RECT { right: x, ..line }, px(4), c.accent);
            }
            for (size, color) in [(9, c.edge), (8, c.bg), (6, c.accent)] {
                let n = px(size);
                panel::pill(
                    dc,
                    RECT {
                        left: x - n,
                        right: x + n,
                        top: y - n,
                        bottom: y + n,
                    },
                    2 * n,
                    color,
                );
            }
            if GetFocus() == h {
                DrawFocusRect(dc, &r);
            }
        });
        return 0;
    }
    let result = DefSubclassProc(h, m, a, b);
    if matches!(
        m,
        WM_SETFOCUS | WM_KILLFOCUS | WM_LBUTTONUP | WM_KEYUP | TBM_SETPOS
    ) {
        InvalidateRect(h, null(), 0);
    }
    result
}
pub(super) unsafe fn list_row(h: HWND, item: &DRAWITEMSTRUCT) {
    if item.itemID == u32::MAX {
        return;
    }
    let dc = item.hDC;
    let c = THEME.get();
    let saved = SaveDC(dc);
    let r = item.rcItem;
    let active = item.itemState & ODS_SELECTED != 0;
    SetDCBrushColor(dc, c.side);
    FillRect(dc, &r, GetStockObject(DC_BRUSH));
    if active {
        let mut row = r;
        let d = GetDpiForWindow(h) as i32;
        InflateRect(&mut row, -2 * d / 96, -2 * d / 96);
        panel::pill(dc, row, 10 * d / 96, c.selection);
    }
    let index = item.itemID as usize;
    let count = SendMessageW(item.hwndItem, LB_GETTEXTLEN, index, 0);
    if count >= 0 {
        let mut buf = vec![0u16; count as usize + 1];
        SendMessageW(item.hwndItem, LB_GETTEXT, index, buf.as_mut_ptr() as _);
        let row = String::from_utf16_lossy(&buf[..count as usize]);
        if let Some((key, value)) = row.split_once(char::is_whitespace) {
            let px = |n: i32| n * GetDpiForWindow(h) as i32 / 96;
            let x = r.left + px(12);
            let (kind, key) = match item.CtlID {
                130 => (
                    if key.starts_with('+') { "ON" } else { "OFF" },
                    key.trim_start_matches(['+', '-']),
                ),
                110 => ("WEB", key),
                _ => (
                    if value.starts_with('>') {
                        "CMD"
                    } else if value.contains("://") {
                        "URL"
                    } else {
                        "PATH"
                    },
                    key,
                ),
            };
            label(
                dc,
                RECT {
                    left: x,
                    right: x + px(124),
                    ..r
                },
                key,
                if active { c.accent } else { c.text },
                0,
            );
            label(
                dc,
                RECT {
                    left: x + px(132),
                    right: x + px(188),
                    ..r
                },
                kind,
                c.accent,
                0,
            );
            label(
                dc,
                RECT {
                    left: x + px(196),
                    right: r.right - px(8),
                    ..r
                },
                value,
                c.muted,
                0,
            );
        }
    }
    RestoreDC(dc, saved);
}
pub(super) unsafe fn drop_dirs(h: HWND, drop: HDROP) {
    let mut all = lines(&text(h, 31));
    for i in 0..DragQueryFileW(drop, u32::MAX, null_mut(), 0) {
        let n = DragQueryFileW(drop, i, null_mut(), 0);
        let mut path = vec![0; n as usize + 1];
        DragQueryFileW(drop, i, path.as_mut_ptr(), n + 1);
        let path = String::from_utf16_lossy(&path[..n as usize]);
        if std::path::Path::new(&path).is_dir()
            && !all.iter().any(|p| p.eq_ignore_ascii_case(&path))
        {
            all.push(path);
        }
    }
    DragFinish(drop);
    SetDlgItemTextW(h, 31, wide(&all.join("\r\n")).as_ptr());
}
pub(super) unsafe fn folder_action(h: HWND, remove: bool) -> Result<(), String> {
    let edit = GetDlgItem(h, 31);
    let index = SendMessageW(edit, EM_LINEFROMCHAR, usize::MAX, 0) as usize;
    let raw = text(h, 31);
    let mut all: Vec<_> = raw.split("\r\n").collect();
    let path = all
        .get(index)
        .map(|v| v.trim())
        .filter(|s| !s.is_empty())
        .ok_or("请选择目录 / Select a folder")?;
    if !remove {
        return open_folder(Some(path.into()));
    }
    all.remove(index);
    SetDlgItemTextW(h, 31, wide(&all.join("\r\n")).as_ptr());
    Ok(())
}
pub(super) unsafe fn tile(h: HWND, item: &DRAWITEMSTRUCT) {
    let dc = item.hDC;
    let saved = SaveDC(dc);
    let id = item.CtlID as i32;
    let px = |n: i32| n * GetDpiForWindow(h) as i32 / 96;
    let mut r = item.rcItem;
    let c = THEME.get();
    let index = if id == 173 {
        selected()
    } else {
        (id - 160) as u8
    };
    let mut theme = crate::ui::palette(index);
    let active = index == selected();
    SetDCBrushColor(dc, c.bg);
    FillRect(dc, &r, GetStockObject(DC_BRUSH));
    let font = |n| {
        CreateFontW(
            -px(n),
            0,
            0,
            0,
            400,
            0,
            0,
            0,
            1,
            0,
            0,
            5,
            0,
            w!("Microsoft YaHei UI"),
        )
    };
    if id == 173 {
        let radius = px(2 * text(h, 221).parse::<i32>().unwrap_or(8).clamp(0, 16));
        let alpha = text(h, 38).parse::<u32>().unwrap_or(100).clamp(70, 100);
        theme = crate::themes::preview(theme, &text(h, 220), alpha, c.side);
        let width = text(h, 36).parse::<i32>().unwrap_or(800).clamp(480, 1200);
        let inset = (r.right - r.left) * (1200 - width) / 3000;
        InflateRect(&mut r, -inset, 0);
        panel::pill(dc, r, radius, theme.edge);
        InflateRect(&mut r, -1, -1);
        panel::pill(dc, r, radius, theme.bg);
        let q = RECT {
            left: r.left + px(5),
            right: r.right - px(5),
            top: r.top + px(3),
            bottom: r.top + px(29),
        };
        panel::pill(dc, q, px(6), theme.input);
        let row = RECT {
            top: q.bottom + px(2),
            bottom: r.bottom - px(4),
            ..q
        };
        panel::pill(dc, row, px(8), theme.selection);
        let size = text(h, 37).parse::<i32>().unwrap_or(17).clamp(14, 19);
        let title = font(size);
        let small = font(text(h, 219).parse::<i32>().unwrap_or(12).clamp(11, 16));
        SelectObject(dc, title);
        let left = q.left + px(10);
        label(dc, RECT { left, ..q }, "wox", theme.query, 0);
        let mut name = RECT {
            left,
            bottom: row.top + px(24),
            ..row
        };
        label(dc, name, "Wox", theme.highlight, 0);
        let mut size = std::mem::zeroed();
        GetTextExtentPoint32W(dc, w!("Wox"), 3, &mut size);
        name.left += size.cx;
        label(dc, name, " Rust", theme.active, 0);
        SelectObject(dc, small);
        label(
            dc,
            RECT {
                left,
                top: name.bottom,
                ..row
            },
            r"C:\Apps\Wox\wox-rust.exe",
            theme.active,
            0,
        );
        RestoreDC(dc, saved);
        DeleteObject(title);
        DeleteObject(small);
    } else {
        let small = font(11);
        SelectObject(dc, small);
        let title = RECT {
            top: r.bottom - px(19),
            ..r
        };
        r.bottom = title.top;
        panel::pill(dc, r, px(10), if active { c.accent } else { c.edge });
        InflateRect(
            &mut r,
            -px(if active { 3 } else { 1 }),
            -px(if active { 3 } else { 1 }),
        );
        panel::pill(dc, r, px(8), theme.bg);
        InflateRect(&mut r, -px(5), -px(3));
        let mid = (r.top + r.bottom) / 2;
        panel::pill(dc, RECT { top: mid, ..r }, px(3), theme.selection);
        for (y, len, col) in [
            (r.top + px(2), 3, theme.query),
            (mid + px(3), 2, theme.active),
        ] {
            panel::pill(
                dc,
                RECT {
                    left: r.left + px(3),
                    top: y,
                    right: r.left + (r.right - r.left) * len / 4,
                    bottom: y + px(3),
                },
                px(2),
                col,
            );
        }
        label(
            dc,
            title,
            &text(h, id),
            if active { c.accent } else { c.muted },
            DT_CENTER,
        );
        if item.itemState & 16 != 0 {
            DrawFocusRect(dc, &title);
        }
        RestoreDC(dc, saved);
        DeleteObject(small);
    }
}
pub(super) unsafe fn sync_bar(h: HWND, id: i32) {
    if let Ok(n) = text(h, id).parse::<i32>() {
        SendDlgItemMessageW(
            h,
            if id == 219 { 183 } else { id + 144 },
            TBM_SETPOS,
            1,
            n as isize,
        );
    }
    let sample = GetDlgItem(h, 173);
    if !sample.is_null() {
        InvalidateRect(sample, null(), 0);
    }
}
pub(super) unsafe fn search(h: HWND, next: bool) {
    let input = text(h, 66).trim().to_lowercase();
    if input.is_empty() {
        clear_match(h);
        footer_hint(h, false);
        return;
    }
    let mut matches = Vec::new();
    for (i, ids) in PAGES.iter().enumerate() {
        for id in ids.iter().copied().chain([40 + i as i32]) {
            if !text(h, id).to_lowercase().contains(&input) {
                continue;
            }
            let target = match id {
                70 => 10,
                71 => 11,
                72 => 12,
                73 => 190,
                194 => 193,
                195 => 20,
                74 => 24,
                75 => 31,
                76 => 32,
                77 => 33,
                79 => 110,
                80 => 111,
                120 => 112,
                81 => 35,
                82..=84 => id - 46,
                85 => 219,
                86 => 90,
                87 => 91,
                88 => 92,
                138 => 130,
                139 => 131,
                140 => 132,
                222 => 220,
                223 => 221,
                228 => 229,
                230 => 231,
                78 => 226,
                89 => 91,
                121 => 112,
                234 => 233,
                235 => 236,
                150 => 23,
                151 => 50,
                208 => 209,
                241 => 242,
                243 => 244,
                247 => 248,
                152 => 212,
                153 => 51,
                200..=205 => id - 176,
                _ => id,
            };
            if !matches.contains(&(i, target)) {
                matches.push((i, target));
            }
        }
    }
    if !matches.is_empty() {
        let index = if next && MATCH.get() != 0 {
            matches
                .iter()
                .position(|x| x.1 == MATCH.get())
                .map_or(0, |i| {
                    if GetFocus() == GetDlgItem(h, 66) {
                        i
                    } else {
                        (i + 1) % matches.len()
                    }
                })
        } else {
            0
        };
        let (i, id) = matches[index];
        page(h, 40 + i);
        MATCH.set(id);
        let ctrl = GetDlgItem(h, id);
        reveal(h, ctrl);
        InvalidateRect(h, null(), 1);
        if next {
            SetFocus(ctrl);
        }
        return;
    }
    MATCH.set(0);
    InvalidateRect(h, null(), 1);
    footer_hint(h, true);
}
pub(super) unsafe fn clear_match(h: HWND) {
    if MATCH.replace(0) != 0 {
        InvalidateRect(h, null(), 1);
    }
}
pub(super) fn reset() {
    MATCH.set(0);
    ITEMS.with_borrow_mut(Vec::clear);
}
pub(super) fn selected() -> u8 {
    PREVIEW.get()
}
pub(super) unsafe fn select(h: HWND, mode: u8) {
    PREVIEW.set(mode);
    for id in 160..=173 {
        let ctrl = GetDlgItem(h, id);
        if !ctrl.is_null() {
            InvalidateRect(ctrl, null(), 1);
        }
    }
}
pub(super) unsafe fn register(
    child: HWND,
    id: i32,
    kind: &str,
    (x, y, w, h): (i32, i32, i32, i32),
    style: u32,
) {
    ITEMS.with_borrow_mut(|v| {
        v.push((
            id,
            RECT {
                left: x,
                top: y,
                right: x + w,
                bottom: y + h,
            },
        ))
    });
    if kind == "BUTTON" && style == 3 {
        SetWindowSubclass(child, Some(toggle), 1, 0);
    }
    if (180..=183).contains(&id) {
        SetWindowSubclass(child, Some(slider), 1, 0);
    }
    if kind == "EDIT" && w > 0 {
        SendMessageW(child, EM_SETMARGINS, 3, 0);
        SetWindowSubclass(child, Some(field), 1, 0);
    } else if kind == "LISTBOX" {
        SetWindowSubclass(child, Some(field), 1, 1);
    } else if kind == "COMBOBOX" {
        SetWindowSubclass(child, Some(combo), 1, 0);
        let list = popup_list(child);
        if !list.is_null() {
            SetWindowSubclass(list, Some(popup_frame), 1, 0);
        }
    }
}
thread_local! {
    static SCROLLING:Cell<bool>=const{Cell::new(false)};
    static MATCH:Cell<i32>=const{Cell::new(0)};
}
unsafe fn axis(h: HWND, bar: i32, size: i32, min: i32) -> i32 {
    let mut info: SCROLLINFO = std::mem::zeroed();
    info.cbSize = std::mem::size_of::<SCROLLINFO>() as _;
    info.fMask = SIF_RANGE | SIF_PAGE;
    info.nMax = min - 1;
    info.nPage = size.max(1) as _;
    SetScrollInfo(h, bar, &info, 1);
    GetScrollPos(h, bar)
}
pub(super) unsafe fn scroll_page(h: HWND, bar: i32, code: usize) {
    let mut info: SCROLLINFO = std::mem::zeroed();
    info.cbSize = std::mem::size_of::<SCROLLINFO>() as _;
    info.fMask = SIF_ALL;
    GetScrollInfo(h, bar, &mut info);
    let step = GetDpiForWindow(h) as i32 / 3;
    let n = match code & 65535 {
        0 => info.nPos - step,
        1 => info.nPos + step,
        2 => info.nPos - info.nPage as i32,
        3 => info.nPos + info.nPage as i32,
        4 | 5 => info.nTrackPos,
        6 => 0,
        7 => info.nMax,
        _ => return,
    };
    SetScrollPos(h, bar, n, 1);
    layout(h);
}
pub(super) unsafe fn reveal(h: HWND, child: HWND) {
    if child == GetDlgItem(h, 66) {
        SetScrollPos(h, SB_VERT, 0, 1);
        layout(h);
    }
    let mut r = std::mem::zeroed();
    let mut client = std::mem::zeroed();
    GetClientRect(h, &mut client);
    GetWindowRect(child, &mut r);
    MapWindowPoints(null_mut(), h, (&mut r as *mut RECT).cast(), 2);
    let mut moved = false;
    for (bar, start, end, limit) in [
        (SB_VERT, r.top, r.bottom, client.bottom),
        (SB_HORZ, r.left, r.right, client.right),
    ] {
        let delta = if start < 0 {
            start - 6
        } else if end > limit {
            end - limit + 6
        } else {
            0
        };
        if delta != 0 {
            SetScrollPos(h, bar, GetScrollPos(h, bar) + delta, 1);
            moved = true;
        }
    }
    if moved {
        layout(h)
    }
}
pub(super) unsafe fn layout(h: HWND) {
    if SCROLLING.replace(true) {
        return;
    }
    let mut r = std::mem::zeroed();
    GetClientRect(h, &mut r);
    let d = GetDpiForWindow(h) as i32;
    let px = |v: i32| v * d / 96;
    // Scroll the entire logical canvas, including navigation and the save buttons.
    let min_width = px(780);
    let min_height = px(590);
    let mut dx = 0;
    let mut sy = 0;
    for _ in 0..3 {
        dx = axis(h, SB_HORZ, r.right, min_width);
        sy = axis(h, SB_VERT, r.bottom, min_height);
        GetClientRect(h, &mut r);
    }
    r.right = r.right.max(min_width);
    r.bottom = r.bottom.max(min_height);
    let x = |v: i32| px(176 + 24) + (v - 24) * (r.right - px(176 + 48)) / 572;
    let dy = (r.bottom - px(528)).max(0);
    let items = ITEMS.with_borrow(|v| v.clone());
    for (id, b) in items {
        let ctrl = GetDlgItem(h, id);
        if ctrl.is_null() {
            continue;
        }
        let mut top = px(b.top);
        let mut height = px(b.bottom - b.top);
        let (left, width) = match id {
            40..=48 | 62 | 63 => (px(b.left), px(b.right - b.left)),
            61 => (x(24), px(152)),
            66 => (x(24) + px(168), x(596) - x(24) - px(168)),
            1 | 2 => {
                top = r.bottom - px(46);
                (r.right - px(if id == 1 { 124 } else { 236 }), px(100))
            }
            65 => {
                top = r.bottom - px(40);
                (px(b.left), px(b.right - b.left))
            }
            64 => {
                top = r.bottom - px(40);
                (x(24), x(596) - x(24) - px(230))
            }
            _ => {
                if matches!(id, 90 | 110 | 130) {
                    height += dy;
                }
                if matches!(id,4|80|87|88|89|91..=97|111..=116|120|121|131..=137|139|140|228..=231|232|250..=253)
                {
                    top += dy;
                }
                (x(b.left), x(b.right) - x(b.left))
            }
        };
        if matches!(
            id,
            10 | 11 | 32 | 36..=38 | 91 | 92 | 111 | 112 | 131 | 132 | 209 | 219
        ) {
            if !matches!(id, 91 | 92 | 111 | 112 | 131 | 132) {
                top -= (px(32) - height) / 2;
            }
            height = px(32);
        }
        MoveWindow(ctrl, left - dx, top - sy, width, height, 1);
    }
    SCROLLING.set(false);
    InvalidateRect(h, null(), 1);
}
unsafe fn label(dc: HDC, mut r: RECT, value: &str, color: u32, flags: u32) {
    SetBkMode(dc, TRANSPARENT as _);
    SetTextColor(dc, color);
    let mut s = wide(value);
    DrawTextW(
        dc,
        s.as_mut_ptr(),
        -1,
        &mut r,
        DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS | flags,
    );
}
unsafe fn paint_dc(h: HWND, m: u32, a: usize, draw: impl FnOnce(HDC, RECT)) {
    let mut ps = std::mem::zeroed();
    let dc = if m == WM_PAINT {
        BeginPaint(h, &mut ps)
    } else {
        a as HDC
    };
    let mut r = std::mem::zeroed();
    GetClientRect(h, &mut r);
    let saved = SaveDC(dc);
    SelectObject(dc, SendMessageW(h, WM_GETFONT, 0, 0) as _);
    draw(dc, r);
    RestoreDC(dc, saved);
    if m == WM_PAINT {
        EndPaint(h, &ps);
    }
}
unsafe extern "system" fn toggle(h: HWND, m: u32, a: usize, b: isize, _: usize, _: usize) -> isize {
    if matches!(m, WM_PAINT | WM_PRINTCLIENT) {
        paint_dc(h, m, a, |dc, r| {
            let c = THEME.get();
            let px = |n: i32| n * GetDpiForWindow(h) as i32 / 96;
            let on = SendMessageW(h, BM_GETCHECK, 0, 0) == 1;
            SetDCBrushColor(dc, c.bg);
            FillRect(dc, &r, GetStockObject(DC_BRUSH));
            let y = r.bottom / 2;
            let left = r.right - px(42);
            let track = RECT {
                left,
                top: y - px(10),
                right: left + px(40),
                bottom: y + px(10),
            };
            panel::pill(dc, track, px(20), if on { c.accent } else { c.edge });
            let x = left + px(if on { 30 } else { 10 });
            panel::pill(
                dc,
                RECT {
                    left: x - px(7),
                    right: x + px(7),
                    top: y - px(7),
                    bottom: y + px(7),
                },
                px(14),
                if on { c.bg } else { c.muted },
            );
            label(
                dc,
                RECT {
                    right: left - px(4),
                    ..r
                },
                &text(GetParent(h), GetDlgCtrlID(h)),
                c.text,
                0,
            );
            if GetFocus() == h {
                DrawFocusRect(dc, &r);
            }
        });
        return 0;
    }
    let result = DefSubclassProc(h, m, a, b);
    if matches!(
        m,
        BM_SETCHECK | WM_SETFOCUS | WM_KILLFOCUS | WM_LBUTTONUP | WM_KEYUP
    ) {
        InvalidateRect(h, null(), 0);
    }
    result
}
fn mix(a: u32, b: u32) -> u32 {
    ((a & 0xfefefe) >> 1) + ((b & 0xfefefe) >> 1)
}
unsafe fn field_box(h: HWND, dc: HDC, mut r: RECT, active: bool) {
    let c = THEME.get();
    let px = |n: i32| n * GetDpiForWindow(h) as i32 / 96;
    let hover = GetWindowLongPtrW(h, GWLP_USERDATA) != 0;
    let stroke = if active {
        c.accent
    } else if hover {
        mix(c.edge, c.muted)
    } else {
        c.edge
    };
    SetDCBrushColor(dc, c.bg);
    FillRect(dc, &r, GetStockObject(DC_BRUSH));
    panel::pill(dc, r, px(12), stroke);
    let border = if active { px(2) } else { px(1) };
    InflateRect(&mut r, -border, -border);
    panel::pill(dc, r, px(12) - 2 * border, c.side);
}
unsafe fn interaction(h: HWND, m: u32) {
    let hover = GetWindowLongPtrW(h, GWLP_USERDATA) != 0;
    match m {
        WM_MOUSEMOVE if !hover => {
            let mut tracking = TRACKMOUSEEVENT {
                cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as _,
                dwFlags: TME_LEAVE,
                hwndTrack: h,
                dwHoverTime: 0,
            };
            if TrackMouseEvent(&mut tracking) != 0 {
                SetWindowLongPtrW(h, GWLP_USERDATA, 1);
            }
        }
        WM_MOUSELEAVE => {
            SetWindowLongPtrW(h, GWLP_USERDATA, 0);
        }
        WM_SETFOCUS | WM_KILLFOCUS | WM_ENABLE | CB_SETCURSEL | CB_SHOWDROPDOWN | WM_LBUTTONUP
        | WM_KEYUP | WM_CAPTURECHANGED => {}
        _ => return,
    }
    RedrawWindow(h, null(), null_mut(), RDW_FRAME | RDW_INVALIDATE);
}
pub(super) unsafe fn popup_list(h: HWND) -> HWND {
    let mut info: COMBOBOXINFO = std::mem::zeroed();
    info.cbSize = std::mem::size_of::<COMBOBOXINFO>() as _;
    GetComboBoxInfo(h, &mut info);
    info.hwndList
}
pub(super) unsafe fn dropdown(h: HWND, open: bool) {
    OPEN_CHOICE.set(open.then(|| (h, SendMessageW(h, CB_GETCURSEL, 0, 0))));
    InvalidateRect(h, null(), 0);
}
unsafe extern "system" fn popup_frame(
    h: HWND,
    m: u32,
    a: usize,
    b: isize,
    _: usize,
    _: usize,
) -> isize {
    let result = DefSubclassProc(h, m, a, b);
    if matches!(m, WM_SIZE | WM_NCPAINT | WM_PRINT) {
        let mut r = std::mem::zeroed();
        GetWindowRect(h, &mut r);
        let (w, ht) = (r.right - r.left, r.bottom - r.top);
        if w <= 0 || ht <= 0 {
            return result;
        }
        let radius = 14 * GetDpiForWindow(h) as i32 / 96;
        let region = CreateRoundRectRgn(0, 0, w + 1, ht + 1, radius, radius);
        if region.is_null() {
            return result;
        }
        if m == WM_SIZE {
            // Windows owns the region after SetWindowRgn succeeds.
            if SetWindowRgn(h, region, 1) != 0 {
                return result;
            }
        } else {
            let dc = if m == WM_PRINT {
                a as HDC
            } else {
                GetWindowDC(h)
            };
            if !dc.is_null() {
                let old = SetDCBrushColor(dc, THEME.get().edge);
                FrameRgn(dc, region, GetStockObject(DC_BRUSH), 1, 1);
                SetDCBrushColor(dc, old);
                if m == WM_NCPAINT {
                    ReleaseDC(h, dc);
                }
            }
        }
        DeleteObject(region);
    }
    result
}
pub(super) unsafe fn choice(item: &DRAWITEMSTRUCT) {
    if item.itemID == u32::MAX {
        return;
    }
    let dc = item.hDC;
    let saved = SaveDC(dc);
    let mut r = item.rcItem;
    let c = THEME.get();
    let h = item.hwndItem;
    let px = |n: i32| n * GetDpiForWindow(h) as i32 / 96;
    let popup = item.itemState & ODS_COMBOBOXEDIT == 0;
    let active = popup && item.itemState & ODS_SELECTED != 0;
    let current = popup && OPEN_CHOICE.get() == Some((h, item.itemID as isize));
    SetDCBrushColor(dc, if popup { c.bg } else { c.side });
    FillRect(dc, &r, GetStockObject(DC_BRUSH));
    if active || current {
        let mut row = r;
        InflateRect(&mut row, -px(4), -px(2));
        panel::pill(dc, row, px(10), if active { c.selection } else { c.side });
    }
    if current {
        let x = r.right - px(19);
        let y = (r.top + r.bottom) / 2;
        let pen = CreatePen(PS_SOLID, px(2), c.accent);
        let old = SelectObject(dc, pen);
        MoveToEx(dc, x - px(5), y, null_mut());
        LineTo(dc, x - px(2), y + px(3));
        LineTo(dc, x + px(5), y - px(4));
        SelectObject(dc, old);
        DeleteObject(pen);
    }
    let i = item.itemID as usize;
    let n = SendMessageW(h, CB_GETLBTEXTLEN, i, 0);
    if n >= 0 {
        let mut s = vec![0u16; n as usize + 1];
        SendMessageW(h, CB_GETLBTEXT, i, s.as_mut_ptr() as _);
        r.left += px(12);
        r.right -= px(32);
        label(
            dc,
            r,
            &String::from_utf16_lossy(&s[..n as usize]),
            if current { c.accent } else { c.text },
            0,
        );
    }
    RestoreDC(dc, saved);
}
unsafe extern "system" fn combo(h: HWND, m: u32, a: usize, b: isize, _: usize, _: usize) -> isize {
    if matches!(m, WM_PAINT | WM_PRINTCLIENT | WM_PRINT) {
        paint_dc(h, m, a, |dc, mut r| {
            let c = THEME.get();
            let px = |n: i32| n * GetDpiForWindow(h) as i32 / 96;
            let open = SendMessageW(h, CB_GETDROPPEDSTATE, 0, 0) != 0;
            let active = open || GetFocus() == h;
            field_box(h, dc, r, active);
            let x = r.right - px(17);
            let y = r.bottom / 2;
            let dy = if open { -px(2) } else { px(2) };
            let pen = CreatePen(PS_SOLID, px(2), if active { c.accent } else { c.muted });
            let old = SelectObject(dc, pen);
            MoveToEx(dc, x - px(4), y - dy, null_mut());
            LineTo(dc, x, y + dy);
            LineTo(dc, x + px(4), y - dy);
            SelectObject(dc, old);
            DeleteObject(pen);
            r.left += px(10);
            r.right -= px(32);
            label(dc, r, &text(GetParent(h), GetDlgCtrlID(h)), c.text, 0);
        });
        return 0;
    }
    let result = DefSubclassProc(h, m, a, b);
    interaction(h, m);
    result
}
thread_local! {
    static DRAG:Cell<Option<(HWND,i32)>>=const{Cell::new(None)};
    static WHEEL:Cell<(HWND,i32)>=const{Cell::new((null_mut(),0))};
}
struct Scroll {
    page: i32,
    last: i32,
    top: i32,
    start: i32,
    size: i32,
    travel: i32,
}
unsafe fn scroll(h: HWND, r: RECT) -> Option<Scroll> {
    let count = SendMessageW(h, LB_GETCOUNT, 0, 0) as i32;
    let row = SendMessageW(h, LB_GETITEMHEIGHT, 0, 0) as i32;
    if row <= 0 || r.bottom <= 0 {
        return None;
    }
    let page = (r.bottom / row).max(1);
    if count <= page {
        return None;
    }
    let last = count - page;
    let top = (SendMessageW(h, LB_GETTOPINDEX, 0, 0) as i32).clamp(0, last);
    let size = (r.bottom * page / count)
        .max(24 * GetDpiForWindow(h) as i32 / 96)
        .min(r.bottom - 1);
    let travel = r.bottom - size;
    let start = (top * travel + last / 2) / last;
    Some(Scroll {
        page,
        last,
        top,
        start,
        size,
        travel,
    })
}
unsafe fn list_input(h: HWND, m: u32, a: usize, b: isize) -> bool {
    if m == WM_CAPTURECHANGED || m == WM_NCDESTROY || m == WM_CANCELMODE {
        if DRAG.get().is_some_and(|(owner, _)| owner == h) {
            DRAG.set(None);
        }
        return false;
    }
    let offset = DRAG.get().filter(|(owner, _)| *owner == h);
    if offset.is_some() && m == WM_LBUTTONUP {
        DRAG.set(None);
        ReleaseCapture();
        return true;
    }
    if !(matches!(m, WM_MOUSEWHEEL | WM_LBUTTONDOWN | WM_LBUTTONDBLCLK)
        || m == WM_MOUSEMOVE && offset.is_some())
    {
        return false;
    }
    let mut r = std::mem::zeroed();
    GetClientRect(h, &mut r);
    let Some(s) = scroll(h, r) else { return false };
    let y = (b >> 16) as i16 as i32;
    let next = if m == WM_MOUSEWHEEL {
        let (owner, rest) = WHEEL.get();
        let delta = (a >> 16) as i16 as i32 + if owner == h { rest } else { 0 };
        WHEEL.set((h, delta % 120));
        let mut lines = 3u32;
        SystemParametersInfoW(
            SPI_GETWHEELSCROLLLINES,
            0,
            (&mut lines as *mut u32).cast(),
            0,
        );
        s.top - delta / 120 * lines.min(s.page as u32) as i32
    } else if let Some((_, grab)) = offset {
        ((y - grab).clamp(0, s.travel) * s.last + s.travel / 2) / s.travel
    } else if b as i16 as i32 >= r.right {
        SetFocus(h);
        if y < s.start {
            s.top - s.page
        } else if y >= s.start + s.size {
            s.top + s.page
        } else {
            SetCapture(h);
            DRAG.set(Some((h, y - s.start)));
            s.top
        }
    } else {
        return false;
    };
    SendMessageW(h, LB_SETTOPINDEX, next.clamp(0, s.last) as usize, 0);
    true
}
unsafe extern "system" fn field(
    h: HWND,
    m: u32,
    a: usize,
    b: isize,
    _: usize,
    kind: usize,
) -> isize {
    let list = kind == 1;
    if list && list_input(h, m, a, b) {
        return 0;
    }
    if list && matches!(m, WM_PAINT | WM_PRINTCLIENT) && SendMessageW(h, LB_GETCOUNT, 0, 0) == 0 {
        paint_dc(h, m, a, |dc, r| {
            let c = THEME.get();
            SetDCBrushColor(dc, c.side);
            FillRect(dc, &r, GetStockObject(DC_BRUSH));
            let (zh, en) = match GetDlgCtrlID(h) {
                130 => (
                    "暂无插件，点击下方「文件 / ZIP」添加插件",
                    "No plugins yet. Choose File / ZIP below.",
                ),
                110 => (
                    "暂无网页模板，点击「新建」添加模板",
                    "No web templates yet. Choose New to add one.",
                ),
                _ => (
                    "暂无快捷命令，点击「新建」添加命令",
                    "No aliases yet. Choose New to add one.",
                ),
            };
            label(
                dc,
                r,
                if panel::appearance(|c| c.english) {
                    en
                } else {
                    zh
                },
                c.muted,
                DT_CENTER,
            );
        });
        return 0;
    }
    let result = DefSubclassProc(h, m, a, b);
    if m == WM_NCHITTEST && result != HTVSCROLL as isize && result != HTHSCROLL as isize {
        return HTCLIENT as isize;
    }
    let px = |v: i32| v * GetDpiForWindow(h) as i32 / 96;
    if m == WM_NCCALCSIZE {
        // Both RECT and NCCALCSIZE_PARAMS start with the proposed client rect.
        let r = &mut *(b as *mut RECT);
        if list {
            InflateRect(r, -px(5), -px(5));
            r.right -= px(12);
            return 0;
        }
        let pad = if GetWindowLongW(h, GWL_STYLE) as u32 & ES_MULTILINE as u32 != 0 {
            px(6)
        } else {
            ((r.bottom - r.top - px(20)) / 2).max(0)
        };
        InflateRect(r, -px(9), -pad);
        return 0;
    }
    interaction(h, m);
    if list
        && matches!(
            m,
            LB_SETTOPINDEX
                | LB_SETCURSEL
                | LB_ADDSTRING
                | LB_DELETESTRING
                | LB_RESETCONTENT
                | WM_KEYDOWN
                | WM_SIZE
                | WM_LBUTTONUP
                | WM_TIMER
        )
    {
        RedrawWindow(h, null(), null_mut(), RDW_INVALIDATE | RDW_FRAME);
    }
    if matches!(m, WM_PAINT | WM_PRINTCLIENT)
        && GetDlgCtrlID(h) == 66
        && GetWindowTextLengthW(h) == 0
        && GetFocus() != h
    {
        let dc = if m == WM_PAINT { GetDC(h) } else { a as HDC };
        let saved = SaveDC(dc);
        SelectObject(dc, SendMessageW(h, WM_GETFONT, 0, 0) as _);
        let mut r = std::mem::zeroed();
        GetClientRect(h, &mut r);
        r.left += px(4);
        r.right -= px(4);
        label(
            dc,
            r,
            if panel::appearance(|cfg| cfg.english) {
                "Search settings"
            } else {
                "搜索设置"
            },
            THEME.get().muted,
            0,
        );
        label(dc, r, "Ctrl+F", THEME.get().muted, DT_RIGHT);
        RestoreDC(dc, saved);
        if m == WM_PAINT {
            ReleaseDC(h, dc);
        }
    }
    if matches!(m, WM_NCPAINT | WM_PRINT) {
        let dc = if m == WM_PRINT {
            a as HDC
        } else {
            GetWindowDC(h)
        };
        if !dc.is_null() {
            let saved = SaveDC(dc);
            let mut r = std::mem::zeroed();
            GetWindowRect(h, &mut r);
            let mut pt = POINT { x: 0, y: 0 };
            ClientToScreen(h, &mut pt);
            let (x, y) = (pt.x - r.left, pt.y - r.top);
            OffsetRect(&mut r, -r.left, -r.top);
            let mut client = std::mem::zeroed();
            GetClientRect(h, &mut client);
            ExcludeClipRect(dc, x, y, x + client.right, y + client.bottom);
            if GetWindowLongW(h, GWL_STYLE) as u32 & WS_VSCROLL != 0 {
                ExcludeClipRect(dc, x + client.right, y, r.right - x, y + client.bottom);
            }
            field_box(h, dc, r, GetFocus() == h);
            if list {
                if let Some(s) = scroll(h, client) {
                    let left = x + client.right + px(4);
                    let top = y + s.start;
                    let c = THEME.get();
                    let color = if DRAG.get().is_some_and(|(owner, _)| owner == h) {
                        c.accent
                    } else {
                        mix(c.muted, c.edge)
                    };
                    panel::pill(
                        dc,
                        RECT {
                            left,
                            top,
                            right: left + px(6),
                            bottom: top + s.size,
                        },
                        px(6),
                        color,
                    );
                }
            }
            RestoreDC(dc, saved);
            if m == WM_NCPAINT {
                ReleaseDC(h, dc);
            }
        }
    }
    result
}

pub(super) unsafe fn navigation(h: HWND, item: &DRAWITEMSTRUCT) {
    let id = item.CtlID as i32;
    let active = GetWindowLongPtrW(item.hwndItem, GWLP_USERDATA) != 0;
    let dc = item.hDC;
    let mut r = item.rcItem;
    let c = THEME.get();
    let px = |n: i32| n * GetDpiForWindow(h) as i32 / 96;
    let saved = SaveDC(dc);
    SetDCBrushColor(dc, c.side);
    FillRect(dc, &r, GetStockObject(DC_BRUSH));
    if active {
        panel::pill(dc, r, px(14), c.selection);
        panel::pill(
            dc,
            RECT {
                top: r.top + px(9),
                bottom: r.bottom - px(9),
                right: r.left + px(4),
                ..r
            },
            px(4),
            c.accent,
        );
    }
    let color = if active || item.itemState & ODS_FOCUS != 0 {
        c.accent
    } else {
        c.text
    };
    let icons = [
        0xe713, 0xe721, 0xe8b7, 0xe774, 0xe790, 0xe756, 0xe74c, 0xe72e, 0xe946,
    ];
    let font = CreateFontW(
        -px(17),
        0,
        0,
        0,
        400,
        0,
        0,
        0,
        1,
        0,
        0,
        5,
        0,
        w!("Segoe MDL2 Assets"),
    );
    SelectObject(dc, font);
    label(
        dc,
        RECT {
            left: r.left + px(8),
            right: r.left + px(42),
            ..r
        },
        &String::from_utf16_lossy(&[icons[(id - 40) as usize]]),
        color,
        DT_CENTER,
    );
    SelectObject(dc, GetWindowLongPtrW(h, GWLP_USERDATA) as _);
    DeleteObject(font);
    r.left += px(45);
    label(dc, r, &text(h, id), color, 0);
    RestoreDC(dc, saved);
}
pub(super) unsafe fn background(h: HWND, dc: HDC) {
    let mut r = std::mem::zeroed();
    GetClientRect(h, &mut r);
    let px = |n: i32| n * GetDpiForWindow(h) as i32 / 96;
    let c = THEME.get();
    SetDCBrushColor(dc, c.side);
    FillRect(dc, &r, GetStockObject(DC_BRUSH));
    r.left = px(176) - GetScrollPos(h, SB_HORZ);
    SetDCBrushColor(dc, c.bg);
    FillRect(dc, &r, GetStockObject(DC_BRUSH));
    let mut card = RECT {
        left: r.left + px(10),
        top: px(68) - GetScrollPos(h, SB_VERT),
        right: r.right.max(px(780)) - px(10) - GetScrollPos(h, SB_HORZ),
        bottom: r.bottom.max(px(590)) - px(66) - GetScrollPos(h, SB_VERT),
    };
    panel::pill(dc, card, px(16), c.edge);
    InflateRect(&mut card, -1, -1);
    panel::pill(dc, card, px(16), c.bg);
    if MATCH.get() != 0 {
        let mut area: RECT = std::mem::zeroed();
        if GetWindowRect(GetDlgItem(h, MATCH.get()), &mut area) != 0 {
            MapWindowPoints(null_mut(), h, (&mut area as *mut RECT).cast(), 2);
            InflateRect(&mut area, px(3), px(3));
            SetDCBrushColor(dc, c.accent);
            FrameRect(dc, &area, GetStockObject(DC_BRUSH));
        }
    }
}
