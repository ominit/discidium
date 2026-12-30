use discidium_core::model::MessageId;
use rune::image::Image;
use rune::{Drag, Phase};

use super::{Screen, Spot, State};
use crate::images::Images;
use crate::snapshot::Lightbox;

pub const MAX_ZOOM: f32 = 16.0;

const DEFAULT_ZOOM: f32 = 3.0;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum LensMenu {
    #[default]
    Closed,
    Button,
    Panel,
    Pinned,
}

pub(crate) fn picture<'a>(lightbox: &Lightbox, images: &'a Images) -> Option<&'a Image> {
    let ready = |url: &str| {
        images
            .get(url)
            .filter(|image| image.is_ready() && image.error().is_none())
    };
    ready(&lightbox.image.url).or_else(|| ready(lightbox.preview.as_deref()?))
}

pub struct ImageView {
    pub(super) selected: Option<rune::ImageId>,
    pub settings: LensMenu,
    pub zoom: f32,
    pub lens: Option<[f32; 2]>,
    pub lens_size: Option<f32>,
    pub square: bool,
    pub menu: bool,
    pub attachment: bool,
    pub copied: Option<(bool, i64)>,
}

impl Default for ImageView {
    fn default() -> Self {
        Self {
            selected: None,
            settings: LensMenu::Closed,
            zoom: DEFAULT_ZOOM,
            lens: None,
            lens_size: None,
            square: false,
            menu: false,
            attachment: false,
            copied: None,
        }
    }
}

impl State {
    pub fn open_lightbox(&mut self, message: MessageId, attachment: usize) {
        let Some(client) = self.client_mut() else {
            return;
        };
        let Some(item) = client
            .message(message)
            .and_then(|message| message.attachments.get(attachment))
        else {
            return;
        };
        let Some(image) = item.full.clone() else {
            return;
        };
        let picture = Lightbox {
            image,
            preview: item.preview.as_ref().map(|preview| preview.url.clone()),
            original: Some(item.url.clone()),
            name: item.name.clone(),
        };
        self.show_picture(picture, true);
    }

    pub fn open_picture(&mut self, picture: Lightbox) {
        self.show_picture(picture, false);
    }

    fn show_picture(&mut self, picture: Lightbox, attachment: bool) {
        if let Some(client) = self.client_mut() {
            client.lightbox = Some(picture);
            client.image_view = ImageView {
                attachment,
                ..ImageView::default()
            };
            self.request_images();
        }
    }

    pub(super) fn lightbox_changed(&mut self) -> bool {
        let Screen::Client(client) = &mut self.screen else {
            return false;
        };
        let Some(open) = &client.lightbox else {
            return false;
        };
        let selected = picture(open, &self.images).map(Image::id);
        std::mem::replace(&mut client.image_view.selected, selected) != selected
    }

    pub fn close_lightbox(&mut self) {
        if let Some(client) = self.client_mut() {
            client.lightbox = None;
        }
    }

    pub fn image_menu(&mut self, at: Option<Spot>) {
        if let Some(client) = self.client_mut() {
            client.image_view.menu = at.is_some();
            if let Some(at) = at {
                client.image_view.lens = None;
                client.image_view.copied = None;
                client.spot = at;
            }
        }
    }

    pub fn hover_lens_settings(&mut self, target: LensMenu, inside: bool) {
        if let Some(client) = self.client_mut() {
            let view = &mut client.image_view;
            if view.settings == LensMenu::Pinned {
                return;
            }
            if inside && view.lens.is_none() && !view.menu {
                view.settings = target;
            } else if view.settings == target {
                view.settings = LensMenu::Closed;
            }
        }
    }

    pub fn pin_lens_settings(&mut self) {
        if let Some(client) = self.client_mut() {
            let settings = &mut client.image_view.settings;
            *settings = if *settings == LensMenu::Pinned {
                LensMenu::Closed
            } else {
                LensMenu::Pinned
            };
        }
    }

    pub fn zoom_image(&mut self, factor: f32) {
        if let Some(client) = self.client() {
            self.set_image_zoom(client.image_view.zoom * factor);
        }
    }

    pub fn set_image_zoom(&mut self, zoom: f32) {
        if let Some(client) = self.client_mut() {
            client.image_view.zoom = zoom.clamp(1.0, MAX_ZOOM);
        }
    }

    pub fn reset_image_zoom(&mut self) {
        self.set_image_zoom(DEFAULT_ZOOM);
    }

    pub fn set_lens_size(&mut self, size: Option<f32>) {
        if let Some(client) = self.client_mut() {
            client.image_view.lens_size = size;
        }
    }

    pub fn toggle_square_lens(&mut self) {
        if let Some(client) = self.client_mut() {
            client.image_view.square ^= true;
        }
    }

    pub fn magnify_image(&mut self, drag: &Drag) {
        if let Some(client) = self.client_mut() {
            client.image_view.lens = (drag.phase != Phase::Up
                && (0.0..drag.w).contains(&drag.x)
                && (0.0..drag.h).contains(&drag.y))
            .then_some([drag.x, drag.y]);
        }
    }

    pub fn image_copied(&mut self, url: &str, copied: bool, until_ms: i64) {
        if let Some(client) = self.client_mut()
            && client
                .lightbox
                .as_ref()
                .is_some_and(|open| open.image.url == url)
        {
            client.image_view.copied = Some((copied, until_ms));
        }
    }
}
