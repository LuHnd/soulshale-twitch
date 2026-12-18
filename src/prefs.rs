//! What each player chose with `/tw`, and `players.txt` that keeps it: `name mode channel` per
//! line, `-` for the default channel.

use std::collections::{BTreeSet, HashMap};

use soulshale_plugin::prelude::*;

use crate::messages::fill;
use crate::{Shared, lock, same, write_file};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Game chat and Twitch chat.
    Both,
    /// Game chat, and Twitch chat in the HUD of `soulshale-hud`.
    Panel,
    /// Twitch chat only: other players' chat is hidden.
    Twitch,
    /// Game chat only; the channel stays chosen.
    Game,
    Off,
}

impl Mode {
    pub const ALL: [Mode; 5] = [Mode::Both, Mode::Panel, Mode::Twitch, Mode::Game, Mode::Off];

    pub fn word(self) -> &'static str {
        match self {
            Mode::Both => "both",
            Mode::Panel => "panel",
            Mode::Twitch => "twitch",
            Mode::Game => "game",
            Mode::Off => "off",
        }
    }

    pub fn from_word(word: &str) -> Option<Mode> {
        match word {
            "both" | "on" => Some(Mode::Both),
            "panel" => Some(Mode::Panel),
            "twitch" => Some(Mode::Twitch),
            "game" => Some(Mode::Game),
            "off" => Some(Mode::Off),
            _ => None,
        }
    }

    pub fn shows_twitch(self) -> bool {
        matches!(self, Mode::Both | Mode::Panel | Mode::Twitch)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Pref {
    pub mode: Mode,
    /// `None`: the server's default channel.
    pub channel: Option<String>,
}

/// Twitch login names: 3 to 25 letters, digits and underscores.
pub fn valid_channel(name: &str) -> bool {
    (3..=25).contains(&name.len()) && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

pub fn parse(text: &str) -> HashMap<String, Pref> {
    text.lines()
        .filter_map(|line| {
            let mut words = line.split_whitespace();
            let name = words.next()?.to_owned();
            let mode = Mode::from_word(words.next()?)?;
            let channel = words.next().filter(|c| valid_channel(c)).map(str::to_owned);
            Some((name, Pref { mode, channel }))
        })
        .collect()
}

pub fn format(prefs: &HashMap<String, Pref>) -> String {
    let mut lines: Vec<String> = prefs
        .iter()
        .map(|(name, p)| {
            let channel = p.channel.as_deref().unwrap_or("-");
            format!("{name} {} {channel}\n", p.mode.word())
        })
        .collect();
    lines.sort();
    lines.concat()
}

impl Shared {
    /// A player's choice by lower-cased name.
    pub(crate) fn pref(&self, key: &str) -> Pref {
        lock(&self.prefs)
            .get(key)
            .cloned()
            .unwrap_or_else(|| self.new_pref())
    }

    /// The choice of a player who never used `/tw`.
    fn new_pref(&self) -> Pref {
        let mode = if self.settings.on_by_default {
            Mode::Both
        } else {
            Mode::Off
        };
        Pref {
            mode,
            channel: None,
        }
    }

    /// The channel a player watches; the default one when its pick is no longer allowed.
    pub(crate) fn channel<'a>(&'a self, pref: &'a Pref) -> &'a str {
        let s = &self.settings;
        match pref.channel.as_deref() {
            Some(c) if s.channels.is_empty() || s.channels.iter().any(|a| a == c) => c,
            _ => &s.default_channel,
        }
    }

    pub(crate) fn watches(&self, pref: &Pref, channel: &str) -> bool {
        pref.mode.shows_twitch() && self.channel(pref) == channel
    }

    /// Changes a player's choice, saves it and shows the menu again.
    pub(crate) fn update(&self, player: &Player, change: impl FnOnce(&mut Pref)) -> Result<()> {
        let key = player.name()?.to_lowercase();
        {
            let mut prefs = lock(&self.prefs);
            let mut pref = prefs.get(&key).cloned().unwrap_or_else(|| self.new_pref());
            change(&mut pref);
            prefs.insert(key.clone(), pref);
            // Written under the lock, so a later choice is never overwritten by an older one.
            if let Err(e) = write_file(&self.prefs_file, format(&prefs), false) {
                soulshale_plugin::warn!("could not save {}: {e}", self.prefs_file.display());
            }
        }
        self.sync();
        self.show_panel(player.uuid(), &key);
        self.menu(player)
    }

    /// `/tw <channel>`.
    pub(crate) fn watch(&self, player: &Player, channel: &str) -> Result<()> {
        let s = &self.settings;
        let m = s.messages;
        let channel = channel.trim_start_matches('#').to_lowercase();
        if !valid_channel(&channel) {
            return Err(Error::msg(m.not_a_channel));
        }
        if !s.channels.is_empty() && !s.channels.contains(&channel) {
            let list = s.channels.join(", ");
            return Err(Error::msg(fill(m.only_channels, &[("list", &list)])));
        }
        let me = player.uuid();
        let others: BTreeSet<String> = self
            .viewers()
            .iter()
            .filter(|(p, _, pref)| !same(p.uuid(), me) && pref.mode.shows_twitch())
            .map(|(_, _, pref)| self.channel(pref).to_owned())
            .collect();
        if !others.contains(&channel) && others.len() >= s.max_channels {
            let list = others.into_iter().collect::<Vec<_>>().join(", ");
            return Err(Error::msg(fill(m.too_many_channels, &[("list", &list)])));
        }
        self.update(player, |pref| {
            pref.channel = (channel != s.default_channel).then_some(channel);
            if !pref.mode.shows_twitch() {
                pref.mode = Mode::Both;
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_round_trip() {
        let prefs = parse("bob twitch xqc\nann off\nold on\nbad nonsense\nme both - write\n");
        assert_eq!(prefs.len(), 4);
        assert_eq!(prefs["old"].mode, Mode::Both);
        assert_eq!(prefs["bob"].channel.as_deref(), Some("xqc"));
        assert!(prefs["me"].channel.is_none());
        assert_eq!(
            format(&prefs),
            "ann off -\nbob twitch xqc\nme both -\nold both -\n"
        );
    }

    #[test]
    fn channel_names() {
        assert!(valid_channel("your_channel") && valid_channel("a_b_9"));
        assert!(!valid_channel("ab") && !valid_channel("x y") && !valid_channel("#xqc"));
    }
}
