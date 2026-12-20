//! Twitch chat badges: their titles, and a font with a glyph for each that goes into the
//! resource pack of `soulshale-ui`. Players who load the pack see the badge images; the others
//! see symbols for the roles and `•` for the rest.

use std::collections::HashMap;
use std::sync::Arc;

use crate::api::{Api, Badge};
use crate::hud::{DISABLED, NO_PACK, OK, UNCHANGED, status_name};
use crate::irc::json;
use crate::messages::Messages;
use crate::{Shared, lock, write_file};

/// The font the glyphs live in: `{"text":"\u{E000}","font":"soulshale-twitch:badges"}`.
const FONT: &str = "soulshale-twitch:badges";

/// Badges that matter in chat, shown as symbols to players without the pack: set, symbol,
/// color. Their titles are `Messages::roles`, in this order.
const ROLES: [(&str, &str, &str); 6] = [
    ("broadcaster", "●", "red"),
    ("lead_moderator", "⚔", "green"),
    ("moderator", "⚔", "green"),
    ("vip", "◆", "#E005B9"),
    ("founder", "★", "#A970FF"),
    ("subscriber", "★", "#A970FF"),
];

const PNG_START: &[u8] = b"\x89PNG\r\n\x1a\n";
const PNG_END: &[u8] = b"IEND\xae\x42\x60\x82";

/// What is known about badges: titles, and glyphs once the pack is built.
#[derive(Debug, Default)]
pub struct Badges {
    /// `set/version` of global badges, `#set/version` of the default channel's.
    titles: HashMap<String, String>,
    glyphs: HashMap<String, char>,
}

impl Badges {
    pub fn new(global: &[Badge], channel: &[Badge]) -> Badges {
        let mut titles = HashMap::new();
        for b in global {
            titles.insert(b.key.clone(), b.title.clone());
        }
        for b in channel {
            titles.insert(format!("#{}", b.key), b.title.clone());
        }
        Badges {
            titles,
            ..Badges::default()
        }
    }

    /// The key a chatter's `set/version` badge is known by: the default channel's own first,
    /// then the global one, then any version of the global set.
    fn find<'a, T>(&self, map: &'a HashMap<String, T>, badge: &str, own: bool) -> Option<&'a T> {
        let own_key = format!("#{badge}");
        let set = badge.split('/').next().unwrap_or(badge);
        own.then(|| map.get(&own_key))
            .flatten()
            .or_else(|| map.get(badge))
            .or_else(|| {
                let prefix = format!("{set}/");
                map.iter()
                    .filter(|(k, _)| k.starts_with(&prefix))
                    .min_by_key(|(k, _)| k.len())
                    .map(|(_, v)| v)
            })
    }

    /// JSON parts for a chatter's badges (`set/version`), as glyphs or as symbols. `own`: the
    /// message is from the default channel, whose badges the pack has.
    pub fn parts(&self, badges: &[String], own: bool, glyphs: bool, m: &Messages) -> Vec<String> {
        let mut out = Vec::new();
        for badge in badges {
            let set = badge.split('/').next().unwrap_or(badge);
            let role = ROLES.iter().position(|r| r.0 == set);
            let title = match role {
                Some(i) => m.roles[i].to_owned(),
                None => self
                    .find(&self.titles, badge, own)
                    .cloned()
                    .unwrap_or_else(|| set.to_owned()),
            };
            let hover = format!(
                r#""hover_event":{{"action":"show_text","value":{}}}"#,
                json(&title)
            );
            let glyph = glyphs
                .then(|| self.find(&self.glyphs, badge, own))
                .flatten();
            out.push(match (glyph, role.map(|i| ROLES[i])) {
                (Some(c), _) => format!(
                    r#"{{"text":{},"font":"{FONT}","color":"white",{hover}}}"#,
                    json(&c.to_string())
                ),
                // One star for founders, who are subscribers too.
                (None, Some(_))
                    if set == "subscriber" && badges.iter().any(|b| b.starts_with("founder/")) =>
                {
                    continue;
                }
                (None, Some((_, mark, color))) => {
                    format!(r#"{{"text":"{mark}","color":"{color}",{hover}}}"#)
                }
                (None, None) => format!(r#"{{"text":"•","color":"gray",{hover}}}"#),
            });
        }
        if !out.is_empty() {
            out.push(r#"{"text":" "}"#.to_owned());
        }
        out
    }

    /// Badges in the pack.
    pub fn len(&self) -> usize {
        self.glyphs.len()
    }

    /// The pack files of the badge font, from badge images (`key -> PNG`), one glyph each.
    pub fn build(&mut self, images: &[(String, Vec<u8>)]) -> Vec<(String, Vec<u8>)> {
        let mut files = Vec::new();
        let mut providers = Vec::new();
        self.glyphs.clear();
        // One file that isn't a whole PNG (Twitch serves a Photoshop file for one badge) and
        // the client drops the whole font.
        let pngs = images.iter().filter(|(_, png)| is_png(png));
        for (i, (key, png)) in pngs.enumerate() {
            let Some(c) = u32::try_from(i)
                .ok()
                .and_then(|i| char::from_u32(0xE000 + i))
                .filter(|c| *c <= '\u{F8FF}')
            else {
                break;
            };
            self.glyphs.insert(key.clone(), c);
            providers.push(format!(
                r#"{{"type":"bitmap","file":"soulshale-twitch:badge/{i}.png","ascent":7,"height":8,"chars":[{}]}}"#,
                json(&c.to_string())
            ));
            files.push((
                format!("assets/soulshale-twitch/textures/badge/{i}.png"),
                png.clone(),
            ));
        }
        files.push((
            "assets/soulshale-twitch/font/badges.json".to_owned(),
            format!(r#"{{"providers":[{}]}}"#, providers.join(",")).into_bytes(),
        ));
        files
    }
}

fn is_png(data: &[u8]) -> bool {
    data.starts_with(PNG_START) && data.ends_with(PNG_END)
}

impl Shared {
    /// Fetches badge titles and, with `soulshale-ui`, puts the badge font in its pack.
    pub(crate) fn run_badges(&self) {
        let s = &self.settings;
        let mut api = Api::new(&s.client_id, &s.client_secret);
        let global = loop {
            match api.badges(None) {
                Ok(global) => break global,
                Err(e) => soulshale_plugin::warn!("Twitch badges: {e}"),
            }
            self.pause(60);
            if self.stopped() {
                return;
            }
        };
        let channel = api
            .user_id(&s.default_channel)
            .and_then(|id| api.badges(Some(&id)))
            .unwrap_or_else(|e| {
                soulshale_plugin::warn!("badges of {}: {e}", s.default_channel);
                Vec::new()
            });
        *lock(&self.badges) = Arc::new(Badges::new(&global, &channel));
        let Some(hud) = self.hud() else {
            return;
        };
        let images = self.badge_images(&api, &global, &channel);
        if self.stopped() {
            return;
        }
        let mut badges = Badges::new(&global, &channel);
        let files = badges.build(&images);
        match hud.put_files(&files) {
            OK | UNCHANGED => {}
            code @ (NO_PACK | DISABLED) => {
                soulshale_plugin::debug!("badges: {}", status_name(code));
                return;
            }
            code => {
                soulshale_plugin::warn!(
                    "badges were not added to the resource pack: {}",
                    status_name(code)
                );
                return;
            }
        }
        soulshale_plugin::info!("{} badges in the resource pack", badges.len());
        *lock(&self.badges) = Arc::new(badges);
    }

    /// Badge images by key, kept in `badges/` between restarts: only new ones are downloaded.
    fn badge_images(
        &self,
        api: &Api,
        global: &[Badge],
        channel: &[Badge],
    ) -> Vec<(String, Vec<u8>)> {
        let cache = self.dir.join("badges");
        let _ = std::fs::create_dir_all(&cache);
        let all = channel
            .iter()
            .map(|b| (format!("#{}", b.key), b))
            .chain(global.iter().map(|b| (b.key.clone(), b)));
        let mut images = Vec::new();
        for (key, badge) in all {
            if self.stopped() {
                break;
            }
            // The image's id in its URL: `.../badges/v1/<id>/1`.
            let id: String = badge
                .image
                .rsplit('/')
                .nth(1)
                .unwrap_or_default()
                .chars()
                .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
                .collect();
            if id.is_empty() {
                continue;
            }
            let file = cache.join(format!("{id}.png"));
            let png = match std::fs::read(&file) {
                Ok(png) if is_png(&png) => Ok(png),
                _ => api.download(&badge.image).inspect(|png| {
                    let _ = write_file(&file, png, false);
                }),
            };
            match png {
                Ok(png) => images.push((key, png)),
                Err(e) => soulshale_plugin::warn!("badge {key}: {e}"),
            }
        }
        images
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn badge(key: &str, title: &str) -> Badge {
        Badge {
            key: key.into(),
            title: title.into(),
            image: String::new(),
        }
    }

    fn texts(parts: Vec<String>) -> Vec<String> {
        parts
            .iter()
            .map(|p| {
                serde_json::from_str::<serde_json::Value>(p).unwrap()["text"]
                    .as_str()
                    .unwrap()
                    .to_owned()
            })
            .collect()
    }

    #[test]
    fn badge_parts() {
        let m = &crate::messages::EN;
        let mut b = Badges::new(
            &[
                badge("subscriber/0", "Subscriber"),
                badge("ugly-sweater/1", "Ugly Sweater"),
            ],
            &[badge("subscriber/12", "1-Year Subscriber")],
        );
        let chatter = [
            "subscriber/12".to_owned(),
            "ugly-sweater/1".to_owned(),
            "new/1".to_owned(),
        ];
        assert_eq!(
            texts(b.parts(&chatter, true, false, m)),
            ["★", "•", "•", " "]
        );
        assert!(b.parts(&[], true, true, m).is_empty());

        let files = b.build(&[
            ("#subscriber/12".into(), [PNG_START, b"1", PNG_END].concat()),
            ("bad/1".into(), b"8BPS".to_vec()),
            ("cut/1".into(), [PNG_START, b"3"].concat()),
            ("subscriber/0".into(), [PNG_START, b"2", PNG_END].concat()),
        ]);
        assert_eq!(b.len(), 2);
        // The channel's own badge, then the global one for other channels.
        assert_eq!(
            texts(b.parts(&chatter[..1], true, true, m)),
            ["\u{E000}", " "]
        );
        assert_eq!(
            texts(b.parts(&chatter[..1], false, true, m)),
            ["\u{E001}", " "]
        );
        let paths: Vec<&str> = files.iter().map(|(p, _)| p.as_str()).collect();
        assert_eq!(
            paths,
            [
                "assets/soulshale-twitch/textures/badge/0.png",
                "assets/soulshale-twitch/textures/badge/1.png",
                "assets/soulshale-twitch/font/badges.json"
            ]
        );
        let font = std::str::from_utf8(&files[2].1).unwrap();
        assert!(font.contains("\"file\":\"soulshale-twitch:badge/0.png\""));
    }
}
