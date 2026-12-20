//! The `soulshale-ui` plugin, when the server has it: the `soulshale-ui-pack` service carries
//! the badge images in its resource pack, and the `soulshale-ui-hud` service shows Twitch chat
//! in a corner of the screen (`/tw mode panel`).

use soulshale_plugin::prelude::*;

/// This plugin's id: the owner of its resource pack files and HUD widget.
const OWNER: &str = "soulshale-twitch";
/// The key of the chat panel widget in the HUD.
const PANEL_KEY: &str = "twitch";
/// The first version of `soulshale-ui-hud` whose widget specs understand `trim` (the panel
/// keeps its last rows).
const HUD_TRIM_VERSION: u32 = 2;

pub const OK: u32 = 0;
pub const UNCHANGED: u32 = 1;
const LOADED: u32 = 2;
pub const NO_PACK: u32 = 17;
pub const DISABLED: u32 = 18;

/// A status code of a `soulshale-ui` service, in words.
pub fn status_name(code: u32) -> &'static str {
    match code {
        OK => "ok",
        UNCHANGED => "unchanged",
        2 => "invalid argument",
        10 => "bad path",
        11 => "bad JSON",
        12 => "bad spec",
        13 => "not the owner",
        14 => "not found",
        15 => "too large",
        16 => "limit",
        NO_PACK => "no resource pack (port = 0)",
        DISABLED => "soulshale-ui is disabled",
        19 => "internal error",
        _ => "unknown status",
    }
}

#[repr(C)]
struct PackFile {
    path: *const u8,
    path_len: usize,
    data: *const u8,
    data_len: usize,
}

#[repr(C)]
#[allow(dead_code)]
struct PackInfo {
    size: u32,
    state: u32,
    revision: u64,
    files: u32,
    bytes: u64,
    sha1: [u8; 40],
}

/// The `soulshale-ui-pack` service, version 1, as `soulshale-ui` defines it.
#[repr(C)]
#[derive(Debug)]
#[allow(dead_code)]
struct PackTable {
    put: unsafe extern "C" fn(
        owner: *const u8,
        owner_len: usize,
        files: *const PackFile,
        count: usize,
    ) -> u32,
    remove: unsafe extern "C" fn(
        owner: *const u8,
        owner_len: usize,
        path: *const u8,
        path_len: usize,
    ) -> u32,
    clear: unsafe extern "C" fn(owner: *const u8, owner_len: usize) -> u32,
    info: unsafe extern "C" fn(out: *mut PackInfo) -> u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
#[allow(dead_code)]
struct Measure {
    rows: u32,
    widest_px: u32,
    height_px: u32,
}

/// The `soulshale-ui-hud` service, version 1, as `soulshale-ui` defines it.
#[repr(C)]
#[derive(Debug)]
#[allow(dead_code)]
struct HudTable {
    set_widget: unsafe extern "C" fn(
        player_hi: u64,
        player_lo: u64,
        owner: *const u8,
        owner_len: usize,
        key: *const u8,
        key_len: usize,
        spec_json: *const u8,
        spec_len: usize,
    ) -> u32,
    remove_widget: unsafe extern "C" fn(
        player_hi: u64,
        player_lo: u64,
        owner: *const u8,
        owner_len: usize,
        key: *const u8,
        key_len: usize,
    ) -> u32,
    set_visible: unsafe extern "C" fn(
        player_hi: u64,
        player_lo: u64,
        owner: *const u8,
        owner_len: usize,
        key: *const u8,
        key_len: usize,
        visible: u32,
    ) -> u32,
    clear_owner: unsafe extern "C" fn(
        player_hi: u64,
        player_lo: u64,
        owner: *const u8,
        owner_len: usize,
    ) -> u32,
    measure: unsafe extern "C" fn(
        lines_json: *const u8,
        lines_len: usize,
        width: u32,
        out: *mut Measure,
    ) -> u32,
    pack_state: unsafe extern "C" fn(player_hi: u64, player_lo: u64) -> u32,
    set_hud_enabled: unsafe extern "C" fn(player_hi: u64, player_lo: u64, enabled: u32) -> u32,
    hud_enabled: unsafe extern "C" fn(player_hi: u64, player_lo: u64) -> u32,
}

fn service<T>(name: &str) -> Option<(&'static T, u32)> {
    // SAFETY: version 1 of each service is the `repr(C)` table defined above; later versions
    // only add fields at the end.
    match unsafe { soulshale_plugin::find_service::<T>(name) } {
        Ok(Some((table, version))) if version >= 1 => Some((table, version)),
        _ => None,
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Hud {
    pack: Option<&'static PackTable>,
    hud: Option<(&'static HudTable, u32)>,
}

impl Hud {
    /// The services, once `soulshale-ui` is enabled (`soft-depends` in plugin.toml).
    pub fn find() -> Option<Hud> {
        let pack = service::<PackTable>("soulshale-ui-pack").map(|(table, _)| table);
        let hud = service::<HudTable>("soulshale-ui-hud");
        (pack.is_some() || hud.is_some()).then_some(Hud { pack, hud })
    }

    /// Whether the HUD can show the chat panel (`soulshale-ui-hud` version 2 or newer).
    pub fn has_panel(self) -> bool {
        self.hud
            .is_some_and(|(_, version)| version >= HUD_TRIM_VERSION)
    }

    /// Adds or replaces files in the server's resource pack (`assets/soulshale-twitch/...`).
    pub fn put_files(self, files: &[(String, Vec<u8>)]) -> u32 {
        let Some(pack) = self.pack else {
            return DISABLED;
        };
        if files.is_empty() {
            return UNCHANGED;
        }
        let mut result = UNCHANGED;
        for chunk in files.chunks(1024) {
            let entries: Vec<PackFile> = chunk
                .iter()
                .map(|(path, data)| PackFile {
                    path: path.as_ptr(),
                    path_len: path.len(),
                    data: data.as_ptr(),
                    data_len: data.len(),
                })
                .collect();
            // SAFETY: the owner, paths and data stay valid for the call; the table is version 1.
            let code =
                unsafe { (pack.put)(OWNER.as_ptr(), OWNER.len(), entries.as_ptr(), entries.len()) };
            match code {
                OK => result = OK,
                UNCHANGED => {}
                other => return other,
            }
        }
        result
    }

    /// Removes the plugin's files from the resource pack (on disable).
    pub fn clear_pack(self) {
        if let Some(pack) = self.pack {
            // SAFETY: the owner stays valid for the call; the table is version 1.
            unsafe { (pack.clear)(OWNER.as_ptr(), OWNER.len()) };
        }
    }

    /// Replaces the player's chat panel, or removes it when `lines` is empty. The widget asks
    /// the HUD to keep its last rows, so the newest messages stay visible whatever `rows`,
    /// `width` and `max_rows` the server is set to.
    pub fn set_panel(self, player: Uuid, lines: &[String]) {
        let Some((hud, version)) = self.hud else {
            return;
        };
        if version < HUD_TRIM_VERSION {
            return;
        }
        if lines.is_empty() {
            self.clear_panel(player);
            return;
        }
        let spec = panel_spec(lines);
        // SAFETY: every pointer stays valid for the call; the table is version 1.
        let code = unsafe {
            (hud.set_widget)(
                player.hi,
                player.lo,
                OWNER.as_ptr(),
                OWNER.len(),
                PANEL_KEY.as_ptr(),
                PANEL_KEY.len(),
                spec.as_ptr(),
                spec.len(),
            )
        };
        if code != OK && code != UNCHANGED {
            soulshale_plugin::debug!("twitch panel: {}", status_name(code));
        }
    }

    /// Removes the player's chat panel widget.
    pub fn clear_panel(self, player: Uuid) {
        let Some((hud, _)) = self.hud else {
            return;
        };
        // SAFETY: the pointers stay valid for the call; the table is version 1.
        unsafe {
            (hud.remove_widget)(
                player.hi,
                player.lo,
                OWNER.as_ptr(),
                OWNER.len(),
                PANEL_KEY.as_ptr(),
                PANEL_KEY.len(),
            );
        }
    }

    /// Whether the player loaded the server's resource pack (and so sees badge images).
    pub fn has_pack(self, player: Uuid) -> bool {
        // SAFETY: a plain call; state 2 is `LOADED`.
        self.hud
            .is_some_and(|(hud, _)| unsafe { (hud.pack_state)(player.hi, player.lo) == LOADED })
    }
}

/// The widget JSON of the panel: the messages, in order, keeping the last rows that fit.
fn panel_spec(lines: &[String]) -> String {
    format!(r#"{{"trim":"start","lines":[{}]}}"#, lines.join(","))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(n: usize) -> Vec<String> {
        (0..n).map(|i| format!(r#"{{"text":"m{i}"}}"#)).collect()
    }

    #[test]
    fn panel_spec_is_a_tail_trimmed_widget_with_lines() {
        let spec = panel_spec(&lines(2));
        let value: serde_json::Value = serde_json::from_str(&spec).unwrap();
        assert_eq!(value["trim"], "start");
        let widget_lines = value["lines"].as_array().unwrap();
        assert_eq!(widget_lines.len(), 2);
        assert_eq!(widget_lines[1]["text"], "m1");
    }
}
