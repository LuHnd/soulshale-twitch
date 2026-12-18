//! Clickable chat texts: the `/tw` menu, help and stream announcements, built as JSON text
//! components. Words from Twitch and players always go in as plain text through `json`.

use soulshale_plugin::prelude::*;

use crate::irc::json;
use crate::messages::fill;
use crate::prefs::Mode;
use crate::{Shared, lock};

pub fn part(text: &str, color: &str) -> String {
    format!(r#"{{"text":{},"color":"{color}"}}"#, json(text))
}

pub fn button(text: &str, color: &str, click: &str, hover: &str) -> String {
    format!(
        r#"{{"text":{},"color":"{color}","click_event":{click},"hover_event":{{"action":"show_text","value":{}}}}}"#,
        json(text),
        json(hover)
    )
}

pub fn run_command(command: &str) -> String {
    format!(r#"{{"action":"run_command","command":{}}}"#, json(command))
}

pub fn open_url(url: &str) -> String {
    format!(r#"{{"action":"open_url","url":{}}}"#, json(url))
}

pub fn line(parts: &[String]) -> Text {
    Text::json(format!(r#"{{"text":"","extra":[{}]}}"#, parts.join(",")))
}

/// One line in one color.
pub fn tell(player: Uuid, text: &str, color: &str) {
    let _ = Player::new(player).send(line(&[part(text, color)]));
}

impl Shared {
    fn mode_label(&self, mode: Mode) -> &'static str {
        let m = self.settings.messages;
        match mode {
            Mode::Both => m.mode_both,
            Mode::Panel => m.mode_panel,
            Mode::Twitch => m.mode_twitch,
            Mode::Game => m.mode_game,
            Mode::Off => m.mode_off,
        }
    }

    /// The `/tw` menu: channel, mode and the Twitch account, clickable.
    pub(crate) fn menu(&self, player: &Player) -> Result<()> {
        let s = &self.settings;
        let m = s.messages;
        let key = player.name()?.to_lowercase();
        let pref = self.pref(&key);
        let choice = |label: &str, current: bool, command: &str| {
            let label = format!("[{label}] ");
            if current {
                format!(r#"{{"text":{},"color":"green","bold":true}}"#, json(&label))
            } else {
                button(&label, "gray", &run_command(command), command)
            }
        };
        let mut parts = vec![
            format!(
                r#"{{"text":{},"color":"dark_purple","bold":true}}"#,
                json(m.title)
            ),
            button("  [?]", "gray", &run_command("/tw help"), "/tw help"),
            part(&format!("\n{} ", m.channel), "gray"),
            part(self.channel(&pref), "white"),
            button(
                &format!("  {}", m.change),
                "aqua",
                r#"{"action":"suggest_command","command":"/tw "}"#,
                m.channel_usage,
            ),
            part(&format!("\n{} ", m.show), "gray"),
        ];
        // The panel needs `soulshale-hud`.
        let modes = Mode::ALL
            .into_iter()
            .filter(|&mode| mode != Mode::Panel || self.hud().is_some());
        for mode in modes {
            let command = format!("/tw mode {}", mode.word());
            parts.push(choice(self.mode_label(mode), mode == pref.mode, &command));
        }
        if s.can_link() {
            parts.push(part("\nTwitch: ", "gray"));
            match lock(&self.links).get(&key) {
                Some(link) => {
                    parts.push(part(&link.login, "white"));
                    parts.push(button(
                        &format!("  {}", m.unlink),
                        "red",
                        &run_command("/tw unlink"),
                        "/tw unlink",
                    ));
                    let hint = fill(m.to_twitch, &[("prefix", &s.prefix)]);
                    parts.push(part(&format!("\n{hint}"), "gray"));
                }
                None => parts.push(button(
                    m.link,
                    "green",
                    &run_command("/tw link"),
                    m.link_hover,
                )),
            }
        }
        player.send(line(&parts))
    }

    /// `/tw help`: `command — what it does`, one per line.
    pub(crate) fn help(&self, player: &Player) -> Result<()> {
        let s = &self.settings;
        let m = s.messages;
        let mut rows = vec![
            m.help_menu.to_owned(),
            m.help_channel.to_owned(),
            m.help_on_off.to_owned(),
            m.help_mode.to_owned(),
        ];
        if s.can_link() {
            rows.push(m.help_link.to_owned());
            rows.push(fill(m.help_prefix, &[("prefix", &s.prefix)]));
        }
        let mut parts = Vec::new();
        for (i, row) in rows.iter().enumerate() {
            let (command, what) = row.split_once(" — ").unwrap_or((row, ""));
            let newline = if i == 0 { "" } else { "\n" };
            parts.push(part(&format!("{newline}{command}"), "white"));
            parts.push(part(&format!(" — {what}"), "gray"));
        }
        player.send(line(&parts))
    }

    /// `● your_channel is live: title`, with buttons to show the chat and open the stream (`cta`).
    pub(crate) fn live_line(&self, channel: &str, title: &str, cta: bool) -> Text {
        let m = self.settings.messages;
        let status = if title.is_empty() {
            m.is_live.to_owned()
        } else {
            fill(m.is_live_title, &[("title", title)])
        };
        let mut parts = vec![
            part("● ", "red"),
            part(channel, "white"),
            part(&format!(" {status}"), "gray"),
        ];
        if cta {
            let watch = format!("/tw {channel}");
            parts.push(part("\n", "gray"));
            parts.push(button(m.show_chat, "green", &run_command(&watch), &watch));
            parts.push(part("  ", "gray"));
            parts.push(button(
                m.open_stream,
                "aqua",
                &open_url(&format!("https://www.twitch.tv/{channel}")),
                &format!("twitch.tv/{channel}"),
            ));
        }
        line(&parts)
    }

    /// The code to confirm on twitch.tv/activate, with buttons to open the page and cancel.
    pub(crate) fn code_line(&self, code: &str, url: &str) -> Text {
        let m = self.settings.messages;
        let (before, after) = m
            .confirm_code
            .split_once("{code}")
            .unwrap_or((m.confirm_code, ""));
        line(&[
            part(before, "gray"),
            part(code, "white"),
            part(&format!("{after}  "), "gray"),
            button(m.open, "aqua", &open_url(url), url),
            button(
                &format!("  {}", m.cancel),
                "red",
                &run_command("/tw unlink"),
                "/tw unlink",
            ),
            part(&format!("\n{}", m.code_note), "dark_gray"),
        ])
    }
}
