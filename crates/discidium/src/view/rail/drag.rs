use discidium_core::{RailDrop, RailKey, SessionId};
use rune::{DragPayload, El, PayloadHoverPhase, el};

use super::{GAP, Palette, RADIUS, SLOT, State, WIDTH};

struct Moving {
    session: SessionId,
    source: RailKey,
}

pub(super) fn source(button: El, source: RailKey) -> El {
    button
        .on_drag_payload(move |s: &State| {
            let client = s.client()?;
            client.online().then(|| {
                DragPayload::new(Moving {
                    session: client.session.id(),
                    source,
                })
            })
        })
        .drag_ghost_offset(32.0, 0.0)
        .on_payload_drag_end(|s: &mut State, _, _| {
            s.preview_rail_drop(None);
        })
}

#[derive(Clone, Copy)]
pub(super) enum Position {
    Top,
    Open { first: RailKey },
    Inside { folder: i64, last: bool },
}

impl Position {
    fn destination(self, source: RailKey, target: RailKey, y: f32) -> RailDrop {
        if let Self::Inside { folder, last } = self
            && (matches!(source, RailKey::Folder(_)) || (last && y >= SLOT))
        {
            return RailDrop::After(RailKey::Folder(folder));
        }
        if let (RailKey::Guild(_), RailKey::Folder(id)) = (source, target) {
            if (SLOT * 0.25..SLOT * 0.75).contains(&y) {
                return RailDrop::Into(id);
            }
            if y >= SLOT * 0.75
                && let Self::Open { first } = self
            {
                return RailDrop::Before(first);
            }
        }
        if y < SLOT * 0.5 {
            RailDrop::Before(target)
        } else {
            RailDrop::After(target)
        }
    }

    fn shows_after(self, slot: RailKey, after: RailKey) -> bool {
        match self {
            Self::Open { .. } => false,
            Self::Top => slot == after,
            Self::Inside { folder, last } => {
                slot == after || last && after == RailKey::Folder(folder)
            }
        }
    }
}

pub(super) fn target(
    slot: El,
    target: RailKey,
    position: Position,
    preview: Option<RailDrop>,
    p: &Palette,
) -> El {
    let slot = slot
        .hit_slop_xy(0.0, GAP * 0.5)
        .accepts_payload(move |s: &State, payload| {
            let Some(moving) = payload.downcast_ref::<Moving>() else {
                return false;
            };
            moving.source != target
                && !matches!(position, Position::Inside { folder, .. } if moving.source == RailKey::Folder(folder))
                && s.client().is_some_and(|c| c.online() && c.session.id() == moving.session)
        })
        .on_payload_hover(move |s: &mut State, hover, tx| {
            let destination = hover.point().and_then(|point| {
                let source = hover.downcast_ref::<Moving>()?.source;
                Some(position.destination(source, target, point.y))
            });
            if !s.preview_rail_drop(destination) && hover.phase() == PayloadHoverPhase::Over {
                tx.live_only();
            }
        })
        .on_payload_drop_as(move |s: &mut State, moving: &Moving, point, _| {
            let destination = position.destination(moving.source, target, point.y);
            s.move_rail_item(moving.source, destination);
        });
    let y = match preview {
        Some(RailDrop::Into(folder)) if target == RailKey::Folder(folder) => {
            return slot.child(
                el().key("rail-into")
                    .size(SLOT + 6.0, SLOT + 6.0)
                    .radius(RADIUS + 3.0)
                    .border(2.0, p.accent)
                    .absolute((WIDTH - SLOT) * 0.5 - 3.0, -3.0),
            );
        }
        Some(RailDrop::Before(key)) if key == target => -GAP * 0.5,
        Some(RailDrop::After(key)) if position.shows_after(target, key) => SLOT + GAP * 0.5,
        _ => return slot,
    };
    let width = if matches!(position, Position::Inside { .. })
        && !matches!(preview, Some(RailDrop::After(RailKey::Folder(_))))
    {
        SLOT - 8.0
    } else {
        SLOT + 10.0
    };
    slot.child(
        el().key("rail-insert")
            .size(width, 3.0)
            .radius(1.5)
            .fill(p.accent)
            .absolute((WIDTH - width) * 0.5, y - 1.5),
    )
}
