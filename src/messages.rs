//! What players read, per `language` of `config.toml`. `{name}` placeholders are filled by
//! `fill`; colors and buttons are added where the texts are used.

#[derive(Debug)]
pub struct Messages {
    // The `/tw` menu.
    pub title: &'static str,
    pub channel: &'static str,
    pub change: &'static str,
    pub channel_usage: &'static str,
    pub show: &'static str,
    pub mode_both: &'static str,
    pub mode_twitch: &'static str,
    pub mode_game: &'static str,
    pub mode_off: &'static str,
    pub mode_panel: &'static str,
    pub no_panel: &'static str,
    pub link: &'static str,
    pub link_hover: &'static str,
    pub unlink: &'static str,
    /// `{prefix}`.
    pub to_twitch: &'static str,

    // `/tw help`: one line per command.
    pub help_menu: &'static str,
    pub help_channel: &'static str,
    pub help_on_off: &'static str,
    pub help_mode: &'static str,
    pub help_link: &'static str,
    pub help_prefix: &'static str,

    // Errors of `/tw`.
    pub not_a_channel: &'static str,
    /// `{list}`.
    pub only_channels: &'static str,
    /// `{list}`.
    pub too_many_channels: &'static str,

    // Stream announcements.
    pub is_live: &'static str,
    /// `{title}`.
    pub is_live_title: &'static str,
    pub show_chat: &'static str,
    pub open_stream: &'static str,
    /// `{channel}`.
    pub ended: &'static str,

    // Linking an account and writing to Twitch.
    pub not_set_up: &'static str,
    /// `{code}`.
    pub confirm_code: &'static str,
    pub open: &'static str,
    pub cancel: &'static str,
    pub code_note: &'static str,
    /// `{login}`, `{prefix}`.
    pub linked: &'static str,
    pub link_cancelled: &'static str,
    pub code_expired: &'static str,
    pub link_lost: &'static str,
    pub unreachable: &'static str,
    /// `{reason}`.
    pub not_sent: &'static str,
    /// `{channel}`, `{text}`.
    pub sent_to: &'static str,

    // Chat lines.
    pub reply: &'static str,

    /// Chat events, after the chatter's name.
    pub reward: &'static str,
    /// `{n}`
    pub bits: &'static str,
    pub sub: &'static str,
    /// `{n}` months
    pub resub: &'static str,
    /// `{name}`
    pub gift: &'static str,
    /// `{n}`
    pub gifts: &'static str,
    /// `{n}` viewers
    pub raid: &'static str,
    pub announcement: &'static str,
    /// `{n}` streams
    pub streak: &'static str,
    /// Titles of the badges shown as symbols: streamer, lead moderator, moderator, VIP,
    /// founder, subscriber.
    pub roles: [&'static str; 6],
}

pub const EN: Messages = Messages {
    title: "Twitch chat",
    channel: "Channel:",
    change: "[change]",
    channel_usage: "/tw <channel>",
    show: "Show:",
    mode_both: "game + Twitch",
    mode_twitch: "Twitch only",
    mode_game: "game only",
    mode_off: "off",
    mode_panel: "panel",
    no_panel: "No panel here: soulshale-ui 0.6.0 or newer is needed.",
    link: "[link Twitch]",
    link_hover: "to write to Twitch chat",
    unlink: "[unlink]",
    to_twitch: "To Twitch: {prefix}text",

    help_menu: "/tw — menu",
    help_channel: "/tw <channel> — watch another channel",
    help_on_off: "/tw on, /tw off — Twitch chat on or off",
    help_mode: "/tw mode both|panel|twitch|game|off — both chats, Twitch in the corner of the screen, Twitch only, game only, nothing",
    help_link: "/tw link, /tw unlink — link your Twitch to write to its chat",
    help_prefix: "{prefix}text in chat — send to Twitch chat",

    not_a_channel: "That's not a Twitch channel name.",
    only_channels: "This server shows only: {list}",
    too_many_channels: "The server can't read more channels. Pick one of these: {list}",

    is_live: "is live",
    is_live_title: "is live: {title}",
    show_chat: "[show chat]",
    open_stream: "[open stream]",
    ended: "{channel} ended the stream.",

    not_set_up: "Writing to Twitch isn't set up on this server.",
    confirm_code: "To write to Twitch, confirm the code {code} on twitch.tv/activate",
    open: "[open]",
    cancel: "[cancel]",
    code_note: "Twitch chat waits until you confirm. The server gets the right to send chat messages as you, nothing else; /tw unlink takes it back.",
    linked: "Twitch linked: {login}. To Twitch: {prefix}text",
    link_cancelled: "Linking cancelled.",
    code_expired: "The code expired. Try again: /tw link",
    link_lost: "Twitch no longer accepts the link. Link again: /tw link",
    unreachable: "Couldn't reach Twitch. Try again later.",
    not_sent: "Twitch didn't take the message: {reason}",
    sent_to: "[TW → {channel}] {text}",

    reply: "Reply",

    reward: "with channel points",
    bits: "cheered {n} bits",
    sub: "subscribed",
    resub: "subscribed for {n} months",
    gift: "gifted a sub to {name}",
    gifts: "is gifting {n} subs",
    raid: "is raiding with {n} viewers",
    announcement: "announces",
    streak: "watched {n} streams in a row",
    roles: [
        "Streamer",
        "Lead moderator",
        "Moderator",
        "VIP",
        "Founder",
        "Subscriber",
    ],
};

pub const RU: Messages = Messages {
    title: "Twitch-чат",
    channel: "Канал:",
    change: "[сменить]",
    channel_usage: "/tw <канал>",
    show: "Показывать:",
    mode_both: "игра + Twitch",
    mode_twitch: "только Twitch",
    mode_game: "только игра",
    mode_off: "выкл",
    mode_panel: "панель",
    no_panel: "Панели нет: нужна soulshale-ui 0.6.0 или новее.",
    link: "[привязать Twitch]",
    link_hover: "чтобы писать в чат Twitch",
    unlink: "[отвязать]",
    to_twitch: "В Twitch: {prefix}текст",

    help_menu: "/tw — меню",
    help_channel: "/tw <канал> — смотреть другой канал",
    help_on_off: "/tw on, /tw off — включить или выключить чат Twitch",
    help_mode: "/tw mode both|panel|twitch|game|off — оба чата, Twitch в углу экрана, только Twitch, только игра, ничего",
    help_link: "/tw link, /tw unlink — привязать Twitch, чтобы писать в чат",
    help_prefix: "{prefix}текст в чате — отправить в чат Twitch",

    not_a_channel: "Это не похоже на название Twitch-канала.",
    only_channels: "На этом сервере можно смотреть только: {list}",
    too_many_channels: "Сервер больше каналов не потянет. Выбери из этих: {list}",

    is_live: "в эфире",
    is_live_title: "в эфире: {title}",
    show_chat: "[включить чат]",
    open_stream: "[открыть стрим]",
    ended: "{channel} закончил стрим.",

    not_set_up: "Писать в Twitch на этом сервере не настроено.",
    confirm_code: "Чтобы писать в Twitch, подтверди код {code} на twitch.tv/activate",
    open: "[открыть]",
    cancel: "[отмена]",
    code_note: "Чат Twitch на паузе, пока не подтвердишь. Сервер получит право только отправлять сообщения от твоего имени; отозвать: /tw unlink",
    linked: "Twitch привязан: {login}. В Twitch: {prefix}текст",
    link_cancelled: "Привязка отменена.",
    code_expired: "Код истёк. Попробуй ещё раз: /tw link",
    link_lost: "Twitch больше не принимает привязку. Привяжи заново: /tw link",
    unreachable: "Не получилось связаться с Twitch. Попробуй позже.",
    not_sent: "Twitch не принял сообщение: {reason}",
    sent_to: "[TW → {channel}] {text}",

    reply: "Ответить",

    reward: "за баллы",
    bits: "{n} битс",
    sub: "оформил подписку",
    resub: "подписан уже {n} мес.",
    gift: "дарит подписку {name}",
    gifts: "дарит подписки: {n}",
    raid: "рейд, зрителей: {n}",
    announcement: "объявление",
    streak: "серия просмотров: {n}",
    roles: [
        "Стример",
        "Главный модератор",
        "Модератор",
        "VIP",
        "Основатель",
        "Подписчик",
    ],
};

/// `template` with each `{key}` replaced by its value, in one pass: a value that contains
/// `{key}` (chat text) stays as it is.
pub fn fill(template: &str, values: &[(&str, &str)]) -> String {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(start) = rest.find('{') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        let value = after.find('}').and_then(|end| {
            let (_, value) = values.iter().find(|(key, _)| *key == &after[..end])?;
            Some((end, value))
        });
        match value {
            Some((end, value)) => {
                out.push_str(value);
                rest = &after[end + 1..];
            }
            None => {
                out.push('{');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fills_placeholders() {
        assert_eq!(
            fill(RU.linked, &[("login", "vbvc"), ("prefix", "!")]),
            "Twitch привязан: vbvc. В Twitch: !текст"
        );
        // A value that looks like a placeholder stays as it is.
        assert_eq!(
            fill(EN.sent_to, &[("text", "{channel} {"), ("channel", "x")]),
            "[TW → x] {channel} {"
        );
    }
}
