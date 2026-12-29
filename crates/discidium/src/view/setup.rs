use rune::{Color, Cx, El, Tx, col, el, icon, row, text};

use super::controls::{Tone, button, spinner, switch};
use super::{look, palette, title_bar};
use crate::icons;
use crate::palette::{BODY, HEADLINE, LABEL, Palette, SMALL};
use crate::setup::Installer;

fn heading(p: &Palette) -> El {
    row()
        .gap(16.0)
        .center_y()
        .child(
            el().size(56.0, 56.0)
                .radius(13.0)
                .fill(Color::BLACK)
                .center()
                .child(icon(&icons::MARK, 36.0).color(Color::WHITE)),
        )
        .child(
            col()
                .gap(2.0)
                .child(text("Install Discidium").font(HEADLINE).color(p.heading))
                .child(
                    text(format!("Version {}", discidium_update::VERSION))
                        .font(SMALL)
                        .color(p.muted),
                ),
        )
}

fn folder(s: &Installer, p: &Palette) -> El {
    let path = s.setup.folder.display().to_string();
    let field = row()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .h(34.0)
        .px(12.0)
        .center_y()
        .radius(8.0)
        .fill(p.input)
        .child(
            text(path.clone())
                .key("folder")
                .font(SMALL)
                .color(p.text)
                .truncate()
                .help_when_truncated(path)
                .shrink()
                .min_w(0.0),
        );
    let choice = row().w_full().gap(8.0).child(field);
    let section = col()
        .w_full()
        .gap(8.0)
        .child(text("Folder").font(LABEL).color(p.muted));
    if s.setup.installed {
        return section.child(choice).child(
            text("Discidium is already installed here. To move it, uninstall it first.")
                .font(SMALL)
                .color(p.muted)
                .wrap(),
        );
    }
    section.child(choice.children((!s.installing).then(|| {
        button("change-folder", "Change", Tone::Secondary, p)
            .on_press(|s: &mut Installer, tx: &mut Tx| s.choose_folder(tx))
    })))
}

fn shortcut(s: &Installer, p: &Palette) -> El {
    const LABEL: &str = "Add a desktop shortcut";
    row()
        .w_full()
        .center_y()
        .child(text(LABEL).font(BODY).color(p.text).grow(1.0))
        .child(switch(
            "desktop-shortcut",
            LABEL,
            s.setup.desktop_shortcut,
            p,
            |s: &mut Installer| {
                if !s.installing {
                    s.setup.desktop_shortcut = !s.setup.desktop_shortcut;
                }
            },
        ))
}

pub fn view(s: &Installer, cx: &mut Cx<Installer>) -> El {
    let p = palette();
    look(cx, p);
    let install = if s.installing {
        row()
            .h(34.0)
            .w_full()
            .gap(8.0)
            .center()
            .child(spinner(16.0, p))
            .child(text("Installing").font(SMALL).color(p.muted))
    } else {
        button("install", "Install", Tone::Primary, p)
            .w_full()
            .on_press(|s: &mut Installer| s.install())
    };
    col()
        .w_full()
        .h_full()
        .fill(p.rail)
        .child(title_bar::bar(None, el(), None, cx.chrome_insets()))
        .child(
            col()
                .w_full()
                .grow(1.0)
                .shrink()
                .min_h(0.0)
                .px(28.0)
                .pt(12.0)
                .pb(28.0)
                .gap(22.0)
                .child(heading(p))
                .child(folder(s, p))
                .children((!s.setup.has_shortcut).then(|| shortcut(s, p)))
                .child(el().grow(1.0))
                .children(s.problem.as_ref().map(|problem| {
                    text(problem.as_str())
                        .key("problem")
                        .font(SMALL)
                        .color(p.danger_text)
                        .wrap()
                }))
                .child(install),
        )
}
