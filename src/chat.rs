//! Reading Twitch chat: one anonymous IRC connection joined to every channel an online player
//! watches, each message sent to that channel's viewers. Also the game chat side: hiding it
//! from players in Twitch-only mode, and `!text` going to Twitch.

use std::collections::{BTreeSet, HashMap};
use std::io::{self, BufRead, BufReader, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::Arc;
use std::time::Duration;

use soulshale_plugin::prelude::*;

use crate::account::Job;
use crate::irc::{self, Event, json};
use crate::messages::{Messages, fill};
use crate::prefs::{Mode, Pref};
use crate::{Shared, lock, same};

/// Messages of each channel kept for the HUD.
const RECENT: usize = 10;

impl Shared {
    /// Online players with their choices.
    pub(crate) fn viewers(&self) -> Vec<(Player, String, Pref)> {
        let Ok(players) = Player::online() else {
            return Vec::new();
        };
        players
            .into_iter()
            .filter_map(|p| {
                let key = p.name().ok()?.to_lowercase();
                let pref = self.pref(&key);
                Some((p, key, pref))
            })
            .collect()
    }

    /// The channels online players watch, at most `max-channels`.
    fn wanted(&self) -> BTreeSet<String> {
        self.viewers()
            .iter()
            .filter(|(_, _, pref)| pref.mode.shows_twitch())
            .map(|(_, _, pref)| self.channel(pref).to_owned())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .take(self.settings.max_channels)
            .collect()
    }

    /// Joins the channels someone watches and leaves the others.
    pub(crate) fn sync(&self) {
        let wanted = self.wanted();
        let mut conn = lock(&self.conn);
        let Some(stream) = conn.as_mut() else { return };
        let mut joined = lock(&self.joined);
        let mut out = String::new();
        for channel in wanted.difference(&joined) {
            out += &format!("JOIN #{channel}\r\n");
        }
        for channel in joined.difference(&wanted) {
            out += &format!("PART #{channel}\r\n");
        }
        if !out.is_empty() && stream.write_all(out.as_bytes()).is_ok() {
            *joined = wanted;
        }
    }

    /// Reads the chat until the plugin is disabled, reconnecting after failures.
    pub(crate) fn run_chat(&self) {
        let mut delay = 5;
        while !self.stopped() {
            if let Err(e) = self.session(&mut delay)
                && !self.stopped()
            {
                soulshale_plugin::warn!("Twitch chat: {e}; reconnecting in {delay} s");
            }
            self.pause(delay);
            delay = (delay * 2).min(60);
        }
    }

    fn session(&self, delay: &mut u64) -> io::Result<()> {
        let addr = ("irc.chat.twitch.tv", 6667)
            .to_socket_addrs()?
            .next()
            .ok_or_else(|| io::Error::other("irc.chat.twitch.tv has no address"))?;
        let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(5))?;
        // Twitch pings every 5 minutes: longer silence means a dead connection.
        stream.set_read_timeout(Some(Duration::from_secs(400)))?;
        // An anonymous, read-only login.
        let nick = format!("justinfan{}", 10_000 + std::process::id() % 80_000);
        // Commands: subs, raids and other events (USERNOTICE).
        write!(
            stream,
            "CAP REQ :twitch.tv/tags twitch.tv/commands\r\nNICK {nick}\r\n"
        )?;
        let mut reader = BufReader::new(stream.try_clone()?);
        {
            // Under the lock `disable` takes, so it either sees the stream or stops us here.
            let mut conn = lock(&self.conn);
            if self.stopped() {
                return Ok(());
            }
            *conn = Some(stream);
            lock(&self.joined).clear();
        }
        self.sync();
        let mut bytes = Vec::new();
        loop {
            bytes.clear();
            if reader.read_until(b'\n', &mut bytes)? == 0 {
                return Err(io::Error::other("Twitch closed the connection"));
            }
            let line = String::from_utf8_lossy(&bytes);
            let line = line.trim_end();
            if let Some(rest) = line.strip_prefix("PING") {
                if let Some(stream) = lock(&self.conn).as_mut() {
                    stream.write_all(format!("PONG{rest}\r\n").as_bytes())?;
                }
            } else if let Some(m) = irc::parse(line) {
                self.show(&m);
            } else if line.contains(" 001 ") {
                *delay = 5;
            } else if let Some((_, channel)) = line.split_once(" JOIN #") {
                soulshale_plugin::info!("reading the chat of twitch.tv/{channel}");
            } else if line.ends_with(" RECONNECT") {
                return Err(io::Error::other("Twitch asked to reconnect"));
            }
        }
    }

    /// Sends a Twitch message to the players watching its channel: to chat, or to the HUD of
    /// players in panel mode who loaded the pack.
    fn show(&self, m: &irc::Message) {
        let s = &self.settings;
        if s.hide.contains(&m.login) || (s.hide_commands && m.text.starts_with('!')) {
            return;
        }
        {
            let mut recent = lock(&self.recent);
            let recent = recent.entry(m.channel.clone()).or_default();
            recent.push_back(m.clone());
            if recent.len() > RECENT {
                recent.pop_front();
            }
        }
        let hud = self.hud();
        let badges = Arc::clone(&lock(&self.badges));
        let linking = lock(&self.linking).clone();
        let own = m.channel == s.default_channel;
        let event = event_text(s.messages, &m.event);
        // Up to four looks: with badge glyphs or symbols, mentioning the reader or not.
        let mut lines: HashMap<(bool, bool), Text> = HashMap::new();
        for (player, key, pref) in self.viewers() {
            // Players confirming a link code get no chat, so the code stays on screen.
            if !self.watches(&pref, &m.channel) || linking.contains(&key) {
                continue;
            }
            let uuid = player.uuid();
            let glyphs = hud.is_some_and(|hud| hud.has_pack(uuid));
            let mention = self.mentions(&key, m);
            if mention && let Ok(at) = player.position() {
                let source = soulshale_plugin::abi::players::sound_source::PLAYER;
                let sound = "minecraft:block.note_block.pling";
                let _ = player.sound(sound, source, at.pos, 0.6, 1.6);
            }
            if pref.mode == Mode::Panel && hud.is_some_and(|hud| hud.has_panel()) {
                self.show_panel(uuid, &key);
                // Without the pack the HUD shows nothing, so they get chat.
                if glyphs {
                    continue;
                }
            }
            let line = lines.entry((glyphs, mention)).or_insert_with(|| {
                let mut head = vec![irc::TAG.to_owned()];
                head.extend(badges.parts(&m.badges, own, glyphs, s.messages));
                Text::json(irc::chat_line(
                    m,
                    &head,
                    &event,
                    &s.prefix,
                    s.messages.reply,
                    mention,
                ))
            });
            let _ = player.send(line.clone());
        }
    }

    /// Whether a message names the player: by its linked Twitch name, or else its Minecraft
    /// name.
    fn mentions(&self, key: &str, m: &irc::Message) -> bool {
        let login = lock(&self.links).get(key).map(|link| link.login.clone());
        let me = login.as_deref().unwrap_or(key);
        me != m.login && irc::mentions(&m.text, me)
    }

    /// Puts the last messages of the player's channel on its HUD in panel mode, or clears it.
    pub(crate) fn show_panel(&self, player: Uuid, key: &str) {
        let Some(hud) = self.hud() else {
            return;
        };
        if !hud.has_panel() {
            return;
        }
        let s = &self.settings;
        let pref = self.pref(key);
        if pref.mode != Mode::Panel {
            return hud.clear_panel(player);
        }
        let channel = self.channel(&pref);
        let recent: Vec<irc::Message> = lock(&self.recent)
            .get(channel)
            .map(|recent| recent.iter().cloned().collect())
            .unwrap_or_default();
        let badges = Arc::clone(&lock(&self.badges));
        let own = channel == s.default_channel;
        let lines: Vec<String> = recent
            .iter()
            .map(|m| {
                // An empty first part: the rest of a JSON text array takes the first one's
                // style, and a badge's font would turn the line into boxes.
                let mut head = vec![json("")];
                head.extend(badges.parts(&m.badges, own, true, s.messages));
                let event = event_text(s.messages, &m.event);
                let mention = self.mentions(key, m);
                irc::chat_line(m, &head, &event, &s.prefix, s.messages.reply, mention)
            })
            .collect();
        hud.set_panel(player, &lines);
    }

    /// `!text` from a linked player: queued for Twitch chat instead of the game.
    pub(crate) fn to_twitch(&self, player: Uuid, name: &str, text: &str) -> bool {
        // Without the app keys nothing would send it: it stays game chat.
        if !self.settings.can_link() {
            return false;
        }
        let Some(text) = text.strip_prefix(self.settings.prefix.as_str()) else {
            return false;
        };
        let text = text.trim();
        let key = name.to_lowercase();
        if text.is_empty() || !lock(&self.links).contains_key(&key) {
            return false;
        }
        let channel = self.channel(&self.pref(&key)).to_owned();
        self.queue(Job::Send {
            player,
            key,
            channel,
            text: text.to_owned(),
        });
        true
    }

    /// Game chat while someone hides it (Twitch only): the plugin sends it to everyone else.
    pub(crate) fn game_chat(&self, sender: Uuid, name: &str, text: &str) -> bool {
        let viewers = self.viewers();
        if !viewers.iter().any(|(_, _, pref)| pref.mode == Mode::Twitch) {
            return false;
        }
        let line = Text::json(format!(
            r#"{{"translate":"chat.type.text","with":[{},{}]}}"#,
            json(name),
            json(text)
        ));
        for (player, _, pref) in viewers {
            // The sender sees what it wrote whatever its mode.
            if pref.mode != Mode::Twitch || same(player.uuid(), sender) {
                let _ = player.send(line.clone());
            }
        }
        // The server logs chat it sends itself; this one it doesn't.
        soulshale_plugin::info!("<{name}> {text}");
        true
    }
}

/// A chat event in words, empty for plain chat.
fn event_text(m: &Messages, event: &Event) -> String {
    let n = |template: &str, n: u64| fill(template, &[("n", &n.to_string())]);
    match event {
        Event::None => String::new(),
        Event::Reward => m.reward.to_owned(),
        Event::Bits(bits) => n(m.bits, *bits),
        Event::Sub(months) if *months > 1 => n(m.resub, *months),
        Event::Sub(_) => m.sub.to_owned(),
        Event::Gift(name) => fill(m.gift, &[("name", name)]),
        Event::Gifts(count) => n(m.gifts, *count),
        Event::Raid(viewers) => n(m.raid, *viewers),
        Event::Announcement => m.announcement.to_owned(),
        Event::Streak(streams) => n(m.streak, *streams),
    }
}
