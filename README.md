# soulshale-twitch

Twitch chat in Minecraft chat for [Soulshale](https://github.com/hthoene/soulshale) servers. No client mod or Twitch account needed.

Download `soulshale-twitch-<version>.soul` from [Releases](https://github.com/LuHnd/soulshale-twitch/releases), put it in `plugins/`, set the default channel in `plugins/soulshale-twitch/config.toml` and restart the server. Requires Soulshale 0.1.0-beta.33 or newer (see [Requirements](#requirements)) and outgoing access to `irc.chat.twitch.tv:6667` (and to `api.twitch.tv` and `id.twitch.tv` with app keys).

Messages look like `[TW] name: text`, with the chatter's Twitch name color.

## Requirements

- **Soulshale 0.1.0-beta.33 or newer** for Twitch chat, stream announcements, linking and writing (built against `soulshale-plugin` v0.1.0-beta.33+mc26.4).
- **[soulshale-ui](https://github.com/LuHnd/soulshale-ui) 0.6.0 or newer** for the `panel` mode and badge images. It needs Soulshale 0.1.0-beta.34 or newer. Without it Twitch works as chat only, with role symbols instead of badge images.

## For players

`/tw` (or `/twitch`) opens a clickable menu in chat: the channel and what to show.

| Command | |
|---|---|
| `/tw` | Menu |
| `/tw help` | Commands |
| `/tw <channel>` | Watch another channel |
| `/tw on`, `/tw off` | Turn Twitch chat on or off |
| `/tw mode both\|panel\|twitch\|game\|off` | Show game and Twitch chat, Twitch in the top-left corner, Twitch only, game only, or nothing |
| `/tw link`, `/tw unlink` | Link a Twitch account to write to Twitch chat |
| `!text` in chat | Send `text` to the Twitch chat of the channel you watch (`!!uptime` sends `!uptime`) |

Each player picks their own channel and mode, kept across restarts. In Twitch-only mode, other players' chat is hidden; a player always sees their own messages.

`panel` needs [soulshale-ui](https://github.com/LuHnd/soulshale-ui) 0.6.0 or newer: the last Twitch messages that fit the HUD rows show in the top-left corner of the screen instead of in chat. Players who declined the resource pack get them in chat.

## Stream announcements

With the Client ID and Client Secret of an app registered at [dev.twitch.tv/console](https://dev.twitch.tv/console) (any name, redirect URL `http://localhost`, confidential client), the plugin checks every minute whether the announced channels are live. When one goes live, players see `● channel is live: title` with buttons to show its chat and open the stream. Players who join during a stream get the same invitation.

The chat is read anonymously. One connection reads every channel an online player watches.

## Writing to Twitch chat

Needs the same app keys. `/tw link` shows a code to confirm at twitch.tv/activate; Twitch chat pauses for the player until it's done or cancelled. The account grants the `user:write:chat` scope only. Messages go out as that account through the Helix API and are logged in the server console. `/tw unlink` revokes the token.

The tokens are kept in `plugins/soulshale-twitch/links.txt` (on Linux readable by the server's user only). Anyone with access to the server files can send chat messages as linked players.

## Badges

Chatters' roles show as symbols: ● streamer, ⚔ moderator, ◆ VIP, ★ subscriber, `•` other badges, each with its name on hover. With the app keys and [soulshale-ui](https://github.com/LuHnd/soulshale-ui) 0.6.0 or newer installed, the plugin downloads Twitch's global badges and those of `default-channel` (kept in `badges/`) and adds them to the server's resource pack. Players who take the pack see the real badge images.

## Configuration

`plugins/soulshale-twitch/config.toml`, applied on restart:

| Key | Default | |
|---|---|---|
| `default-channel` | `your_channel` | Channel of players who haven't picked one |
| `on-by-default` | `false` | Whether players who never used `/tw` see Twitch chat |
| `channels` | empty | Channels players may pick, separated by spaces; empty allows any |
| `max-channels` | `5` | Most channels read at once |
| `hide` | common bots | Chatters to hide, separated by spaces |
| `hide-commands` | `true` | Hide messages that start with `!` |
| `language` | `en` | `en` or `ru` |
| `client-id`, `client-secret` | empty | Twitch app keys; empty turns announcements, writing and badges off |
| `announce` | empty | Channels to announce, separated by spaces; empty means `default-channel` |
| `announce-on-join` | `true` | Invite players who join during a stream |
| `prefix` | `!` | Chat messages of linked players that start with this go to Twitch |

## Building

```sh
docker run --rm -v "$PWD:/src" -w /src rust:1.99 sh build.sh
```

Writes `dist/soulshale-twitch-<version>.soul` for Linux x86_64 (glibc 2.28+). A pushed `v*` tag builds a GitHub release.

## License

Apache-2.0
