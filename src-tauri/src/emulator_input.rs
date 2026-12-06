use crate::models::EmulatorInputMode;
use std::fs;
use std::path::Path;

/// Applies a portable Keyboard or Gamepad (XInput/SDL) input profile to a supported
/// desktop emulator so every retro system works out-of-the-box with unified controls.
pub fn apply_input_profile(
    emu_id: &str,
    install_dir: &Path,
    exe_dir: &Path,
    mode: EmulatorInputMode,
) -> Result<(), String> {
    match emu_id {
        "dolphin" => configure_dolphin(exe_dir, mode),
        "retroarch" => configure_retroarch(exe_dir, mode),
        "pcsx2" => configure_pcsx2(exe_dir, mode),
        "duckstation" => configure_duckstation(exe_dir, mode),
        "ppsspp" => configure_ppsspp(exe_dir, mode),
        "melonds" => configure_melonds(exe_dir, mode),
        _ => {
            let _ = install_dir;
            Ok(())
        }
    }
}

/// Ensures `portable.txt` exists beside an emulator executable so it stores all config
/// inside its own directory rather than polluting the user's global Documents/AppData.
fn ensure_portable_marker(exe_dir: &Path) {
    let marker = exe_dir.join("portable.txt");
    if !marker.exists() {
        let _ = fs::write(&marker, "");
    }
}

/// Replaces (or appends) an INI section `[section_name]` in `path`, preserving all other sections.
fn upsert_ini_section(path: &Path, section_name: &str, kv_lines: &[(&str, &str)]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Failed creating dir {}: {e}", parent.display()))?;
    }
    let existing = fs::read_to_string(path).unwrap_or_default();
    let target_header = format!("[{section_name}]");

    let mut out_lines: Vec<String> = Vec::new();
    let mut in_target = false;
    let mut replaced = false;

    for raw_line in existing.lines() {
        let trimmed = raw_line.trim();
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            if in_target {
                in_target = false;
            }
            if trimmed.eq_ignore_ascii_case(&target_header) {
                in_target = true;
                replaced = true;
                out_lines.push(target_header.clone());
                for (k, v) in kv_lines {
                    out_lines.push(format!("{k} = {v}"));
                }
                continue;
            }
        }
        if !in_target {
            out_lines.push(raw_line.to_string());
        }
    }

    if !replaced {
        if !out_lines.is_empty() && !out_lines.last().map(|l| l.is_empty()).unwrap_or(true) {
            out_lines.push(String::new());
        }
        out_lines.push(target_header);
        for (k, v) in kv_lines {
            out_lines.push(format!("{k} = {v}"));
        }
    }

    let body = format!("{}\r\n", out_lines.join("\r\n"));
    fs::write(path, body).map_err(|e| format!("Failed writing {}: {e}", path.display()))
}

/// Updates flat `key = value` config files (like RetroArch `retroarch.cfg` or `melonDS.ini`).
fn upsert_flat_kv(path: &Path, pairs: &[(&str, &str)], sep: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Failed creating dir {}: {e}", parent.display()))?;
    }
    let existing = fs::read_to_string(path).unwrap_or_default();
    let mut lines: Vec<String> = existing.lines().map(|l| l.to_string()).collect();

    for (key, val) in pairs {
        let mut updated = false;
        for line in &mut lines {
            let trimmed = line.trim_start();
            if let Some(rest) = trimmed.strip_prefix(key) {
                let after = rest.trim_start();
                if after.starts_with('=') {
                    *line = format!("{key}{sep}{val}");
                    updated = true;
                    break;
                }
            }
        }
        if !updated {
            lines.push(format!("{key}{sep}{val}"));
        }
    }

    let body = format!("{}\r\n", lines.join("\r\n"));
    fs::write(path, body).map_err(|e| format!("Failed writing {}: {e}", path.display()))
}

fn configure_dolphin(exe_dir: &Path, mode: EmulatorInputMode) -> Result<(), String> {
    ensure_portable_marker(exe_dir);
    let cfg_dir = exe_dir.join("User").join("Config");
    fs::create_dir_all(&cfg_dir).map_err(|e| format!("Dolphin config dir error: {e}"))?;

    let gc_pad = cfg_dir.join("GCPadNew.ini");
    let wiimote = cfg_dir.join("WiimoteNew.ini");

    match mode {
        EmulatorInputMode::Keyboard => {
            upsert_ini_section(
                &gc_pad,
                "GCPad1",
                &[
                    ("Device", "DInput/0/Keyboard Mouse"),
                    ("Buttons/A", "`J`"),
                    ("Buttons/B", "`K`"),
                    ("Buttons/X", "`U`"),
                    ("Buttons/Y", "`I`"),
                    ("Buttons/Z", "`1`"),
                    ("Buttons/Start", "`RETURN`"),
                    ("Main Stick/Up", "`W`"),
                    ("Main Stick/Down", "`S`"),
                    ("Main Stick/Left", "`A`"),
                    ("Main Stick/Right", "`D`"),
                    ("C-Stick/Up", "`UP`"),
                    ("C-Stick/Down", "`DOWN`"),
                    ("C-Stick/Left", "`LEFT`"),
                    ("C-Stick/Right", "`RIGHT`"),
                    ("Triggers/L", "`Q`"),
                    ("Triggers/R", "`E`"),
                    ("D-Pad/Up", "`T`"),
                    ("D-Pad/Down", "`G`"),
                    ("D-Pad/Left", "`F`"),
                    ("D-Pad/Right", "`H`"),
                ],
            )?;
            upsert_ini_section(
                &wiimote,
                "Wiimote1",
                &[
                    ("Device", "DInput/0/Keyboard Mouse"),
                    ("Source", "1"),
                    ("Buttons/A", "`J` | `Click 0`"),
                    ("Buttons/B", "`K` | `Click 1`"),
                    ("Buttons/1", "`U`"),
                    ("Buttons/2", "`I`"),
                    ("Buttons/-", "`BACK`"),
                    ("Buttons/+", "`RETURN`"),
                    ("Buttons/Home", "`HOME`"),
                    ("D-Pad/Up", "`UP`"),
                    ("D-Pad/Down", "`DOWN`"),
                    ("D-Pad/Left", "`LEFT`"),
                    ("D-Pad/Right", "`RIGHT`"),
                    ("IR/Up", "`Cursor Y-`"),
                    ("IR/Down", "`Cursor Y+`"),
                    ("IR/Left", "`Cursor X-`"),
                    ("IR/Right", "`Cursor X+`"),
                    ("Shake/X", "`Click 2` | `SPACE`"),
                    ("Shake/Y", "`Click 2` | `SPACE`"),
                    ("Shake/Z", "`Click 2` | `SPACE`"),
                    ("Extension", "Nunchuk"),
                    ("Nunchuk/Buttons/C", "`Q`"),
                    ("Nunchuk/Buttons/Z", "`E`"),
                    ("Nunchuk/Stick/Up", "`W`"),
                    ("Nunchuk/Stick/Down", "`S`"),
                    ("Nunchuk/Stick/Left", "`A`"),
                    ("Nunchuk/Stick/Right", "`D`"),
                ],
            )?;
        }
        EmulatorInputMode::Gamepad => {
            upsert_ini_section(
                &gc_pad,
                "GCPad1",
                &[
                    ("Device", "XInput/0/Gamepad"),
                    ("Buttons/A", "`Button A`"),
                    ("Buttons/B", "`Button B`"),
                    ("Buttons/X", "`Button X`"),
                    ("Buttons/Y", "`Button Y`"),
                    ("Buttons/Z", "`Shoulder R`"),
                    ("Buttons/Start", "`Start`"),
                    ("Main Stick/Up", "`Left Y+`"),
                    ("Main Stick/Down", "`Left Y-`"),
                    ("Main Stick/Left", "`Left X-`"),
                    ("Main Stick/Right", "`Left X+`"),
                    ("C-Stick/Up", "`Right Y+`"),
                    ("C-Stick/Down", "`Right Y-`"),
                    ("C-Stick/Left", "`Right X-`"),
                    ("C-Stick/Right", "`Right X+`"),
                    ("Triggers/L", "`Trigger L`"),
                    ("Triggers/R", "`Trigger R`"),
                    ("D-Pad/Up", "`Pad N`"),
                    ("D-Pad/Down", "`Pad S`"),
                    ("D-Pad/Left", "`Pad W`"),
                    ("D-Pad/Right", "`Pad E`"),
                ],
            )?;
            upsert_ini_section(
                &wiimote,
                "Wiimote1",
                &[
                    ("Device", "XInput/0/Gamepad"),
                    ("Source", "1"),
                    ("Buttons/A", "`Button A`"),
                    ("Buttons/B", "`Trigger R`"),
                    ("Buttons/1", "`Button X`"),
                    ("Buttons/2", "`Button Y`"),
                    ("Buttons/-", "`Back`"),
                    ("Buttons/+", "`Start`"),
                    ("Buttons/Home", "`Guide`"),
                    ("D-Pad/Up", "`Pad N`"),
                    ("D-Pad/Down", "`Pad S`"),
                    ("D-Pad/Left", "`Pad W`"),
                    ("D-Pad/Right", "`Pad E`"),
                    ("IR/Up", "`Right Y+`"),
                    ("IR/Down", "`Right Y-`"),
                    ("IR/Left", "`Right X-`"),
                    ("IR/Right", "`Right X+`"),
                    ("Shake/X", "`Button B`"),
                    ("Shake/Y", "`Button B`"),
                    ("Shake/Z", "`Button B`"),
                    ("Extension", "Nunchuk"),
                    ("Nunchuk/Buttons/C", "`Shoulder L`"),
                    ("Nunchuk/Buttons/Z", "`Trigger L`"),
                    ("Nunchuk/Stick/Up", "`Left Y+`"),
                    ("Nunchuk/Stick/Down", "`Left Y-`"),
                    ("Nunchuk/Stick/Left", "`Left X-`"),
                    ("Nunchuk/Stick/Right", "`Left X+`"),
                ],
            )?;
        }
    }
    Ok(())
}

fn configure_retroarch(exe_dir: &Path, mode: EmulatorInputMode) -> Result<(), String> {
    let cfg = exe_dir.join("retroarch.cfg");
    match mode {
        EmulatorInputMode::Keyboard => upsert_flat_kv(
            &cfg,
            &[
                ("input_autodetect_enable", "\"false\""),
                ("input_player1_up", "\"w\""),
                ("input_player1_down", "\"s\""),
                ("input_player1_left", "\"a\""),
                ("input_player1_right", "\"d\""),
                ("input_player1_l_y_minus", "\"w\""),
                ("input_player1_l_y_plus", "\"s\""),
                ("input_player1_l_x_minus", "\"a\""),
                ("input_player1_l_x_plus", "\"d\""),
                ("input_player1_r_y_minus", "\"up\""),
                ("input_player1_r_y_plus", "\"down\""),
                ("input_player1_r_x_minus", "\"left\""),
                ("input_player1_r_x_plus", "\"right\""),
                ("input_player1_a", "\"j\""),
                ("input_player1_b", "\"k\""),
                ("input_player1_x", "\"u\""),
                ("input_player1_y", "\"i\""),
                ("input_player1_l", "\"q\""),
                ("input_player1_r", "\"e\""),
                ("input_player1_l2", "\"num1\""),
                ("input_player1_r2", "\"num3\""),
                ("input_player1_start", "\"enter\""),
                ("input_player1_select", "\"rshift\""),
                ("input_exit_emulator", "\"escape\""),
            ],
            " = ",
        ),
        EmulatorInputMode::Gamepad => upsert_flat_kv(
            &cfg,
            &[
                ("input_joypad_driver", "\"xinput\""),
                ("input_autodetect_enable", "\"true\""),
                ("input_player1_analog_dpad_mode", "\"1\""),
                ("input_exit_emulator", "\"escape\""),
            ],
            " = ",
        ),
    }
}

fn configure_pcsx2(exe_dir: &Path, mode: EmulatorInputMode) -> Result<(), String> {
    ensure_portable_marker(exe_dir);
    let ini = exe_dir.join("inis").join("PCSX2.ini");
    match mode {
        EmulatorInputMode::Keyboard => {
            upsert_ini_section(&ini, "InputSources", &[("Keyboard", "true"), ("SDL", "false")])?;
            upsert_ini_section(
                &ini,
                "Pad1",
                &[
                    ("Type", "DualShock2"),
                    ("Up", "Keyboard/Up"),
                    ("Down", "Keyboard/Down"),
                    ("Left", "Keyboard/Left"),
                    ("Right", "Keyboard/Right"),
                    ("LUp", "Keyboard/W"),
                    ("LDown", "Keyboard/S"),
                    ("LLeft", "Keyboard/A"),
                    ("LRight", "Keyboard/D"),
                    ("Cross", "Keyboard/J"),
                    ("Circle", "Keyboard/K"),
                    ("Square", "Keyboard/U"),
                    ("Triangle", "Keyboard/I"),
                    ("L1", "Keyboard/Q"),
                    ("R1", "Keyboard/E"),
                    ("L2", "Keyboard/1"),
                    ("R2", "Keyboard/3"),
                    ("Start", "Keyboard/Return"),
                    ("Select", "Keyboard/Backspace"),
                ],
            )
        }
        EmulatorInputMode::Gamepad => {
            upsert_ini_section(
                &ini,
                "InputSources",
                &[("Keyboard", "true"), ("SDL", "true"), ("XInput", "true")],
            )?;
            upsert_ini_section(
                &ini,
                "Pad1",
                &[
                    ("Type", "DualShock2"),
                    ("Up", "SDL-0/DPadUp"),
                    ("Down", "SDL-0/DPadDown"),
                    ("Left", "SDL-0/DPadLeft"),
                    ("Right", "SDL-0/DPadRight"),
                    ("LUp", "SDL-0/-LeftY"),
                    ("LDown", "SDL-0/+LeftY"),
                    ("LLeft", "SDL-0/-LeftX"),
                    ("LRight", "SDL-0/+LeftX"),
                    ("RUp", "SDL-0/-RightY"),
                    ("RDown", "SDL-0/+RightY"),
                    ("RLeft", "SDL-0/-RightX"),
                    ("RRight", "SDL-0/+RightX"),
                    ("Cross", "SDL-0/A"),
                    ("Circle", "SDL-0/B"),
                    ("Square", "SDL-0/X"),
                    ("Triangle", "SDL-0/Y"),
                    ("L1", "SDL-0/LeftShoulder"),
                    ("R1", "SDL-0/RightShoulder"),
                    ("L2", "SDL-0/+LeftTrigger"),
                    ("R2", "SDL-0/+RightTrigger"),
                    ("Start", "SDL-0/Start"),
                    ("Select", "SDL-0/Back"),
                ],
            )
        }
    }
}

fn configure_duckstation(exe_dir: &Path, mode: EmulatorInputMode) -> Result<(), String> {
    ensure_portable_marker(exe_dir);
    let ini = exe_dir.join("settings.ini");
    match mode {
        EmulatorInputMode::Keyboard => {
            upsert_ini_section(&ini, "InputSources", &[("SDL", "false"), ("XInput", "false")])?;
            upsert_ini_section(
                &ini,
                "Pad1",
                &[
                    ("Type", "AnalogController"),
                    ("Up", "Keyboard/Up"),
                    ("Down", "Keyboard/Down"),
                    ("Left", "Keyboard/Left"),
                    ("Right", "Keyboard/Right"),
                    ("LUp", "Keyboard/W"),
                    ("LDown", "Keyboard/S"),
                    ("LLeft", "Keyboard/A"),
                    ("LRight", "Keyboard/D"),
                    ("Cross", "Keyboard/J"),
                    ("Circle", "Keyboard/K"),
                    ("Square", "Keyboard/U"),
                    ("Triangle", "Keyboard/I"),
                    ("L1", "Keyboard/Q"),
                    ("R1", "Keyboard/E"),
                    ("L2", "Keyboard/1"),
                    ("R2", "Keyboard/3"),
                    ("Start", "Keyboard/Return"),
                    ("Select", "Keyboard/Backspace"),
                ],
            )
        }
        EmulatorInputMode::Gamepad => {
            upsert_ini_section(&ini, "InputSources", &[("SDL", "true"), ("XInput", "true")])?;
            upsert_ini_section(
                &ini,
                "Pad1",
                &[
                    ("Type", "AnalogController"),
                    ("Up", "SDL-0/DPadUp"),
                    ("Down", "SDL-0/DPadDown"),
                    ("Left", "SDL-0/DPadLeft"),
                    ("Right", "SDL-0/DPadRight"),
                    ("LUp", "SDL-0/-LeftY"),
                    ("LDown", "SDL-0/+LeftY"),
                    ("LLeft", "SDL-0/-LeftX"),
                    ("LRight", "SDL-0/+LeftX"),
                    ("RUp", "SDL-0/-RightY"),
                    ("RDown", "SDL-0/+RightY"),
                    ("RLeft", "SDL-0/-RightX"),
                    ("RRight", "SDL-0/+RightX"),
                    ("Cross", "SDL-0/A"),
                    ("Circle", "SDL-0/B"),
                    ("Square", "SDL-0/X"),
                    ("Triangle", "SDL-0/Y"),
                    ("L1", "SDL-0/LeftShoulder"),
                    ("R1", "SDL-0/RightShoulder"),
                    ("L2", "SDL-0/+LeftTrigger"),
                    ("R2", "SDL-0/+RightTrigger"),
                    ("Start", "SDL-0/Start"),
                    ("Select", "SDL-0/Back"),
                ],
            )
        }
    }
}

fn configure_ppsspp(exe_dir: &Path, mode: EmulatorInputMode) -> Result<(), String> {
    let ini = exe_dir
        .join("memstick")
        .join("PSP")
        .join("SYSTEM")
        .join("controls.ini");
    match mode {
        EmulatorInputMode::Keyboard => upsert_ini_section(
            &ini,
            "ControlMapping",
            &[
                ("Up", "1-19"),
                ("Down", "1-20"),
                ("Left", "1-21"),
                ("Right", "1-22"),
                ("An.Up", "1-51"),
                ("An.Down", "1-47"),
                ("An.Left", "1-29"),
                ("An.Right", "1-32"),
                ("Cross", "1-38"),
                ("Circle", "1-39"),
                ("Square", "1-49"),
                ("Triangle", "1-37"),
                ("L", "1-45"),
                ("R", "1-33"),
                ("Start", "1-66"),
                ("Select", "1-67"),
            ],
        ),
        EmulatorInputMode::Gamepad => upsert_ini_section(
            &ini,
            "ControlMapping",
            &[
                ("Up", "1-19,20-19"),
                ("Down", "1-20,20-20"),
                ("Left", "1-21,20-21"),
                ("Right", "1-22,20-22"),
                ("An.Up", "1-51,20-4003"),
                ("An.Down", "1-47,20-4002"),
                ("An.Left", "1-29,20-4001"),
                ("An.Right", "1-32,20-4000"),
                ("Cross", "1-38,20-96"),
                ("Circle", "1-39,20-97"),
                ("Square", "1-49,20-99"),
                ("Triangle", "1-37,20-100"),
                ("L", "1-45,20-102"),
                ("R", "1-33,20-103"),
                ("Start", "1-66,20-108"),
                ("Select", "1-67,20-109"),
            ],
        ),
    }
}

fn configure_melonds(exe_dir: &Path, mode: EmulatorInputMode) -> Result<(), String> {
    let ini = exe_dir.join("melonDS.ini");
    // Qt keycodes: W=87, S=83, A=65, D=68, J=74, K=75, U=85, I=73, Q=81, E=69, Return=16777220, Backspace=16777219
    let base_keys: &[(&str, &str)] = &[
        ("Key_Up", "87"),
        ("Key_Down", "83"),
        ("Key_Left", "65"),
        ("Key_Right", "68"),
        ("Key_A", "74"),
        ("Key_B", "75"),
        ("Key_X", "85"),
        ("Key_Y", "73"),
        ("Key_L", "81"),
        ("Key_R", "69"),
        ("Key_Start", "16777220"),
        ("Key_Select", "16777219"),
    ];
    upsert_flat_kv(&ini, base_keys, "=")?;
    match mode {
        EmulatorInputMode::Keyboard => upsert_flat_kv(
            &ini,
            &[
                ("Joy_A", "-1"),
                ("Joy_B", "-1"),
                ("Joy_X", "-1"),
                ("Joy_Y", "-1"),
                ("Joy_L", "-1"),
                ("Joy_R", "-1"),
                ("Joy_Start", "-1"),
                ("Joy_Select", "-1"),
                ("Joy_Up", "-1"),
                ("Joy_Down", "-1"),
                ("Joy_Left", "-1"),
                ("Joy_Right", "-1"),
            ],
            "=",
        ),
        EmulatorInputMode::Gamepad => upsert_flat_kv(
            &ini,
            &[
                ("JoystickID", "0"),
                ("Joy_A", "0"),
                ("Joy_B", "1"),
                ("Joy_X", "2"),
                ("Joy_Y", "3"),
                ("Joy_L", "4"),
                ("Joy_R", "5"),
                ("Joy_Select", "6"),
                ("Joy_Start", "7"),
                ("Joy_Up", "257"),
                ("Joy_Down", "260"),
                ("Joy_Left", "264"),
                ("Joy_Right", "258"),
            ],
            "=",
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn writes_portable_dolphin_keyboard_and_switches_to_gamepad() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("hextapp_emu_in_{unique}"));
        fs::create_dir_all(&dir).unwrap();

        apply_input_profile("dolphin", &dir, &dir, EmulatorInputMode::Keyboard).unwrap();
        assert!(dir.join("portable.txt").exists());
        let kb = fs::read_to_string(dir.join("User").join("Config").join("GCPadNew.ini")).unwrap();
        assert!(kb.contains("DInput/0/Keyboard Mouse"));
        assert!(kb.contains("Main Stick/Up = `W`"));

        apply_input_profile("dolphin", &dir, &dir, EmulatorInputMode::Gamepad).unwrap();
        let gp = fs::read_to_string(dir.join("User").join("Config").join("GCPadNew.ini")).unwrap();
        assert!(gp.contains("XInput/0/Gamepad"));
        assert!(!gp.contains("DInput/0/Keyboard Mouse"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn updates_retroarch_cfg_preserving_existing_entries() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("hextapp_ra_in_{unique}"));
        fs::create_dir_all(&dir).unwrap();
        let cfg = dir.join("retroarch.cfg");
        fs::write(&cfg, "video_fullscreen = \"true\"\r\ninput_player1_a = \"z\"\r\n").unwrap();

        apply_input_profile("retroarch", &dir, &dir, EmulatorInputMode::Keyboard).unwrap();
        let out = fs::read_to_string(&cfg).unwrap();
        assert!(out.contains("video_fullscreen = \"true\""));
        assert!(out.contains("input_player1_a = \"j\""));
        assert!(out.contains("input_autodetect_enable = \"false\""));

        let _ = fs::remove_dir_all(&dir);
    }
}
