//! Stream announcements: every minute the announced channels are checked, and players hear
//! when one goes live or ends, with a button to show its chat.

use soulshale_plugin::prelude::*;

use crate::api::Api;
use crate::messages::fill;
use crate::ui::{line, part};
use crate::{Shared, lock};

impl Shared {
    /// Checks which announced channels are live until the plugin is disabled.
    pub(crate) fn run_live(&self) {
        let s = &self.settings;
        let mut api = Api::new(&s.client_id, &s.client_secret);
        let mut first = true;
        let mut failing = false;
        while !self.stopped() {
            match api.live(&s.announce) {
                Ok(now) => {
                    failing = false;
                    let before = std::mem::replace(&mut *lock(&self.live), now.clone());
                    for (channel, title) in &now {
                        if !before.contains_key(channel) {
                            soulshale_plugin::info!("{channel} is live: {title}");
                            // Streams already running at start are not news.
                            if !first {
                                self.announce_live(channel, title);
                            }
                        }
                    }
                    for channel in before.keys().filter(|c| !now.contains_key(*c)) {
                        soulshale_plugin::info!("{channel} ended the stream");
                        self.announce_end(channel);
                    }
                    first = false;
                }
                // Once until it works again.
                Err(e) if !failing => {
                    soulshale_plugin::warn!("Twitch API: {e}");
                    failing = true;
                }
                Err(_) => {}
            }
            self.pause(60);
        }
    }

    fn announce_live(&self, channel: &str, title: &str) {
        for (player, _, pref) in self.viewers() {
            let cta = !self.watches(&pref, channel);
            let _ = player.send(self.live_line(channel, title, cta));
        }
    }

    fn announce_end(&self, channel: &str) {
        let text = fill(self.settings.messages.ended, &[("channel", channel)]);
        let ended = line(&[part(&text, "gray")]);
        for (player, _, _) in self.viewers() {
            let _ = player.send(ended.clone());
        }
    }

    /// Invites a player who joins during a stream to its chat.
    pub(crate) fn invite(&self, player: Uuid, name: &str) {
        if !self.settings.announce_on_join {
            return;
        }
        let pref = self.pref(&name.to_lowercase());
        let live = lock(&self.live).clone();
        for (channel, title) in live {
            if !self.watches(&pref, &channel) {
                let _ = Player::new(player).send(self.live_line(&channel, &title, true));
            }
        }
    }
}
