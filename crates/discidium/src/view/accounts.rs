use rune::{Color, El, col, icon, row, text};

use super::controls::{
    Face, Tone, button, dialog, face, icon_button, marked_button, menu_divider, panel_header, tag,
};
use crate::format::initials;
use crate::icons;
use crate::palette::{BODY_STRONG, ENTRY, Palette, SMALL};
use crate::state::State;
use crate::state::accounts::KnownAccount;

const PICTURE: f32 = 24.0;

fn picture(s: &State, account: &KnownAccount, size: f32, p: &Palette) -> El {
    face(
        &Face {
            initials: &initials(&account.name),
            seed: account.seed,
            image: account.picture.as_deref().and_then(|url| s.images.get(url)),
            status: None,
        },
        size,
        p.popover,
        p,
    )
}

fn label(account: &KnownAccount) -> String {
    match &account.suffix {
        Some(suffix) => format!("{} · {suffix}", account.name),
        None => account.name.clone(),
    }
}

fn suffix(account: &KnownAccount, p: &Palette) -> Option<El> {
    account
        .suffix
        .as_ref()
        .map(|digits| text(format!("…{digits}")).font(SMALL).color(p.muted))
}

fn key(account: &KnownAccount) -> String {
    account
        .parked
        .map_or_else(|| "current".to_owned(), |index| index.to_string())
}

pub(super) fn entry(s: &State, account: &KnownAccount, p: &Palette) -> El {
    let current = account.parked.is_none();
    let mut line =
        super::profile::own::entry(&format!("account-{}", key(account)), &label(account), p)
            .role("menuitemradio")
            .checked(current)
            .child(picture(s, account, PICTURE, p))
            .child(
                text(account.name.as_str())
                    .font(ENTRY)
                    .color(p.text)
                    .truncate()
                    .shrink()
                    .min_w(0.0),
            );
    line = line.children(suffix(account, p));
    if account.bot {
        line = line.child(tag("APP", p.accent));
    }
    if current {
        line = line.child(check(p));
    }
    let revision = s.account_revision();
    let Some(index) = account.parked else {
        return line.on_press(|s: &mut State| s.close_user_card());
    };
    let pop_out = icon_button(
        format!("pop-out-account-{index}"),
        &format!("Open {} in a new window", label(account)),
        &icons::EXTERNAL,
        30.0,
        p,
    )
    .on_press(move |s: &mut State| {
        if s.account_revision() == revision {
            s.pop_out_account(index);
        }
    });
    row()
        .key(format!("account-row-{index}-{revision}"))
        .w_full()
        .center_y()
        .child(line.shrink().min_w(0.0).on_press(move |s: &mut State| {
            if s.account_revision() == revision {
                s.switch_account(index);
            }
        }))
        .child(pop_out)
}

fn check(p: &Palette) -> El {
    row()
        .size(16.0, 16.0)
        .radius(8.0)
        .center()
        .fill(p.accent)
        .child(icon(&icons::CHECK, 11.0).color(Color::WHITE))
}

fn line(s: &State, account: &KnownAccount, p: &Palette) -> El {
    let parked = account.parked;
    let revision = s.account_revision();
    let mut names = row().gap(6.0).center_y().child(
        text(account.name.as_str())
            .font(BODY_STRONG)
            .color(p.heading)
            .truncate()
            .shrink()
            .min_w(0.0),
    );
    names = names.children(suffix(account, p));
    if account.bot {
        names = names.child(tag("APP", p.accent));
    }
    row()
        .key(format!("manage-row-{}-{revision}", key(account)))
        .w_full()
        .py(8.0)
        .gap(12.0)
        .center_y()
        .child(picture(s, account, 40.0, p))
        .child(
            col().grow(1.0).shrink().min_w(0.0).child(names).children(
                parked
                    .is_none()
                    .then(|| text("In use").font(SMALL).color(p.muted)),
            ),
        )
        .child(
            button(
                format!("log-out-{}", key(account)),
                "Log out",
                Tone::Secondary,
                p,
            )
            .label(format!("Log out of {}", label(account)))
            .on_press(move |s: &mut State| {
                if s.account_revision() == revision {
                    s.log_out_of(parked);
                }
            }),
        )
}

pub(super) fn view(s: &State, p: &Palette) -> El {
    let accounts = s.accounts();
    let close = |s: &mut State| s.manage_accounts(false);
    let card = col()
        .w(440.0)
        .max_h(560.0)
        .child(panel_header(
            "Manage accounts",
            "close-accounts",
            "Close",
            p,
            close,
        ))
        .child(
            col()
                .key("accounts-list")
                .w_full()
                .shrink()
                .min_h(0.0)
                .px(16.0)
                .py(8.0)
                .scroll(rune::ScrollSpec::default())
                .children(accounts.iter().map(|account| line(s, account, p))),
        )
        .child(menu_divider(p))
        .child(
            row().w_full().px(16.0).pt(8.0).pb(16.0).child(
                marked_button(
                    "add-account",
                    "Add an account",
                    Some(&icons::ADD_PERSON),
                    Tone::Primary,
                    p,
                )
                .w_full()
                .on_press(|s: &mut State| s.add_account()),
            ),
        );
    dialog("accounts", "Manage accounts", p, close, card)
}
