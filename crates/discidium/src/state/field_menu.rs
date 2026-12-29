use rune::{FieldMenuRequest, Tx};

use super::State;

pub const LEARN: &str = "learn-spelling";

#[derive(Default)]
pub struct FieldMenu {
    pub open: Option<FieldMenuRequest>,
    dismissed: bool,
}

impl State {
    pub fn open_field_menu(&mut self, request: FieldMenuRequest, tx: &mut Tx) {
        if request.field_key() == Some(crate::view::MESSAGE_BOX) {
            self.field_menu = FieldMenu {
                open: Some(request),
                dismissed: false,
            };
        } else {
            tx.resolve_field_menu(None);
        }
    }

    pub fn close_field_menu(&mut self) {
        self.field_menu.dismissed = self.field_menu.open.take().is_some();
    }

    pub(super) fn finish_field_menu(&mut self, tx: &mut Tx) {
        if std::mem::take(&mut self.field_menu.dismissed) {
            tx.resolve_field_menu(None);
        }
    }

    pub fn pick_in_field_menu(&mut self, id: &str, tx: &mut Tx) {
        self.field_menu.open = None;
        if id == LEARN {
            let word = self.composer_field().selected().to_owned();
            self.change_settings(|settings| {
                settings.learned_words.insert(word);
            });
        }
        tx.resolve_field_menu(Some(id));
    }
}
