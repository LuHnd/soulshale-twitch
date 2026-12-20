//! Twitch chat in Minecraft chat. Each player picks a channel and what to show with `/tw`;
//! one anonymous IRC connection reads every channel someone watches. With a Twitch app's
//! client ID and secret the plugin also announces streams, lets players link their account
//! and write to Twitch chat with `!text`, and shows badge images. With `soulshale-ui` Twitch
//! chat can show in the corner of the screen instead of chat.
//!
//! - `chat`: reading Twitch chat, and the game chat side.
//! - `prefs`: players' choices and `players.txt`.
//! - `account`: linked accounts, sending as them, and `links.txt`.
//! - `live`: stream announcements.
//! - `badges`: badge titles and the badge font.
//! - `hud`: the `soulshale-ui` services (resource pack and HUD).
//! - `ui`: the menu, help and other clickable texts; `messages`: their words in each language.
//! - `api`: the Twitch API; `irc`: Twitch's IRC lines and how they look in chat.

mod account;
mod api;
mod badges;
mod chat;
mod hud;
mod irc;
mod live;
mod messages;
mod prefs;
mod ui;

use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use std::io::{self, Write};
use std::net::{Shutdown, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;

use soulshale_plugin::prelude::*;
use soulshale_plugin::scheduler::TaskId;
use soulshale_plugin::{Concurrent, Config, Invocation, Sender};

use account::{Job, Link};
use hud::Hud;
use messages::Messages;
use prefs::{Mode, Pref};

fn same(a: Uuid, b: Uuid) -> bool {
    (a.hi, a.lo) == (b.hi, b.lo)
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Writes through a temporary file, so a crash leaves the old file whole. `private` files are
/// created readable by the owner only (on Unix).
fn write_file(path: &Path, data: impl AsRef<[u8]>, private: bool) -> io::Result<()> {
    let tmp = path.with_extension("tmp");
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    if private {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    #[cfg(not(unix))]
    let _ = private;
    options.open(&tmp)?.write_all(data.as_ref())?;
    std::fs::rename(&tmp, path)
}

/// `config.toml`, read once at load.
#[derive(Debug)]
struct Settings {
    default_channel: String,
    on_by_default: bool,
    /// Channels players may pick; empty: any.
    channels: Vec<String>,
    max_channels: usize,
    hide: Vec<String>,
    hide_commands: bool,
    messages: &'static Messages,
    client_id: String,
    client_secret: String,
    /// Channels whose streams are announced.
    announce: Vec<String>,
    announce_on_join: bool,
    /// Chat messages that start with this go to Twitch.
    prefix: String,
}

/// A config value of channel or chatter names, separated by spaces.
fn words(config: &Config, key: &str) -> Vec<String> {
    config
        .string_or(key, "")
        .split_whitespace()
        .map(|w| w.trim_start_matches('#').to_lowercase())
        .collect()
}

impl Settings {
    fn load(config: &Config) -> Result<Settings> {
        let default_channel = config
            // `channel` is its name in 0.1.
            .string_or(
                "default-channel",
                &config.string_or("channel", "your_channel"),
            )
            .trim()
            .trim_start_matches('#')
            .to_lowercase();
        if !prefs::valid_channel(&default_channel) {
            return Err(Error::msg(format!(
                "default-channel = {default_channel:?} is not a Twitch channel name"
            )));
        }
        let mut channels = words(config, "channels");
        if !channels.is_empty() && !channels.contains(&default_channel) {
            channels.push(default_channel.clone());
        }
        let announce = match words(config, "announce") {
            announce if announce.is_empty() => vec![default_channel.clone()],
            announce => announce,
        };
        let prefix = match config.string_or("prefix", "!").trim() {
            "" => "!".to_owned(),
            prefix => prefix.to_owned(),
        };
        let max_channels = config.int("max-channels").unwrap_or(5).clamp(1, 50);
        Ok(Settings {
            on_by_default: config.bool_or("on-by-default", false),
            channels,
            max_channels: usize::try_from(max_channels).unwrap_or(5),
            hide: words(config, "hide"),
            hide_commands: config.bool_or("hide-commands", true),
            messages: match config.string_or("language", "en").as_str() {
                "ru" => &messages::RU,
                _ => &messages::EN,
            },
            client_id: config.string_or("client-id", "").trim().to_owned(),
            client_secret: config.string_or("client-secret", "").trim().to_owned(),
            announce,
            announce_on_join: config.bool_or("announce-on-join", true),
            prefix,
            default_channel,
        })
    }

    /// Whether the Twitch app keys are set: announcements, linking and badges need them.
    fn can_link(&self) -> bool {
        !self.client_id.is_empty() && !self.client_secret.is_empty()
    }
}

/// State shared by commands, events and the plugin's threads. Locks are taken one at a time,
/// except `conn` before `joined`.
#[derive(Debug)]
struct Shared {
    settings: Settings,
    /// The plugin's folder.
    dir: PathBuf,
    stop: AtomicBool,
    prefs_file: PathBuf,
    /// Lower-cased name -> choice, for players who used `/tw`.
    prefs: Mutex<HashMap<String, Pref>>,
    /// The IRC connection: written to by any thread, cut on disable to wake the reader.
    conn: Mutex<Option<TcpStream>>,
    /// Channels joined on the connection.
    joined: Mutex<BTreeSet<String>>,
    /// The task that keeps `joined` in step with the players.
    task: Mutex<Option<TaskId>>,
    /// Announced channels that are live, with their stream titles.
    live: Mutex<HashMap<String, String>>,
    links_file: PathBuf,
    /// Lower-cased name -> linked Twitch account.
    links: Mutex<HashMap<String, Link>>,
    /// Players confirming a link code.
    linking: Mutex<HashSet<String>>,
    /// Work for the thread that talks to the Twitch API for players.
    jobs: Mutex<Option<mpsc::Sender<Job>>>,
    badges: Mutex<Arc<badges::Badges>>,
    /// The last messages of each channel read, for the HUD.
    recent: Mutex<HashMap<String, VecDeque<irc::Message>>>,
    /// `soulshale-ui`, when the server has it.
    hud: OnceLock<Hud>,
}

impl Shared {
    fn hud(&self) -> Option<Hud> {
        self.hud.get().copied()
    }

    /// Whether the HUD can show the chat panel.
    fn has_panel(&self) -> bool {
        self.hud().is_some_and(|hud| hud.has_panel())
    }

    fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }

    /// Sleeps, waking early when the plugin is disabled.
    fn pause(&self, seconds: u64) {
        for _ in 0..seconds * 4 {
            if self.stopped() {
                return;
            }
            std::thread::sleep(Duration::from_millis(250));
        }
    }
}

/// A file of the plugin's folder, or nothing when there is none yet.
fn read_or_empty(path: &Path) -> Result<String> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(text),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(String::new()),
        Err(e) => Err(Error::msg(format!("cannot read {}: {e}", path.display()))),
    }
}

/// The player who runs the command, also through `/execute as <player>`.
fn caller(inv: &Invocation<'_>) -> Result<Player> {
    match inv.sender() {
        Sender::Entity(uuid) => Ok(Player::new(uuid)),
        _ => inv.player(),
    }
}

#[derive(Debug)]
struct Twitch {
    shared: Arc<Shared>,
    threads: Mutex<Vec<JoinHandle<()>>>,
}

type Cmd = Command<Twitch, Concurrent>;

impl Twitch {
    /// Starts a thread that `disable` joins.
    fn spawn(&self, name: &str, run: impl FnOnce(&Shared) + Send + 'static) -> Result<()> {
        let shared = Arc::clone(&self.shared);
        let thread = std::thread::Builder::new()
            .name(name.into())
            .spawn(move || run(&shared))
            .map_err(|e| Error::msg(format!("cannot start the {name} thread: {e}")))?;
        lock(&self.threads).push(thread);
        Ok(())
    }
}

fn commands(load: &mut Load<Twitch, Concurrent>) -> Result<()> {
    let set = |mode: Mode| {
        move |this: &Twitch, _ctx: &Ctx<'_>, inv: &Invocation<'_>| -> Result<i32> {
            this.shared.update(&caller(inv)?, |p| p.mode = mode)?;
            Ok(1)
        }
    };
    for name in ["tw", "twitch"] {
        load.command(
            Cmd::literal(name)
                .executes(|this, _ctx, inv| {
                    this.shared.menu(&caller(inv)?)?;
                    Ok(1)
                })
                .then(Cmd::literal("help").executes(|this, _ctx, inv| {
                    this.shared.help(&caller(inv)?)?;
                    Ok(1)
                }))
                .then(Cmd::literal("link").executes(|this, _ctx, inv| {
                    this.shared.link(&caller(inv)?)?;
                    Ok(1)
                }))
                .then(Cmd::literal("unlink").executes(|this, _ctx, inv| {
                    this.shared.unlink(&caller(inv)?)?;
                    Ok(1)
                }))
                .then(Cmd::literal("on").executes(set(Mode::Both)))
                .then(Cmd::literal("off").executes(set(Mode::Off)))
                .then(
                    Cmd::literal("mode").then(Cmd::argument("mode", ArgType::Word).executes(
                        |this, _ctx, inv| {
                            let word = inv.string("mode").unwrap_or_default();
                            let shared = &this.shared;
                            let mode = Mode::from_word(word)
                                .ok_or_else(|| Error::msg("/tw mode both|panel|twitch|game|off"))?;
                            if mode == Mode::Panel && !shared.has_panel() {
                                return Err(Error::msg(shared.settings.messages.no_panel));
                            }
                            shared.update(&caller(inv)?, |p| p.mode = mode)?;
                            Ok(1)
                        },
                    )),
                )
                .then(
                    Cmd::argument("channel", ArgType::Word).executes(|this, _ctx, inv| {
                        let channel = inv.string("channel").unwrap_or_default();
                        this.shared.watch(&caller(inv)?, channel)?;
                        Ok(1)
                    }),
                ),
        )?;
    }
    Ok(())
}

fn events(load: &mut Load<Twitch, Concurrent>) -> Result<()> {
    load.on::<event::PlayerJoin>().handle(|this, _ctx, e| {
        let shared = &this.shared;
        shared.invite(e.player(), e.name());
        shared.show_panel(e.player(), &e.name().to_lowercase());
        Ok(())
    })?;
    // After other plugins (a login or mute plugin cancels first).
    load.on::<event::PlayerChat>()
        .priority(Priority::HIGHEST)
        .handle(|this, _ctx, e| {
            let shared = &this.shared;
            if !e.is_cancelled()
                && (shared.to_twitch(e.player(), e.name(), e.text())
                    || shared.game_chat(e.player(), e.name(), e.text()))
            {
                e.cancel();
            }
            Ok(())
        })?;
    Ok(())
}

impl ConcurrentPlugin for Twitch {
    fn load(load: &mut Load<Self, Concurrent>) -> Result<Self> {
        let config = load.config(include_str!("../config.toml"))?;
        let settings = Settings::load(&config)?;
        let dir = soulshale_plugin::data_dir()?;
        let prefs_file = dir.join("players.txt");
        let links_file = dir.join("links.txt");
        let prefs = prefs::parse(&read_or_empty(&prefs_file)?);
        let links = account::parse(&read_or_empty(&links_file)?);
        events(load)?;
        commands(load)?;
        Ok(Twitch {
            shared: Arc::new(Shared {
                settings,
                dir,
                stop: AtomicBool::new(false),
                prefs_file,
                prefs: Mutex::new(prefs),
                conn: Mutex::new(None),
                joined: Mutex::new(BTreeSet::new()),
                task: Mutex::new(None),
                live: Mutex::new(HashMap::new()),
                links_file,
                links: Mutex::new(links),
                linking: Mutex::new(HashSet::new()),
                jobs: Mutex::new(None),
                badges: Mutex::new(Arc::default()),
                recent: Mutex::new(HashMap::new()),
                hud: OnceLock::new(),
            }),
            threads: Mutex::new(Vec::new()),
        })
    }

    fn enable(&self, _ctx: &Ctx<'_>) -> Result<()> {
        let shared = &self.shared;
        shared.stop.store(false, Ordering::Relaxed);
        // Enabled before this plugin: `soft-depends` in plugin.toml.
        if let Some(hud) = Hud::find() {
            let _ = shared.hud.set(hud);
        }
        // Joins and leaves follow players coming and going.
        let sync = Arc::clone(shared);
        let task = scheduler::every(Owner::Global, 100, 100, move |_ctx| {
            sync.sync();
            Ok(())
        })?;
        *lock(&shared.task) = Some(task);
        self.spawn("twitch-chat", Shared::run_chat)?;
        if shared.settings.can_link() {
            let (jobs, queue) = mpsc::channel();
            *lock(&shared.jobs) = Some(jobs);
            self.spawn("twitch-api", move |shared| shared.run_jobs(&queue))?;
            self.spawn("twitch-live", Shared::run_live)?;
            self.spawn("twitch-badges", Shared::run_badges)?;
        }
        Ok(())
    }

    fn disable(&self, _ctx: &Ctx<'_>) -> Result<()> {
        let shared = &self.shared;
        if let Some(task) = lock(&shared.task).take() {
            let _ = task.cancel();
        }
        {
            // Under the lock `session` publishes its stream with.
            let mut conn = lock(&shared.conn);
            shared.stop.store(true, Ordering::Relaxed);
            if let Some(conn) = conn.take() {
                let _ = conn.shutdown(Shutdown::Both);
            }
        }
        lock(&shared.jobs).take();
        if let Some(hud) = shared.hud() {
            if let Ok(players) = Player::online() {
                for player in players {
                    hud.clear_panel(player.uuid());
                }
            }
            hud.clear_pack();
        }
        // The library is unloaded after this: the threads must be gone.
        for thread in std::mem::take(&mut *lock(&self.threads)) {
            let _ = thread.join();
        }
        Ok(())
    }
}

soulshale_plugin::export_plugin!(concurrent Twitch);
