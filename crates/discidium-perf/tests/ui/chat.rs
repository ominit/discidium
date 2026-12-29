use std::error::Error;
use std::time::{Duration, UNIX_EPOCH};

use baseline_perf::section;
use discidium::State;
use discidium_core::model::ChannelId;
use discidium_replay::{Entry, FakeDiscord, Recording};
use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};
use tokio::runtime::Builder;

pub const FRAME: f64 = 1.0 / 60.0;
const GENERAL: ChannelId = ChannelId::new(2101);
const PAGE: usize = 50;
const PAGES: usize = 8;

pub fn history() -> Recording {
    let mut recording = Recording::demo();
    recording.entries.retain(|entry| {
        !matches!(entry,
            Entry::Http { path, .. } if path == "/channels/2101/messages?limit=50"
        )
    });
    for page in 0..PAGES {
        let end = 3006 - page * PAGE;
        let path = if page == 0 {
            "/channels/2101/messages?limit=50".to_owned()
        } else {
            format!("/channels/2101/messages?before={end}&limit=50")
        };
        let messages = (end - PAGE..end).rev().map(|id| {
            let author = id / 2 % 120;
            let body = match id % 5 {
                0 => "Can you check the **new version** in <#2102>? It should keep your draft when you switch channels, even when the message wraps onto another line.",
                1 => "```rust\nlet count = messages.len();\n```",
                2 => "Thanks <@1002>, that fixed it!",
                3 => "> Which version?\nThe one with the `scroll` fix.",
                _ => "On it.",
            };
            json!({
                "id": id.to_string(), "channel_id": GENERAL,
                "author": {"id": (10000 + author).to_string(), "username": format!("writer{author:03}")},
                "timestamp": "2025-03-14T12:34:56Z", "content": format!("{id} {body}")
            })
        }).collect();
        recording.entries.push(Entry::Http {
            method: "GET".into(),
            path,
            request: None,
            status: 200,
            response: Value::Array(messages),
        });
    }
    recording
}

pub struct Chat {
    pub ui: Runtime<State>,
    server: tokio::runtime::Runtime,
    _dictionary: rune::spell::TestOverrideGuard,
}

impl Chat {
    pub fn open() -> Result<Self, Box<dyn Error>> {
        Self::with_history(&history())
    }

    pub fn with_history(recording: &Recording) -> Result<Self, Box<dyn Error>> {
        let server = Builder::new_current_thread().enable_all().build()?;
        let replay = server.block_on(FakeDiscord::start(recording))?;
        let dictionary = rune::spell::with_test_misspelled(|_| Vec::new());
        let mut ui = discidium::replay(server.handle().clone(), replay);
        ui.check_live_only(false);
        let mut chat = Self {
            ui,
            server,
            _dictionary: dictionary,
        };
        chat.until("server list", |ui| ui.find("guild-2000").is_some())?;
        chat.click("guild-2000")?;
        for page in 1..=PAGES {
            if page != 1 {
                chat.ui.state.load_older();
            }
            chat.until(&format!("history page {page} of {PAGES}"), |ui| {
                ui.state.client().is_some_and(|client| {
                    !client.session.history_loading(GENERAL)
                        && client.snapshot.channel.as_ref().is_some_and(|view| {
                            view.id == GENERAL && view.messages.len() == page * PAGE
                        })
                })
            })?;
        }
        chat.settle();
        Ok(chat)
    }

    pub fn measure(&mut self, budget: u64, action: impl FnOnce(&mut Self)) {
        self.measure_frames(budget, action);
        let rows = self.rows();
        assert!(
            !rows.is_empty() && rows.len() <= 64,
            "mounted message rows: {rows:?}"
        );
    }

    pub fn measure_frames(&mut self, budget: u64, action: impl FnOnce(&mut Self)) {
        self.ui
            .set_wall_time(UNIX_EPOCH + Duration::from_secs(1_742_000_000));
        let before = self.ui.present_view_commits();
        section(|| action(self));
        let commits = self.ui.present_view_commits() - before;
        let rows = self.rows();
        println!(
            "{commits} root view builds, {} message rows mounted",
            rows.len()
        );
        assert!(
            commits <= budget,
            "built the root view {commits} times, budget is {budget}"
        );
    }

    pub fn until(
        &mut self,
        what: &str,
        ready: impl Fn(&Runtime<State>) -> bool,
    ) -> Result<(), Box<dyn Error>> {
        let ui = &mut self.ui;
        self.server
            .block_on(async {
                tokio::time::timeout(Duration::from_secs(15), async {
                    loop {
                        ui.frame(FRAME);
                        if ready(ui) {
                            break;
                        }
                        tokio::time::sleep(Duration::from_millis(2)).await;
                    }
                })
                .await
            })
            .map_err(|error| format!("loading {what}: {error}"))?;
        Ok(())
    }

    pub fn settle(&mut self) {
        for _ in 0..4 {
            self.ui.frame(0.25);
        }
    }

    pub fn click(&mut self, key: &str) -> Result<(), Box<dyn Error>> {
        let (x, y) = self.ui.find(key).ok_or_else(|| format!("missing {key}"))?;
        self.ui.pointer_move(x, y);
        self.ui.pointer_down(x, y);
        self.ui.pointer_up(x, y);
        self.ui.frame(FRAME);
        Ok(())
    }

    pub fn press(&mut self, key: Key) {
        self.ui.key(KeyEvent {
            key,
            mods: Mods::default(),
        });
        self.ui.frame(FRAME);
    }

    pub fn type_text(&mut self, text: &str) {
        for c in text.chars() {
            self.press(Key::Text(c.to_string()));
        }
    }

    pub fn scroll_down(&mut self, (x, y): (f32, f32)) {
        for _ in 0..32 {
            self.ui.wheel(x, y, -160.0);
            self.ui.frame(FRAME);
        }
        self.settle();
    }

    pub fn rows(&self) -> Vec<u64> {
        self.ui
            .elements()
            .into_iter()
            .filter(|el| !el.exiting)
            .filter_map(|el| el.key?.strip_prefix("msg-")?.parse().ok())
            .collect()
    }
}
