//! A single column keeps the colour plane, format switches and fields on the
//! same axis. The optional palette occupies the plane's existing space.
use super::*;

const GAP: i32 = Sheet::GAP;
const HALF: i32 = components::INSET as i32 * 2;
const PAD: i32 = GAP * 2;
const RAIL: i32 = Sheet::LINE;
const SIDE: i32 = 248;
const INNER: i32 = SIDE + HALF + RAIL;
const WIDTH: i32 = INNER + 2 * PAD;

fn box_at(x: i32, y: i32, w: i32, h: i32) -> RECT {
    bounds(x, y, x + w, y + h)
}

pub(super) unsafe fn apply(
    dlg: HWND,
    draft: &Draft<'_>,
    dpi: u32,
    position: Option<(i32, i32)>,
) -> Result<()> {
    if dpi == 0 {
        return Ok(());
    }
    let old_dpi = draft.dpi.replace(dpi);
    Sheet::set_dpi(dlg, dpi)?;
    let mut owner = RECT::default();
    GetWindowRect(GetParent(dlg)?, &mut owner)?;
    let target = position.map_or(owner, |(x, y)| box_at(x, y, 1, 1));
    let monitor = MonitorFromRect(&target, MONITOR_DEFAULTTONEAREST);
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as _,
        ..Default::default()
    };
    GetMonitorInfoW(monitor, &mut info).ok()?;
    let work = info.rcWork;
    let room = ((work.bottom - work.top) as i64 * 96 / dpi as i64) as i32;
    let short = room < 580;
    let outer_y = if short { GAP - HALF / 2 } else { GAP + HALF };
    let row_gap = if short { HALF / 2 } else { HALF };
    let section_gap = if short { GAP - HALF / 2 } else { GAP };
    let row = if short {
        Sheet::CONTROL - GAP
    } else {
        Sheet::CONTROL - HALF
    };
    let action = if short {
        Sheet::CONTROL - HALF
    } else {
        Sheet::CONTROL
    };
    let label_y = outer_y + row + if short { HALF / 2 } else { HALF };
    let label_height = Sheet::LINE + HALF / 2;
    let band_y = label_y + label_height + HALF / 2;
    let band_height = if short {
        Sheet::LINE + HALF / 2
    } else {
        Sheet::LINE + HALF
    };
    let scene_y = band_y + band_height + if short { HALF } else { GAP };
    let plane_y = scene_y + RAIL + HALF;
    let count = draft.formats.get().count_ones() as i32;
    // Keep a usable colour plane on short work areas. Only the numerical rows
    // scroll if compact controls and the narrower plane still cannot all fit.
    let reserved =
        plane_y + HALF + RAIL + section_gap + row + HALF + section_gap + action + outer_y;
    let capacity = ((room - reserved - 180 + row_gap) / (row + row_gap)).clamp(1, count);
    let rows = capacity.min(count);
    let scroll_max = count - rows;
    let offset = draft.scroll.get().clamp(0, scroll_max);
    draft.visible_rows.set(rows);
    draft.scroll.set(offset);
    let field_height = |index| {
        if index >= 2 {
            Sheet::CONTROL - HALF
        } else {
            row
        }
    };
    let stack = (0..4)
        .filter(|i| draft.formats.get() & (1 << i) != 0)
        .skip(offset as usize)
        .take(rows as usize)
        .map(|i| field_height(i) + row_gap)
        .sum::<i32>()
        - row_gap;
    let side = (room - reserved - stack).clamp(64, SIDE);
    let content = side + RAIL + HALF;
    let edge = PAD + content;
    let hue_y = plane_y + side + HALF;
    let presets = draft.palette_open.get();
    let tile = ((content - 7 * HALF) / 8).min(Sheet::PAD + HALF);
    let tiles_y = scene_y + Sheet::LINE + HALF;
    let grid_end = tiles_y + 3 * tile + 2 * HALF;
    let recent = grid_end + GAP;
    let palette_end = if draft.recent.is_empty() {
        grid_end
    } else {
        recent + Sheet::LINE + HALF + tile
    };
    let format_y = if presets { palette_end } else { hue_y + RAIL } + section_gap;
    let values_y = format_y + row + HALF;
    let footer = values_y + stack + section_gap;
    let height = footer + action + outer_y;
    let px = |v| Sheet::pixels(v, dpi);
    let (w, h) = (px(WIDTH - (INNER - content)), px(height));
    let (mut left, mut top) = position.unwrap_or((
        (owner.left + owner.right - w) / 2,
        (owner.top + owner.bottom - h) / 2,
    ));
    left = left.clamp(work.left, (work.right - w).max(work.left));
    top = top.clamp(work.top, (work.bottom - h).max(work.top));
    SetWindowPos(dlg, None, left, top, w, h, SWP_NOZORDER | SWP_NOACTIVATE)?;

    if old_dpi != dpi || draft.body_font.get().is_invalid() {
        let body = dpi::control_font(Sheet::BODY_FONT, dpi as f32 / 96.)?;
        let title = match dpi::control_font_family(
            w!("Segoe UI Semibold"),
            Sheet::TITLE_FONT,
            dpi as f32 / 96.,
        ) {
            Ok(v) => v,
            Err(e) => {
                let _ = DeleteObject(body.into());
                return Err(e);
            }
        };
        let mut next = GetWindow(dlg, GW_CHILD);
        while let Ok(control) = next {
            dpi::assign_font(
                control,
                if GetDlgCtrlID(control) == 501 {
                    title
                } else {
                    body
                },
            );
            next = GetWindow(control, GW_HWNDNEXT);
        }
        for old in [
            draft.heading_font.replace(title),
            draft.body_font.replace(body),
        ] {
            if !old.is_invalid() {
                let _ = DeleteObject(old.into());
            }
        }
    }
    let set = |id, area, show| -> Result<()> {
        let hwnd = GetDlgItem(Some(dlg), id)?;
        if show || id == HEX_ERROR {
            Sheet::place(hwnd, Sheet::at_dpi(area, dpi))?;
        }
        let _ = ShowWindow(hwnd, if show { SW_SHOWNA } else { SW_HIDE });
        Ok(())
    };
    let put = |id, area| set(id, area, true);
    let palette_x = edge - 2 * row - HALF;
    put(501, box_at(PAD, outer_y, palette_x - PAD - HALF, row))?;
    put(PALETTE, box_at(palette_x, outer_y, row, row))?;
    put(IDCANCEL.0, box_at(edge - row, outer_y, row, row))?;
    for (y, height, first, second) in [
        (label_y, label_height, 504, 505),
        (band_y, band_height, BEFORE, PREVIEW),
    ] {
        let r = Sheet::at_dpi(box_at(PAD, y, content, height), dpi);
        let middle = r.left + (r.right - r.left) / 2;
        Sheet::place(GetDlgItem(Some(dlg), first)?, RECT { right: middle, ..r })?;
        Sheet::place(GetDlgItem(Some(dlg), second)?, RECT { left: middle, ..r })?;
    }
    for (id, area) in [
        (SATURATION, box_at(PAD, scene_y, content, RAIL)),
        (FIELD, box_at(PAD, plane_y, side, side)),
        (VALUE, box_at(PAD + side + HALF, plane_y, RAIL, side)),
        (HUE, box_at(PAD, hue_y, content, RAIL)),
    ] {
        set(id, area, !presets)?;
    }
    let columns = 8;
    draft.columns.set(columns);
    let grid_width = 8 * tile + 7 * HALF;
    let palette_left = PAD + (content - grid_width) / 2;
    set(
        502,
        box_at(palette_left, scene_y, grid_width, Sheet::LINE),
        presets,
    )?;
    for i in 0..COLORS.len() as i32 {
        set(
            SWATCH + i,
            box_at(
                palette_left + i % 8 * (tile + HALF),
                tiles_y + i / 8 * (tile + HALF),
                tile,
                tile,
            ),
            presets,
        )?;
    }
    if !draft.recent.is_empty() {
        set(
            503,
            box_at(palette_left, recent, grid_width, Sheet::LINE),
            presets,
        )?;
        for i in 0..draft.recent.len() as i32 {
            set(
                RECENT + i,
                box_at(
                    palette_left + i * (tile + HALF),
                    recent + Sheet::LINE + HALF,
                    tile,
                    tile,
                ),
                presets,
            )?;
        }
    }

    let value_width = if scroll_max > 0 {
        content - RAIL - HALF
    } else {
        content
    };
    let mut ordinal = 0;
    let mut row_y = values_y;
    for index in 0..4 {
        let left = PAD + index * (content + HALF) / 4;
        let right = PAD + (index + 1) * (content + HALF) / 4 - HALF;
        put(FORMAT + index, box_at(left, format_y, right - left, row))?;
        let active = draft.formats.get() & (1 << index) != 0;
        let shown = active && (offset..offset + rows).contains(&ordinal);
        let y = row_y;
        let ids: &[i32] = match index {
            0 => &[HEX],
            1 => &EDITS[1..4],
            2 => &EDITS[4..7],
            _ => &EDITS[7..10],
        };
        for (n, id) in ids.iter().copied().enumerate() {
            let left = PAD + n as i32 * (value_width + HALF) / ids.len() as i32;
            let right = PAD + (n + 1) as i32 * (value_width + HALF) / ids.len() as i32 - HALF;
            let r = box_at(left, y, right - left, field_height(index));
            set(frame_for(id), r, shown)?;
            let edit = GetDlgItem(Some(dlg), id)?;
            if shown {
                let mut inner = r;
                inner.bottom -=
                    field_channel(id).map_or(0, |(m, _)| if m == Model::Rgb { HALF } else { GAP });
                inner.left += if id == HEX { GAP * 4 } else { GAP + HALF };
                if field_channel(id).is_some_and(|(m, _)| m != Model::Rgb) {
                    inner.right -= GAP + HALF;
                }
                Sheet::center_edit(edit, Sheet::at_dpi(inner, dpi), dpi)?;
            }
            let _ = ShowWindow(edit, if shown { SW_SHOWNA } else { SW_HIDE });
        }
        if shown {
            row_y += field_height(index) + row_gap;
        }
        if active {
            ordinal += 1;
        }
    }
    set(
        SCROLL,
        box_at(edge - RAIL, values_y, RAIL, stack),
        scroll_max > 0,
    )?;
    if scroll_max > 0 {
        let si = SCROLLINFO {
            cbSize: size_of::<SCROLLINFO>() as _,
            fMask: SIF_RANGE | SIF_PAGE | SIF_POS,
            nMin: 0,
            nMax: count - 1,
            nPage: rows as u32,
            nPos: offset,
            ..Default::default()
        };
        SetScrollInfo(GetDlgItem(Some(dlg), SCROLL)?, SB_CTL, &si, true);
    }
    let button = if content < 230 { GAP * 8 } else { GAP * 10 };
    set(
        HEX_ERROR,
        box_at(PAD, footer, content - 2 * button - 2 * HALF, action),
        !draft.valid.get(),
    )?;
    put(
        CANCEL_BUTTON,
        box_at(edge - 2 * button - HALF, footer, button, action),
    )?;
    put(IDOK.0, box_at(edge - button, footer, button, action))?;
    let _ = InvalidateRect(Some(dlg), None, true);
    Ok(())
}
