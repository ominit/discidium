use std::time::Duration;

use rune::{Align, El, HasPopup, Key, KeyEvent, Mods, ScrollSpec, Side, Tx, col};

use super::popover;
use crate::palette::Palette;
use crate::state::State;
use crate::submenus::{Rest, Submenus};

const SETTLE: Duration = Duration::from_millis(100);
const GAP: f32 = 12.0;

type Lens = fn(&mut State) -> Option<&mut Submenus>;

#[derive(Clone, Copy)]
pub(in crate::view) struct Branch<'a> {
    menu: &'a str,
    lens: Lens,
}

fn surface(entry: &str) -> String {
    format!("{entry}-menu")
}

fn is_plain(event: &KeyEvent, key: &Key) -> bool {
    event.key == *key && event.mods == Mods::default()
}

impl<'a> Branch<'a> {
    pub(in crate::view) const fn new(menu: &'a str, lens: Lens) -> Self {
        Self { menu, lens }
    }

    pub(in crate::view) fn track(self, menu: El) -> El {
        let Self { menu: key, lens } = self;
        let (at, over) = (key.to_owned(), key.to_owned());
        menu.on_layout_tx(move |s: &mut State, rect, tx: &mut Tx| {
            if let Some(menus) = lens(s) {
                menus.laid_out(&at, rect);
            }
            tx.live_only();
        })
        .on_pointer_move_local(move |s: &mut State, point, tx: &mut Tx| {
            if let Some(menus) = lens(s) {
                menus.pointer_moved(&over, [point.window_x, point.window_y], tx.clock());
            }
            tx.live_only();
        })
    }

    fn settles(self, entry: El, opens: Option<String>) -> El {
        let Self { menu, lens } = self;
        let menu = menu.to_owned();
        entry.hover_delays(SETTLE, Duration::ZERO).on_hover_change(
            move |s: &mut State, inside, tx: &mut Tx| {
                let rest = lens(s).filter(|_| inside).map_or(Rest::Unchanged, |menus| {
                    menus.rest_on(&menu, opens.as_deref(), tx.clock())
                });
                match rest {
                    Rest::Changed => return,
                    Rest::Wait(left) => tx.defer_hover_enter(left),
                    Rest::Unchanged => {}
                }
                tx.live_only();
            },
        )
    }

    pub(in crate::view) fn plain(self, entry: El) -> El {
        self.settles(entry, None)
    }

    pub(in crate::view) fn opener(self, key: &str, open: bool, entry: El) -> El {
        let Self { menu, lens } = self;
        let (above, opened) = (menu.to_owned(), key.to_owned());
        let show = move |s: &mut State, tx: &mut Tx, focus: bool| {
            if let Some(menus) = lens(s) {
                menus.open(&above, &opened);
            }
            if focus {
                tx.focus_when_shown(surface(&opened), true);
            }
        };
        let by_key = show.clone();
        self.settles(entry, Some(key.to_owned()))
            .has_popup(HasPopup::Menu)
            .expanded(open)
            .on_press(move |s: &mut State, tx: &mut Tx| {
                let focus = tx.press_point().is_none();
                show(s, tx, focus);
            })
            .on_key(move |s: &mut State, event: &KeyEvent, tx: &mut Tx| {
                let wanted = is_plain(event, &Key::Right);
                if wanted {
                    by_key(s, tx, true);
                }
                wanted
            })
    }

    pub(in crate::view) fn submenu(
        self,
        label: &str,
        width: f32,
        entries: impl IntoIterator<Item = El>,
        p: &Palette,
    ) -> El {
        let Self { menu, lens } = self;
        let (back, away) = (menu.to_owned(), menu.to_owned());
        let list = popover(&surface(menu), p)
            .w(width)
            .role("menu")
            .label(label.to_owned())
            .focus_group()
            .on_press(|_s: &mut State| {})
            .preserve_focus_on_press(true)
            .child(
                col()
                    .key(format!("{menu}-list"))
                    .w_full()
                    .padding(6.0)
                    .gap(2.0)
                    .shrink()
                    .min_h(0.0)
                    .scroll(ScrollSpec::default())
                    .children(entries),
            )
            .on_key(move |s: &mut State, event: &KeyEvent, tx: &mut Tx| {
                let wanted = is_plain(event, &Key::Left);
                if wanted && let Some(menus) = lens(s) {
                    menus.close(&back);
                    tx.focus(back.clone(), true);
                }
                wanted
            })
            .on_escape(move |s: &mut State, _tx: &mut Tx| {
                if let Some(menus) = lens(s) {
                    menus.close(&away);
                }
            })
            .focus_return(menu);
        self.track(list)
            .anchored_fit(menu, Side::Right, Align::Start, GAP)
    }
}
