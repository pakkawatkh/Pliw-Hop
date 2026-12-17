use pliw_hop_protocol::PlatformKind;

/// Translates keycodes between macOS CGKeyCode and Windows Virtual-Key codes (VK_*).
pub fn translate_keycode(
    keycode: u32,
    from: PlatformKind,
    to: PlatformKind,
    swap_cmd_ctrl: bool,
) -> u32 {
    if from == to {
        return keycode;
    }
    match (from, to) {
        (PlatformKind::MacOS, PlatformKind::Windows) => macos_to_windows(keycode, swap_cmd_ctrl),
        (PlatformKind::Windows, PlatformKind::MacOS) => windows_to_macos(keycode, swap_cmd_ctrl),
        _ => keycode,
    }
}

fn macos_to_windows(k: u32, swap_cmd_ctrl: bool) -> u32 {
    match k {
        0 => 0x41,  // A
        1 => 0x53,  // S
        2 => 0x44,  // D
        3 => 0x46,  // F
        4 => 0x48,  // H
        5 => 0x47,  // G
        6 => 0x5A,  // Z
        7 => 0x58,  // X
        8 => 0x43,  // C
        9 => 0x56,  // V
        11 => 0x42, // B
        12 => 0x51, // Q
        13 => 0x57, // W
        14 => 0x45, // E
        15 => 0x52, // R
        16 => 0x59, // Y
        17 => 0x54, // T
        18 => 0x31, // 1
        19 => 0x32, // 2
        20 => 0x33, // 3
        21 => 0x34, // 4
        22 => 0x36, // 6
        23 => 0x35, // 5
        25 => 0x39, // 9
        26 => 0x37, // 7
        28 => 0x38, // 8
        29 => 0x30, // 0
        31 => 0x4F, // O
        32 => 0x55, // U
        34 => 0x49, // I
        35 => 0x50, // P
        36 => 0x0D, // Return -> VK_RETURN
        37 => 0x4C, // L
        38 => 0x4A, // J
        40 => 0x4B, // K
        45 => 0x4E, // N
        46 => 0x4D, // M
        48 => 0x09, // Tab -> VK_TAB
        49 => 0x20, // Space -> VK_SPACE
        51 => 0x08, // Delete -> VK_BACK
        53 => 0x1B, // Escape -> VK_ESCAPE
        55 => {
            if swap_cmd_ctrl {
                0x11 // VK_CONTROL
            } else {
                0x5B // VK_LWIN
            }
        }
        56 | 60 => 0x10, // Shift -> VK_SHIFT
        58 | 61 => 0x12, // Option -> VK_MENU (Alt)
        59 | 62 => {
            if swap_cmd_ctrl {
                0x5B // VK_LWIN
            } else {
                0x11 // VK_CONTROL
            }
        }
        123 => 0x25, // Left
        124 => 0x27, // Right
        125 => 0x28, // Down
        126 => 0x26, // Up
        _ => k,
    }
}

fn windows_to_macos(k: u32, swap_cmd_ctrl: bool) -> u32 {
    match k {
        0x41 => 0,  // A
        0x53 => 1,  // S
        0x44 => 2,  // D
        0x46 => 3,  // F
        0x48 => 4,  // H
        0x47 => 5,  // G
        0x5A => 6,  // Z
        0x58 => 7,  // X
        0x43 => 8,  // C
        0x56 => 9,  // V
        0x42 => 11, // B
        0x51 => 12, // Q
        0x57 => 13, // W
        0x45 => 14, // E
        0x52 => 15, // R
        0x59 => 16, // Y
        0x54 => 17, // T
        0x31 => 18, // 1
        0x32 => 19, // 2
        0x33 => 20, // 3
        0x34 => 21, // 4
        0x36 => 22, // 6
        0x35 => 23, // 5
        0x39 => 25, // 9
        0x37 => 26, // 7
        0x38 => 28, // 8
        0x30 => 29, // 0
        0x4F => 31, // O
        0x55 => 32, // U
        0x49 => 34, // I
        0x50 => 35, // P
        0x0D => 36, // Return
        0x4C => 37, // L
        0x4A => 38, // J
        0x4B => 40, // K
        0x4E => 45, // N
        0x4D => 46, // M
        0x09 => 48, // Tab
        0x20 => 49, // Space
        0x08 => 51, // Backspace
        0x1B => 53, // Escape
        0x10 => 56, // Shift
        0x12 => 58, // Alt
        0x11 => {
            if swap_cmd_ctrl {
                55 // Cmd
            } else {
                59 // Ctrl
            }
        }
        0x5B | 0x5C => {
            if swap_cmd_ctrl {
                59 // Ctrl
            } else {
                55 // Cmd
            }
        }
        0x25 => 123, // Left
        0x27 => 124, // Right
        0x28 => 125, // Down
        0x26 => 126, // Up
        _ => k,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_common_keys_and_cmd_ctrl_swap() {
        assert_eq!(
            translate_keycode(36, PlatformKind::MacOS, PlatformKind::Windows, true),
            0x0D
        );
        assert_eq!(
            translate_keycode(55, PlatformKind::MacOS, PlatformKind::Windows, true),
            0x11
        );
        assert_eq!(
            translate_keycode(0x11, PlatformKind::Windows, PlatformKind::MacOS, true),
            55
        );
    }
}
