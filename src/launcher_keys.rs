use crate::*;

pub(super) const PRESETS: [(u32, u32); 3] = [(3, 0x20), (6, 0x20), (5, 0x4c)];
const CUSTOM: usize = 1 << 16;
pub(super) const NONE: usize = 3;
pub(super) fn chord(code: usize) -> Option<(u32, u32)> {
    if let Some(&keys) = PRESETS.get(code) {
        return Some(keys);
    }
    let mods = (code >> 8 & 15) as u32;
    let vk = (code & 255) as u32;
    (code == CUSTOM | ((mods as usize) << 8) | vk as usize && valid(mods, vk)).then_some((mods, vk))
}
fn valid(mods: u32, key: u32) -> bool {
    (mods & !15 == 0 && mods & (MOD_CONTROL.0 | MOD_ALT.0 | MOD_WIN.0) != 0)
        && matches!(key,0x20..=0x28|0x2c..=0x2f|0x30..=0x39|0x41..=0x5a|0x60..=0x87|0xba..=0xc0|0xdb..=0xdf)
}
pub(super) fn encode(mods: u32, key: u32) -> Option<usize> {
    valid(mods, key).then(|| {
        PRESETS
            .iter()
            .position(|p| *p == (mods, key))
            .unwrap_or(CUSTOM | ((mods as usize) << 8) | key as usize)
    })
}
pub(super) unsafe fn modifiers() -> u32 {
    [
        (VK_CONTROL, MOD_CONTROL),
        (VK_SHIFT, MOD_SHIFT),
        (VK_MENU, MOD_ALT),
        (VK_LWIN, MOD_WIN),
        (VK_RWIN, MOD_WIN),
    ]
    .into_iter()
    .filter(|(k, _)| GetKeyState(k.0 as i32) < 0)
    .fold(0, |mask, (_, m)| mask | m.0)
}
pub(super) fn label(code: usize) -> String {
    let Some((mods, key)) = chord(code) else {
        return "Off".into();
    };
    let mut label = String::new();
    for (bit, title) in [
        (MOD_CONTROL, "Ctrl+"),
        (MOD_ALT, "Alt+"),
        (MOD_SHIFT, "Shift+"),
        (MOD_WIN, "Win+"),
    ] {
        if bit.0 & mods != 0 {
            label.push_str(title);
        }
    }
    let mut name = [0u16; 64];
    let mut scan = unsafe { MapVirtualKeyW(key, MAPVK_VK_TO_VSC) } << 16;
    if matches!(key, 0x21..=0x28 | 0x2d | 0x2e) {
        scan |= 1 << 24;
    }
    let n = unsafe { GetKeyNameTextW(scan as i32, &mut name) };
    label.push_str(&match key {
        0x20 => "Space".into(),
        0x21 => "Page Up".into(),
        0x22 => "Page Down".into(),
        0x23 => "End".into(),
        0x24 => "Home".into(),
        0x25 => "Left".into(),
        0x26 => "Up".into(),
        0x27 => "Right".into(),
        0x28 => "Down".into(),
        0x2d => "Insert".into(),
        0x2e => "Delete".into(),
        0x30..=0x39 | 0x41..=0x5a => char::from_u32(key).unwrap().to_string(),
        0x70..=0x87 => format!("F{}", key - 0x6f),
        _ if n > 0 => String::from_utf16_lossy(&name[..n as usize]),
        _ => format!("Key {key:02X}"),
    });
    label
}
