// Keep the Windows virtual key in the low byte, so old single-key profiles
// have the same representation and require no conversion.
pub const CTRL: i32 = 1 << 8;
pub const ALT: i32 = 1 << 9;
pub const SHIFT: i32 = 1 << 10;
const WIN: i32 = 1 << 11;
pub const ESC: i32 = 27;

pub fn primary(binding: i32) -> i32 {
    binding & 0xff
}
pub fn modifiers(down: impl Fn(i32) -> bool) -> i32 {
    let mut mask = 0;
    for (vk, bit) in [(17, CTRL), (18, ALT), (16, SHIFT), (91, WIN), (92, WIN)] {
        if down(vk) {
            mask |= bit;
        }
    }
    mask
}
pub fn valid(binding: i32) -> bool {
    binding & !(0xff | CTRL | ALT | SHIFT) == 0
        && matches!(primary(binding),
        2|4..=6|8|9|13|19|20|32..=40|45|46|48..=57|65..=90|96..=107|109..=135|144|145|186..=192|219..=222|226)
}
pub fn capture(previous: &[bool; 256], current: &[bool; 256]) -> Option<i32> {
    let fresh = |i: usize| current[i] && !previous[i];
    if fresh(ESC as usize) {
        return Some(ESC);
    }
    let mods = modifiers(|vk| current[vk as usize]);
    (2..256)
        .find(|&i| fresh(i) && valid(i as i32 | mods))
        .map(|i| i as i32 | mods)
}
pub fn label(binding: i32) -> String {
    let mut result = String::new();
    for (bit, name) in [(CTRL, "Ctrl+"), (ALT, "Alt+"), (SHIFT, "Shift+")] {
        if binding & bit != 0 {
            result.push_str(name);
        }
    }
    let key = primary(binding);
    let name = match key {
        0 => "…",
        2 => "ПКМ",
        4 => "СКМ",
        5 => "Мышь 4",
        6 => "Мышь 5",
        8 => "Backspace",
        9 => "Tab",
        13 => "Enter",
        19 => "Pause",
        20 => "CapsLock",
        32 => "Пробел",
        33 => "PgUp",
        34 => "PgDn",
        35 => "End",
        36 => "Home",
        37 => "Влево",
        38 => "Вверх",
        39 => "Вправо",
        40 => "Вниз",
        45 => "Ins",
        46 => "Del",
        48..=57 | 65..=90 => {
            result.push(key as u8 as char);
            return result;
        }
        96..=105 => return format!("{result}Num {}", key - 96),
        106 => "Num *",
        107 => "Num +",
        109 => "Num -",
        110 => "Num .",
        111 => "Num /",
        112..=135 => return format!("{result}F{}", key - 111),
        144 => "NumLock",
        145 => "Scroll",
        186 => ";",
        187 => "=",
        188 => ",",
        189 => "-",
        190 => ".",
        191 => "/",
        192 => "Ё",
        219 => "[",
        220 => "\\",
        221 => "]",
        222 => "'",
        226 => "OEM102",
        _ => "?",
    };
    result.push_str(name);
    result
}

// Toggle only on a new primary-key press. Releasing Alt while still holding 5
// must not invoke a second action assigned to plain 5.
pub fn actions(
    bindings: [i32; 3],
    enabled: [bool; 3],
    pressed: [bool; 3],
    held: [bool; 3],
    mods: i32,
) -> [bool; 3] {
    std::array::from_fn(|i| {
        let required = bindings[i] & !0xff;
        enabled[i]
            && pressed[i]
            && if i == 1 {
                mods & required == required
            } else {
                !held[i] && mods == required
            }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn keys(vks: &[usize]) -> [bool; 256] {
        std::array::from_fn(|i| vks.contains(&i))
    }
    #[test]
    fn capture_keyboard_mouse_and_cancel() {
        for (mods, key, expected) in [
            (&[18][..], 53, "Alt+5"),
            (&[16][..], 121, "Shift+F10"),
            (&[17][..], 2, "Ctrl+ПКМ"),
            (&[17, 18, 16][..], 75, "Ctrl+Alt+Shift+K"),
            (&[][..], 119, "F8"),
            (&[][..], 6, "Мышь 5"),
        ] {
            let held = keys(mods);
            assert_eq!(capture(&keys(&[]), &held), None);
            let mut now = held;
            now[key] = true;
            let binding = capture(&held, &now).unwrap();
            assert!(valid(binding));
            assert_eq!(label(binding), expected);
            assert_eq!(capture(&now, &now), None);
        }
        assert_eq!(capture(&keys(&[]), &keys(&[18, 27])), Some(ESC));
        assert_eq!(capture(&keys(&[]), &keys(&[91, 53])), None);
        for key in 0..256 {
            if valid(key) {
                assert_ne!(label(key), "?");
            }
        }
    }
    #[test]
    fn aim_allows_sprint_and_extra_modifiers() {
        for mods in [0, SHIFT, ALT, CTRL | SHIFT, CTRL | ALT | SHIFT, WIN] {
            let aim = |key| {
                actions(
                    [119, key, 120],
                    [true; 3],
                    [false, true, false],
                    [true; 3],
                    mods,
                )[1]
            };
            assert!(aim(2));
            assert_eq!(aim(CTRL | 2), mods & CTRL != 0);
        }
    }
    #[test]
    fn same_primary_exact_modifiers_and_release() {
        let run = |mods, held| {
            actions(
                [53, CTRL | 2, ALT | 53],
                [true; 3],
                [true; 3],
                [held; 3],
                mods,
            )
        };
        assert_eq!(run(0, false), [true, false, false]);
        assert_eq!(run(ALT, false), [false, false, true]);
        assert_eq!(run(ALT | SHIFT, false), [false; 3]);
        assert_eq!(run(ALT, true), [false; 3]);
        assert_eq!(run(0, true), [false; 3]);
        assert_eq!(run(CTRL, true), [false, true, false]);
        assert_eq!(
            actions(
                [53, CTRL | 2, ALT | 53],
                [true; 3],
                [false; 3],
                [true; 3],
                CTRL
            ),
            [false; 3]
        );
    }
}
