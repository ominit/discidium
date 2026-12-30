use std::sync::Mutex;

use discidium_plugin::{About, Setting};

use super::*;

struct Counter {
    about: About,
    calls: Mutex<Vec<String>>,
    host: Mutex<Option<Host>>,
}

impl Counter {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            about: About {
                name: "Counter".to_owned(),
                description: "Counts.".to_owned(),
                author: None,
                version: None,
                reach: vec![Reach::Composer],
                settings: vec![Setting {
                    key: "loud".to_owned(),
                    label: "Loud".to_owned(),
                    kind: Kind::Toggle { default: false },
                }],
            },
            calls: Mutex::default(),
            host: Mutex::default(),
        })
    }

    fn note(&self, call: String) {
        self.calls.lock().unwrap().push(call);
    }

    fn calls(&self) -> Vec<String> {
        std::mem::take(&mut self.calls.lock().unwrap())
    }
}

impl Middleware for Counter {
    fn name(&self) -> &str {
        &self.about.name
    }
}

impl Plugin for Counter {
    fn about(&self) -> &About {
        &self.about
    }

    fn start(&self, host: Host, values: &Values) {
        *self.host.lock().unwrap() = Some(host);
        self.note(format!("start {}", values.is_on("loud")));
    }

    fn stop(&self) {
        self.note("stop".to_owned());
    }

    fn configure(&self, values: &Values) {
        self.note(format!("configure {}", values.is_on("loud")));
    }
}

fn saved(on: bool, loud: bool) -> SavedPlugins {
    let values = BTreeMap::from([("loud".to_owned(), Value::Bool(loud))]);
    SavedPlugins::from([(
        "counter".to_owned(),
        Saved {
            on,
            hold: false,
            status_paused: false,
            values,
        },
    )])
}

fn set_up() -> (Plugins, Arc<Counter>, Arc<Mutex<Vec<PluginAsk>>>) {
    let counter = Counter::new();
    let asked = Arc::new(Mutex::new(Vec::new()));
    let log = Arc::clone(&asked);
    let plugins = Plugins::new(
        [("counter", Arc::clone(&counter) as Arc<dyn Plugin>)],
        None,
        Arc::new(move |ask| log.lock().unwrap().push(ask)),
    );
    (plugins, counter, asked)
}

#[test]
fn plugins_hear_only_about_real_changes() {
    let (mut plugins, counter, _) = set_up();
    plugins.apply(&SavedPlugins::new());
    assert!(counter.calls().is_empty() && plugins.is_idle());
    plugins.apply(&saved(true, false));
    plugins.apply(&saved(true, false));
    assert_eq!(counter.calls(), ["start false"]);
    plugins.apply(&saved(true, true));
    assert_eq!(counter.calls(), ["configure true"]);
    plugins.apply(&saved(false, true));
    plugins.apply(&saved(false, false));
    assert_eq!(counter.calls(), ["stop"]);
}

#[test]
fn a_stopped_plugin_waits_for_the_user_and_old_runs_are_ignored() {
    let (mut plugins, counter, asked) = set_up();
    let on = saved(true, false);
    plugins.apply(&on);
    let host = counter.host.lock().unwrap().clone().unwrap();
    host.ask(Ask::Stopped("it broke".to_owned()));
    host.ask(Ask::Insert("late".to_owned()));
    let mut asks = std::mem::take(&mut *asked.lock().unwrap()).into_iter();
    let notice = plugins.receive(asks.next().unwrap(), &on);
    let wanted = "The Counter plugin stopped: it broke.".to_owned();
    assert_eq!(notice, Some(Ask::Notice(wanted)));
    assert_eq!(plugins.receive(asks.next().unwrap(), &on), None);
    assert!(plugins.is_idle());
    plugins.apply(&on);
    assert_eq!(counter.calls(), ["start false", "stop"]);
    plugins.start_again("counter", &on);
    assert_eq!(counter.calls(), ["start false"]);
    assert_eq!(plugins.entries()[0].problem, None);
    host.ask(Ask::Insert("late".to_owned()));
    let late = asked.lock().unwrap().pop().unwrap();
    assert_eq!(plugins.receive(late, &on), None);
}
