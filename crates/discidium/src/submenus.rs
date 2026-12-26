use std::time::Duration;

use rune_headless::menu_aim::MenuAimTracker;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rest {
    Unchanged,
    Changed,
    Wait(Duration),
}

pub struct Submenus {
    root: &'static str,
    open: Vec<String>,
    aim: MenuAimTracker,
}

impl Submenus {
    pub fn new(root: &'static str) -> Self {
        Self {
            root,
            open: Vec::new(),
            aim: MenuAimTracker::new(),
        }
    }

    pub fn is_open(&self, entry: &str) -> bool {
        self.open.iter().any(|open| open == entry)
    }

    pub fn open(&mut self, menu: &str, entry: &str) -> bool {
        let depth = self.depth(menu);
        if self.open.get(depth).is_some_and(|open| open == entry) {
            return false;
        }
        self.open.truncate(depth);
        self.open.push(entry.to_owned());
        self.follow_aim();
        true
    }

    pub fn close(&mut self, entry: &str) -> bool {
        let Some(depth) = self.open.iter().position(|open| open == entry) else {
            return false;
        };
        self.open.truncate(depth);
        self.follow_aim();
        true
    }

    pub fn close_last(&mut self) -> bool {
        let closed = self.open.pop().is_some();
        self.follow_aim();
        closed
    }

    pub fn rest_on(&mut self, menu: &str, opens: Option<&str>, now: f64) -> Rest {
        let depth = self.depth(menu);
        if let Some(open) = self.open.get(depth)
            && Some(open.as_str()) != opens
        {
            if let Some(left) = self.aim.remaining_grace(menu, open, now) {
                return Rest::Wait(left);
            }
            if opens.is_none() {
                self.open.truncate(depth);
                self.follow_aim();
                return Rest::Changed;
            }
        }
        match opens {
            Some(entry) if self.open(menu, entry) => Rest::Changed,
            Some(_) | None => Rest::Unchanged,
        }
    }

    pub fn pointer_moved(&mut self, menu: &str, at: [f32; 2], now: f64) {
        let parent = self.open.iter().position(|open| open == menu).map(|depth| {
            depth
                .checked_sub(1)
                .and_then(|above| self.open.get(above))
                .map_or(self.root, String::as_str)
        });
        self.aim.record_pointer_move(menu, parent, at, now);
    }

    pub fn laid_out(&mut self, menu: &str, rect: [f32; 4]) {
        self.aim.record_layout(menu, rect);
    }

    fn depth(&self, menu: &str) -> usize {
        self.open
            .iter()
            .position(|open| open == menu)
            .map_or(0, |depth| depth + 1)
    }

    fn follow_aim(&mut self) {
        let menus = std::iter::once(self.root).chain(self.open.iter().map(String::as_str));
        for (depth, menu) in menus.enumerate() {
            self.aim
                .sync_open_submenu(menu, self.open.get(depth).map(String::as_str));
        }
    }
}

#[cfg(test)]
mod tests;
