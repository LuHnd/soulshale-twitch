//! Twitch chat over IRC: its message lines and how they look in Minecraft chat.

#[derive(Clone, Debug, PartialEq)]
pub struct Message {
    /// Lower-case channel name, without `#`.
    pub channel: String,
    /// Lower-case account name.
    pub login: String,
    pub name: String,
    /// `#RRGGBB`, or empty for chatters who never picked one.
    pub color: String,
    /// Badges as `set/version`: `broadcaster/1`, `subscriber/12`...
    pub badges: Vec<String>,
    /// What the chatter wrote; empty for events without a message, like a raid.
    pub text: String,
    pub event: Event,
}

/// What else than a plain chat message a line is.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    None,
    /// A message sent with a channel points reward.
    Reward,
    Bits(u64),
    /// A new subscription (months 0 or 1) or a resubscription.
    Sub(u64),
    /// A subscription gifted to someone.
    Gift(String),
    /// Several gifted subscriptions at once.
    Gifts(u64),
    /// A raid with this many viewers.
    Raid(u64),
    Announcement,
    /// Streams watched in a row.
    Streak(u64),
}

/// A chat message (`PRIVMSG`) or a chat event (`USERNOTICE`); any other line is `None`.
pub fn parse(line: &str) -> Option<Message> {
    let (tags, rest) = match line.strip_prefix('@') {
        Some(rest) => rest.split_once(' ')?,
        None => ("", line),
    };
    let (prefix, rest) = rest.strip_prefix(':')?.split_once(' ')?;
    let (command, rest) = rest.split_once(' ')?;
    let (channel, text) = rest.split_once(" :").unwrap_or((rest, ""));
    let channel = channel.strip_prefix('#')?;
    let tag = |key: &str| {
        tags.split(';')
            .find_map(|t| t.strip_prefix(key)?.strip_prefix('='))
            .unwrap_or("")
    };
    let number = |key: &str| tag(key).parse().unwrap_or(0);
    let event = match (command, tag("msg-id")) {
        ("PRIVMSG", "highlighted-message") => Event::Reward,
        ("PRIVMSG", _) if !tag("custom-reward-id").is_empty() => Event::Reward,
        ("PRIVMSG", _) if !tag("bits").is_empty() => Event::Bits(number("bits")),
        ("PRIVMSG", _) => Event::None,
        ("USERNOTICE", "sub" | "resub") => Event::Sub(number("msg-param-cumulative-months")),
        // Gifts of a mass gift, which has its own line.
        ("USERNOTICE", "subgift") if tag("msg-param-community-gift-id").is_empty() => {
            Event::Gift(clean(&unescape(tag("msg-param-recipient-display-name"))))
        }
        ("USERNOTICE", "submysterygift") => Event::Gifts(number("msg-param-mass-gift-count")),
        ("USERNOTICE", "raid") => Event::Raid(number("msg-param-viewerCount")),
        ("USERNOTICE", "announcement") => Event::Announcement,
        ("USERNOTICE", "viewermilestone") if tag("msg-param-category") == "watch-streak" => {
            Event::Streak(number("msg-param-value"))
        }
        _ => return None,
    };
    // Events come from the server: the chatter is in the tags.
    let login = match tag("login") {
        "" => prefix.split('!').next()?,
        login => login,
    }
    .to_owned();
    let name = match clean(&unescape(tag("display-name"))) {
        name if name.is_empty() => login.clone(),
        name => name,
    };
    // `/me` messages.
    let text = text
        .strip_prefix("\u{1}ACTION ")
        .map_or(text, |t| t.trim_end_matches('\u{1}'));
    Some(Message {
        channel: channel.to_lowercase(),
        login,
        name,
        color: tag("color").to_owned(),
        badges: tag("badges")
            .split(',')
            .filter(|b| !b.is_empty())
            .map(str::to_owned)
            .collect(),
        text: clean(text),
        event,
    })
}

/// A tag value without IRCv3 escapes.
fn unescape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('s') => out.push(' '),
            Some(':') => out.push(';'),
            Some(c) => out.push(c),
            None => {}
        }
    }
    out
}

/// Without the invisible characters Minecraft draws as boxes: control and format characters,
/// and the tag character Twitch appends to repeated messages.
fn clean(s: &str) -> String {
    s.chars()
        .filter(|&c| {
            !c.is_control()
                && !matches!(c, '\u{200B}'..='\u{200F}' | '\u{2060}'..='\u{206F}' | '\u{FEFF}' | '\u{E0000}'..='\u{E007F}')
        })
        .collect::<String>()
        .trim()
        .to_owned()
}

fn hover(text: &str) -> String {
    format!(
        r#""hover_event":{{"action":"show_text","value":{}}}"#,
        json(text)
    )
}

/// The JSON text component of a chat line: `head name event: text`, with `head` the JSON parts
/// before the name (the `[TW]` tag, badges) and the event in words, empty for plain chat.
/// Clicking the name starts a reply
/// with `prefix` (what sends chat to Twitch); links open on click. Chatters' words stay plain
/// text. A `mention` of the reader shows in yellow.
pub fn chat_line(
    m: &Message,
    head: &[String],
    event: &str,
    prefix: &str,
    reply_hover: &str,
    mention: bool,
) -> String {
    let hex = m.color.len() == 7
        && m.color.starts_with('#')
        && m.color[1..].chars().all(|c| c.is_ascii_hexdigit());
    let color = if hex {
        m.color.as_str()
    } else {
        "light_purple"
    };
    let mut parts = head.to_vec();
    let answer = format!("{prefix}@{} ", m.name);
    parts.push(format!(
        r#"{{"text":{},"color":"{color}","click_event":{{"action":"suggest_command","command":{}}},{}}}"#,
        json(&m.name),
        json(&answer),
        hover(reply_hover),
    ));
    if !event.is_empty() {
        parts.push(format!(
            r#"{{"text":{},"color":"gold"}}"#,
            json(&format!(" {event}"))
        ));
    }
    if !m.text.is_empty() {
        parts.push(r#"{"text":": ","color":"white"}"#.to_owned());
    }
    let text_color = if mention { "yellow" } else { "white" };
    for word in m.text.split_inclusive(' ') {
        let url = word.trim_end();
        if url.starts_with("https://") || url.starts_with("http://") {
            parts.push(format!(
                r#"{{"text":{},"color":"aqua","underlined":true,"click_event":{{"action":"open_url","url":{}}},{}}}"#,
                json(word),
                json(url),
                hover(url),
            ));
        } else if let Some(name) = at_name(word) {
            // Bold like on Twitch; a click replies to that chatter.
            parts.push(format!(
                r#"{{"text":{},"color":"{text_color}","bold":true,"click_event":{{"action":"suggest_command","command":{}}},{}}}"#,
                json(name),
                json(&format!("{prefix}{name} ")),
                hover(reply_hover),
            ));
            parts.push(format!(
                r#"{{"text":{},"color":"{text_color}"}}"#,
                json(&word[name.len()..])
            ));
        } else {
            parts.push(format!(
                r#"{{"text":{},"color":"{text_color}"}}"#,
                json(word)
            ));
        }
    }
    format!(r#"{{"text":"","extra":[{}]}}"#, parts.join(","))
}

/// The `@name` a word starts with, without what follows it (`@bob,` gives `@bob`).
fn at_name(word: &str) -> Option<&str> {
    let name = word
        .strip_prefix('@')?
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .next()?;
    (!name.is_empty()).then(|| &word[..=name.len()])
}

/// Whether `text` names `login` as a word, with or without `@`.
pub fn mentions(text: &str, login: &str) -> bool {
    text.split(|c: char| !c.is_alphanumeric() && c != '_')
        .any(|word| word.eq_ignore_ascii_case(login))
}

/// What starts a Twitch line in game chat.
pub const TAG: &str = r#"{"text":"[TW] ","color":"dark_purple"}"#;

/// A JSON string literal.
pub fn json(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if c < ' ' => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_messages() {
        let line = "@badge-info=;badges=;color=#73665E;display-name=Vanpuldo;mod=0 :vanpuldo!vanpuldo@vanpuldo.tmi.twitch.tv PRIVMSG #xqc :hello there";
        assert_eq!(
            parse(line),
            Some(Message {
                channel: "xqc".into(),
                login: "vanpuldo".into(),
                name: "Vanpuldo".into(),
                color: "#73665E".into(),
                badges: Vec::new(),
                text: "hello there".into(),
                event: Event::None,
            })
        );
        let me = parse(":bob!bob@bob.tmi.twitch.tv PRIVMSG #xqc :\u{1}ACTION waves\u{1}").unwrap();
        assert_eq!(
            (me.name.as_str(), me.text.as_str(), me.color.as_str()),
            ("bob", "waves", "")
        );
        let badged =
            parse("@badges=broadcaster/1,subscriber/12;color= :a!a@a.tmi.twitch.tv PRIVMSG #a :hi")
                .unwrap();
        assert_eq!(badged.badges, ["broadcaster/1", "subscriber/12"]);
        assert_eq!(parse("PING :tmi.twitch.tv"), None);
        assert_eq!(parse(":tmi.twitch.tv 001 justinfan1 :Welcome, GLHF!"), None);
    }

    #[test]
    fn parses_events() {
        let event = |line: &str| parse(line).map(|m| (m.name, m.event, m.text));
        let at = ":tmi.twitch.tv USERNOTICE #a";
        assert_eq!(
            event(
                "@custom-reward-id=5c1;display-name=Ann :ann!ann@ann.tmi.twitch.tv PRIVMSG #a :трек"
            ),
            Some(("Ann".into(), Event::Reward, "трек".into()))
        );
        assert_eq!(
            event("@bits=100;display-name=B :b!b@b.tmi.twitch.tv PRIVMSG #a :Cheer100 gg"),
            Some(("B".into(), Event::Bits(100), "Cheer100 gg".into()))
        );
        assert_eq!(
            event(&format!(
                "@msg-id=resub;login=c;display-name=C;msg-param-cumulative-months=5 {at} :hi"
            )),
            Some(("C".into(), Event::Sub(5), "hi".into()))
        );
        assert_eq!(
            event(&format!(
                "@msg-id=raid;login=d;display-name=D\\sD;msg-param-viewerCount=42 {at}"
            )),
            Some(("D D".into(), Event::Raid(42), String::new()))
        );
        assert_eq!(
            event(&format!(
                "@msg-id=subgift;login=e;msg-param-recipient-display-name=F {at}"
            )),
            Some(("e".into(), Event::Gift("F".into()), String::new()))
        );
        // Part of a mass gift: the mass gift's line says it.
        assert_eq!(
            event(&format!(
                "@msg-id=subgift;login=e;msg-param-community-gift-id=1 {at}"
            )),
            None
        );
        assert_eq!(event(&format!("@msg-id=unknown;login=e {at}")), None);
        assert_eq!(unescape("a\\sb\\:c\\\\"), "a b;c\\");
    }

    #[test]
    fn drops_invisible_characters() {
        let m = parse(":a!a@a.tmi.twitch.tv PRIVMSG #xqc :@Biroman boo \u{E0000}").unwrap();
        assert_eq!(m.text, "@Biroman boo");
        assert_eq!(clean("a\u{200B}b\u{7}"), "ab");
    }

    #[test]
    fn finds_mentions() {
        assert!(mentions("@Vbvc привет", "vbvc"));
        assert!(mentions("vbvc, ты где", "vbvc"));
        assert!(!mentions("vbvc_2 привет", "vbvc") && !mentions("привет", "vbvc"));
    }

    #[test]
    fn escapes_chat_text() {
        let m = Message {
            channel: "x".into(),
            login: "x".into(),
            name: "X".into(),
            color: "red\"}".into(),
            badges: Vec::new(),
            text: "<red>\"hi\" \\ @Bob, https://x.y/a".into(),
            event: Event::None,
        };
        let badges = [
            TAG.to_owned(),
            r#"{"text":"⚔"}"#.to_owned(),
            r#"{"text":"★"}"#.to_owned(),
        ];
        let line = chat_line(&m, &badges, "", "!", "Reply", false);
        let parsed: serde_json::Value = serde_json::from_str(&line).unwrap();
        let extra = parsed["extra"].as_array().unwrap();
        let texts: Vec<&str> = extra.iter().map(|p| p["text"].as_str().unwrap()).collect();
        assert_eq!(
            texts,
            [
                "[TW] ",
                "⚔",
                "★",
                "X",
                ": ",
                "<red>\"hi\" ",
                "\\ ",
                "@Bob",
                ", ",
                "https://x.y/a"
            ]
        );
        assert_eq!(extra[7]["bold"], true);
        assert_eq!(extra[7]["click_event"]["command"], "!@Bob ");
        assert_eq!(extra[3]["color"], "light_purple");
        assert_eq!(extra[3]["click_event"]["command"], "!@X ");
        assert_eq!(extra[9]["click_event"]["url"], "https://x.y/a");
        assert_eq!(json("a\u{7}"), r#""a\u0007""#);
    }
}
