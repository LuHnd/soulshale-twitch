//! Linked Twitch accounts: linking by a code confirmed on twitch.tv/activate, sending chat
//! messages as the player, and `links.txt` (`name login user_id access refresh` per line),
//! readable by the server's user only. The tokens can only send chat messages.

use std::collections::HashMap;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};

use soulshale_plugin::prelude::*;

use crate::api::{self, Api, Tokens};
use crate::messages::fill;
use crate::ui::tell;
use crate::{Shared, lock, write_file};

#[derive(Clone, Debug, PartialEq)]
pub struct Link {
    pub login: String,
    pub user_id: String,
    pub tokens: Tokens,
}

/// Work for the thread that talks to the Twitch API for players.
pub enum Job {
    Link {
        player: Uuid,
        key: String,
    },
    Send {
        player: Uuid,
        key: String,
        channel: String,
        text: String,
    },
    /// Tells Twitch an unlinked token is dead.
    Revoke(String),
}

/// A link waiting for the player to confirm its code.
struct Pending {
    player: Uuid,
    device_code: String,
    interval: u64,
    next: Instant,
    until: Instant,
}

pub fn parse(text: &str) -> HashMap<String, Link> {
    text.lines()
        .filter_map(|line| {
            let w: Vec<&str> = line.split_whitespace().collect();
            let [name, login, user_id, access, refresh] = w.as_slice() else {
                return None;
            };
            let link = Link {
                login: (*login).to_owned(),
                user_id: (*user_id).to_owned(),
                tokens: Tokens {
                    access: (*access).to_owned(),
                    refresh: (*refresh).to_owned(),
                },
            };
            Some(((*name).to_owned(), link))
        })
        .collect()
}

pub fn format(links: &HashMap<String, Link>) -> String {
    let mut lines: Vec<String> = links
        .iter()
        .map(|(name, l)| {
            format!(
                "{name} {} {} {} {}\n",
                l.login, l.user_id, l.tokens.access, l.tokens.refresh
            )
        })
        .collect();
    lines.sort();
    lines.concat()
}

impl Shared {
    pub(crate) fn queue(&self, job: Job) {
        if let Some(jobs) = lock(&self.jobs).as_ref() {
            let _ = jobs.send(job);
        }
    }

    /// Writes `links.txt` under the lock, so an older state never overwrites a newer one.
    fn save_links(&self) {
        let links = lock(&self.links);
        if let Err(e) = write_file(&self.links_file, format(&links), true) {
            soulshale_plugin::warn!("could not save {}: {e}", self.links_file.display());
        }
    }

    /// `/tw link`.
    pub(crate) fn link(&self, player: &Player) -> Result<()> {
        if !self.settings.can_link() {
            return Err(Error::msg(self.settings.messages.not_set_up));
        }
        let key = player.name()?.to_lowercase();
        // The code is still on screen: chat waits while it does.
        if lock(&self.linking).contains(&key) {
            return Ok(());
        }
        self.queue(Job::Link {
            player: player.uuid(),
            key,
        });
        Ok(())
    }

    /// `/tw unlink`: cancels a link in progress, or forgets the account and revokes its token.
    pub(crate) fn unlink(&self, player: &Player) -> Result<()> {
        let key = player.name()?.to_lowercase();
        if lock(&self.linking).remove(&key) {
            tell(player.uuid(), self.settings.messages.link_cancelled, "gray");
        }
        let link = lock(&self.links).remove(&key);
        if let Some(link) = link {
            self.save_links();
            self.queue(Job::Revoke(link.tokens.access));
        }
        self.menu(player)
    }

    /// Talks to the Twitch API for players until the plugin is disabled.
    pub(crate) fn run_jobs(&self, jobs: &mpsc::Receiver<Job>) {
        let s = &self.settings;
        let mut api = Api::new(&s.client_id, &s.client_secret);
        // Channel name -> user ID, for sending.
        let mut ids: HashMap<String, String> = HashMap::new();
        let mut pending: HashMap<String, Pending> = HashMap::new();
        while !self.stopped() {
            match jobs.recv_timeout(Duration::from_millis(500)) {
                Ok(Job::Link { player, key }) => match api.device() {
                    Ok(device) => {
                        lock(&self.linking).insert(key.clone());
                        let _ = Player::new(player)
                            .send(self.code_line(&device.user_code, &device.url));
                        let now = Instant::now();
                        pending.insert(
                            key,
                            Pending {
                                player,
                                device_code: device.device_code,
                                interval: device.interval,
                                next: now + Duration::from_secs(device.interval),
                                until: now + Duration::from_secs(device.expires_in),
                            },
                        );
                    }
                    Err(e) => self.failed(player, &e),
                },
                Ok(Job::Send {
                    player,
                    key,
                    channel,
                    text,
                }) => self.send(&mut api, &mut ids, player, &key, &channel, &text),
                Ok(Job::Revoke(token)) => {
                    if let Err(e) = api.revoke(&token) {
                        soulshale_plugin::warn!("Twitch API: {e}");
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
            self.poll_links(&api, &mut pending);
        }
    }

    fn failed(&self, player: Uuid, error: &str) {
        soulshale_plugin::warn!("Twitch API: {error}");
        tell(player, self.settings.messages.unreachable, "red");
    }

    /// Asks Twitch about the codes that are due.
    fn poll_links(&self, api: &Api, pending: &mut HashMap<String, Pending>) {
        let m = self.settings.messages;
        // Cancelled with /tw unlink.
        let linking = lock(&self.linking).clone();
        pending.retain(|key, _| linking.contains(key));
        let now = Instant::now();
        let due: Vec<String> = pending
            .iter()
            .filter(|(_, p)| p.next <= now)
            .map(|(key, _)| key.clone())
            .collect();
        for key in due {
            if self.stopped() {
                return;
            }
            let Some(p) = pending.get_mut(&key) else {
                continue;
            };
            let player = p.player;
            let answer = if now >= p.until {
                Err(m.code_expired)
            } else {
                p.next = now + Duration::from_secs(p.interval);
                match api.poll(&p.device_code) {
                    Ok(api::Poll::Pending) | Err(_) => continue,
                    Ok(api::Poll::SlowDown) => {
                        p.interval += 5;
                        continue;
                    }
                    Ok(api::Poll::Failed) => Err(m.link_cancelled),
                    Ok(api::Poll::Done(tokens)) => Ok(tokens),
                }
            };
            pending.remove(&key);
            lock(&self.linking).remove(&key);
            match answer.map(|tokens| (api.whoami(&tokens.access), tokens)) {
                Err(text) => tell(player, text, "red"),
                Ok((Err(e), _)) => self.failed(player, &e),
                Ok((Ok((login, user_id)), tokens)) => {
                    soulshale_plugin::info!("{key} linked Twitch account {login}");
                    let text = fill(
                        m.linked,
                        &[("login", &login), ("prefix", &self.settings.prefix)],
                    );
                    let link = Link {
                        login,
                        user_id,
                        tokens,
                    };
                    let old = lock(&self.links).insert(key, link);
                    self.save_links();
                    // Linked again: the old token is of no more use.
                    if let Some(old) = old {
                        let _ = api.revoke(&old.tokens.access);
                    }
                    tell(player, &text, "green");
                }
            }
        }
    }

    /// Sends a chat message as the player, refreshing its token once if Twitch asks.
    fn send(
        &self,
        api: &mut Api,
        ids: &mut HashMap<String, String>,
        player: Uuid,
        key: &str,
        channel: &str,
        text: &str,
    ) {
        let m = self.settings.messages;
        let broadcaster = match ids.get(channel) {
            Some(id) => id.clone(),
            None => match api.user_id(channel) {
                Ok(id) => {
                    ids.insert(channel.to_owned(), id.clone());
                    id
                }
                Err(e) => return self.failed(player, &e),
            },
        };
        for retry in [false, true] {
            let Some(link) = lock(&self.links).get(key).cloned() else {
                return;
            };
            match api.send(&link.tokens.access, &broadcaster, &link.user_id, text) {
                Ok(api::Sent::Ok) => {
                    soulshale_plugin::info!("[TW → {channel}] {key} ({}): {text}", link.login);
                    // Viewers of the channel see it come back from Twitch; the others get this.
                    if !self.watches(&self.pref(key), channel) {
                        let echo = fill(m.sent_to, &[("channel", channel), ("text", text)]);
                        tell(player, &echo, "gray");
                    }
                    return;
                }
                Ok(api::Sent::Dropped(reason)) => {
                    return tell(player, &fill(m.not_sent, &[("reason", &reason)]), "red");
                }
                Ok(api::Sent::Unauthorized) if !retry => match api.refresh(&link.tokens.refresh) {
                    Ok(Some(tokens)) => {
                        if let Some(link) = lock(&self.links).get_mut(key) {
                            link.tokens = tokens;
                        }
                        self.save_links();
                    }
                    Ok(None) => break,
                    Err(e) => return self.failed(player, &e),
                },
                Ok(api::Sent::Unauthorized) => break,
                Err(e) => return self.failed(player, &e),
            }
        }
        // Twitch no longer accepts the link (revoked, or the password changed).
        lock(&self.links).remove(key);
        self.save_links();
        tell(player, m.link_lost, "red");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_round_trip() {
        let links = parse("vbvc vbvc_tw 123 acc ref\nbroken line\n");
        assert_eq!(links.len(), 1);
        assert_eq!(links["vbvc"].user_id, "123");
        assert_eq!(format(&links), "vbvc vbvc_tw 123 acc ref\n");
    }
}
