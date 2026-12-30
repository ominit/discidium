use std::sync::OnceLock;

use discidium_clean_links::{CleanLinks, Source};
use discidium_core::net::plain_client;
use discidium_dnd_idle::DndIdle;
use discidium_outside::{Internet, Outside};
use discidium_plugin::{Ask, Author, Message, Plugin};
use discidium_who_reacted::WhoReacted;
use serde_json::Value;

use super::*;
use crate::plugins::{CLEAN_LINKS, Changes, DND_IDLE, WHO_REACTED, scan};

pub(super) fn opener(process: Arc<PluginProcess>, runtime: Handle) -> Open {
    let internet = OnceLock::new();
    Arc::new(move |folder| {
        let internet = internet.get_or_init(|| {
            plain_client()
                .inspect_err(|error| warn!(%error, "plugins have no internet access"))
                .ok()
                .map(|client| Internet::new(client, runtime.clone()))
        });
        let plugin = Outside::open(folder, Arc::clone(&process), internet.clone())?;
        Ok(Arc::new(plugin) as Arc<dyn Plugin>)
    })
}

pub(super) fn set_up(
    backend: &Backend,
    transport: Option<Transport>,
    inbox: Sender<Inbox>,
) -> Plugins {
    let source = transport
        .filter(|_| backend.replay.is_none())
        .zip(backend.data_dir.as_ref())
        .map(|(transport, dir)| Source {
            transport,
            file: dir.join("link-rules.json"),
            runtime: backend.runtime.clone(),
        });
    let wake = Arc::clone(&backend.wake);
    Plugins::new(
        [
            (DND_IDLE, Arc::new(DndIdle::default()) as Arc<dyn Plugin>),
            (CLEAN_LINKS, Arc::new(CleanLinks::new(source))),
            (WHO_REACTED, Arc::new(WhoReacted::default())),
        ],
        backend.settings.plugins_folder(),
        Arc::new(move |asked| {
            if inbox.send(Inbox::Plugin(asked)).is_ok() {
                wake();
            }
        }),
    )
}

impl State {
    pub(super) fn look_for_plugins(&mut self) {
        let Some(folder) = self.plugins.folder().map(std::path::Path::to_owned) else {
            return;
        };
        if std::mem::replace(&mut self.looking_for_plugins, true) {
            return;
        }
        let known = self.plugins.stamps();
        let open = Arc::clone(&self.open_plugin);
        let inbox = self.inbox_tx.clone();
        let wake = Arc::clone(&self.backend.wake);
        self.backend.runtime.spawn_blocking(move || {
            if inbox
                .send(Inbox::PluginsFound(scan(&folder, &known, &open)))
                .is_ok()
            {
                wake();
            }
        });
    }

    pub(super) fn plugins_found(&mut self, found: Vec<FoundPlugin>) {
        self.looking_for_plugins = false;
        let Changes { notices, outdated } = self.plugins.found(found, &self.settings.plugins);
        if let Some(client) = self.client_mut()
            && client
                .notice
                .as_ref()
                .is_some_and(|notice| outdated.contains(notice))
        {
            client.notice = None;
        }
        for notice in notices {
            self.notify_about_plugin(notice);
        }
    }

    fn notify_about_plugin(&mut self, notice: String) {
        if self.client().is_some() {
            self.notify_problem(notice);
        } else {
            self.plugin_notice = Some(notice);
        }
    }

    pub(super) fn tick_plugins(&self, tx: &mut Tx) {
        let connected = self
            .client()
            .is_some_and(|client| client.connection == ConnectionState::Connected);
        if !connected || self.plugins.is_idle() {
            return;
        }
        let wait = self.plugins.tick(&Moment {
            unix_ms: unix_ms(),
            idle_for: if self.plugins.status_setter().is_some() {
                self.backend.activity.idle_for(Instant::now())
            } else {
                Duration::ZERO
            },
        });
        if let Some(wait) = wait {
            tx.wake_after(wait);
        }
    }

    pub(super) fn tell_plugins(&self, session: SessionId, event: &ClientEvent) {
        if self.plugins.is_idle() {
            return;
        }
        self.plugins.event(event);
        if let ClientEvent::Gateway(gateway) = event
            && let Event::MessageCreate(message) = gateway.as_ref()
            && let Some(client) = self
                .everyone()
                .find(|client| client.session.id() == session)
        {
            let cache = client.session.cache();
            let heard = Message {
                id: message.id,
                channel: message.channel_id,
                text: message.content.clone(),
                author: Author {
                    id: message.author.id,
                    name: message.author.display_name().to_owned(),
                    bot: message.author.bot,
                },
                own: cache.me().is_some_and(|me| me.id == message.author.id),
            };
            drop(cache);
            self.plugins.heard(&heard);
        }
    }

    pub(super) fn show_plugins_reactions(&self) {
        if let Some(client) = self.client()
            && let Some(channel) = client.channel
        {
            self.plugins.on_screen(channel, &client.seen_reactions);
        }
    }

    pub(super) fn plugin_asked(&mut self, asked: PluginAsk) {
        let Some(ask) = self.plugins.receive(asked, &self.settings.plugins) else {
            return;
        };
        match ask {
            Ask::SendPresence => {
                for session in self.connected_sessions() {
                    if let Err(error) = session.resend_presence() {
                        warn!(%error, "could not update the presence");
                    }
                }
            }
            Ask::RestoreStatus => self.report_presence(),
            Ask::LoadReactors { channel, messages } => {
                if let Some(client) = self.client()
                    && client.channel == Some(channel)
                {
                    for message in messages {
                        client.session.load_reactors(channel, message);
                    }
                }
            }
            Ask::Insert(text) => self.insert_in_composer(&text),
            Ask::Copy(text) => self.to_copy = Some(text),
            Ask::Notice(text) => self.notify_about_plugin(text),
            Ask::Redraw | Ask::Failed(_) | Ask::Stopped(_) => {}
        }
    }

    fn insert_in_composer(&mut self, text: &str) {
        let Some(client) = self.client_mut() else {
            return;
        };
        let cache = client.session.cache();
        let names = crate::snapshot::CacheNames::new(&cache, client.guild_here(&cache));
        completion::insert_with_pills(&mut client.composer, text, &names.names());
        drop(names);
        drop(cache);
        client.composer.focused = true;
        self.composer_changed();
    }

    pub fn toggle_plugin(&mut self, id: &str) {
        self.change_settings(|settings| {
            let plugin = settings.plugins.entry(id.to_owned()).or_default();
            plugin.on = !plugin.on;
            plugin.status_paused = false;
        });
    }

    pub fn toggle_plugin_hold(&mut self, id: &str) {
        self.change_settings(|settings| {
            let plugin = settings.plugins.entry(id.to_owned()).or_default();
            plugin.hold = !plugin.hold;
        });
    }

    pub fn start_plugin_again(&mut self, id: &str) {
        self.plugins.start_again(id, &self.settings.plugins);
    }

    pub fn set_plugin_value(&mut self, id: &str, key: &str, value: Value) {
        self.change_settings(|settings| {
            let plugin = settings.plugins.entry(id.to_owned()).or_default();
            plugin.values.insert(key.to_owned(), value);
        });
    }

    pub fn plugin_field_changed(&mut self, id: &str, key: &str) {
        let text = self.plugins.field_mut(id, key).text.clone();
        self.set_plugin_value(id, key, Value::String(text));
    }

    pub fn toggle_plugin_options(&mut self, id: &str) {
        self.plugins.open_fields(id, &self.settings.plugins);
        if let Some(client) = self.client_mut() {
            let closing = client.open_plugin.as_deref() == Some(id);
            client.open_plugin = (!closing).then(|| id.to_owned());
        }
    }

    pub fn open_plugins_folder(&mut self, tx: &mut Tx) {
        let Some(folder) = self.plugins.folder() else {
            return;
        };
        let opened = std::fs::create_dir_all(folder)
            .map_err(|error| error.to_string())
            .and_then(|()| tx.open_path(folder).map_err(|error| error.to_string()));
        if let Err(error) = opened {
            self.notify_problem(format!("Couldn't open the plugins folder: {error}"));
        }
    }

    pub fn press_plugin(&mut self, id: &str, button: &str) {
        self.close_message_menu();
        self.plugins.press(id, button);
    }
}
