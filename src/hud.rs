//! The `soulshale-hud` plugin, when the server has it: its resource pack carries the badge
//! images, and its HUD shows Twitch chat in a corner of the screen (`/tw mode panel`).

use soulshale_plugin::prelude::*;

/// The service's table, version 1, as `soulshale-hud` defines it.
#[derive(Debug)]
#[repr(C)]
struct Table {
    add_file:
        unsafe extern "C" fn(path: *const u8, path_len: usize, data: *const u8, data_len: usize),
    set_lines: unsafe extern "C" fn(
        player_hi: u64,
        player_lo: u64,
        key: *const u8,
        key_len: usize,
        lines: *const u8,
        lines_len: usize,
    ),
    has_pack: unsafe extern "C" fn(player_hi: u64, player_lo: u64) -> u32,
}

#[derive(Clone, Copy, Debug)]
pub struct Hud(&'static Table);

impl Hud {
    /// The service, once `soulshale-hud` is enabled.
    pub fn find() -> Option<Hud> {
        // SAFETY: version 1 of the service is `Table`; later versions only add fields.
        match unsafe { soulshale_plugin::find_service::<Table>("soulshale-hud") } {
            Ok(Some((table, version))) if version >= 1 => Some(Hud(table)),
            _ => None,
        }
    }

    /// Adds a file to the server's resource pack.
    pub fn add_file(self, path: &str, data: &[u8]) {
        // SAFETY: the buffers are valid for the call.
        unsafe { (self.0.add_file)(path.as_ptr(), path.len(), data.as_ptr(), data.len()) }
    }

    /// Replaces this plugin's lines on a player's HUD: a JSON array of text components.
    pub fn set_lines(self, player: Uuid, lines: &str) {
        let key = "twitch";
        // SAFETY: the buffers are valid for the call.
        unsafe {
            (self.0.set_lines)(
                player.hi,
                player.lo,
                key.as_ptr(),
                key.len(),
                lines.as_ptr(),
                lines.len(),
            );
        }
    }

    /// Whether the player loaded the resource pack.
    pub fn has_pack(self, player: Uuid) -> bool {
        // SAFETY: a plain call.
        unsafe { (self.0.has_pack)(player.hi, player.lo) == 1 }
    }
}
