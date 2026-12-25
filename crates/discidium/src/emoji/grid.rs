use std::collections::BTreeSet;
use std::ops::Range;

use rune::Icon;

pub const HEADING: f32 = 32.0;
const SECTION_GAP: f32 = 12.0;

#[derive(Clone, Debug)]
pub enum Face {
    Icon(&'static Icon),
    Server { name: String, icon: Option<String> },
    Picture(Option<String>),
}

#[derive(Clone, Debug)]
pub struct Section<T> {
    pub id: String,
    pub title: String,
    pub face: Face,
    pub items: Vec<T>,
}

#[derive(Clone, Debug)]
pub struct Shortcut {
    pub id: String,
    pub title: String,
    pub face: Face,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct At {
    pub section: usize,
    pub item: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row {
    Heading { section: usize, folded: bool },
    Items { first: At, last: bool },
}

impl Row {
    pub const fn section(self) -> usize {
        match self {
            Self::Heading { section, .. } => section,
            Self::Items { first, .. } => first.section,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Left,
    Right,
    Up,
    Down,
}

#[derive(Debug)]
pub struct Grid<T> {
    pub columns: usize,
    pub cell: f32,
    pub sections: Vec<Section<T>>,
    pub rows: Vec<Row>,
    pub shortcuts: Vec<Shortcut>,
    pub revision: u64,
    selected: Option<At>,
    top: usize,
}

impl<T> Grid<T> {
    pub const fn new(columns: usize, cell: f32) -> Self {
        Self {
            columns,
            cell,
            sections: Vec::new(),
            rows: Vec::new(),
            shortcuts: Vec::new(),
            revision: 0,
            selected: None,
            top: 0,
        }
    }

    pub fn show(&mut self, sections: Vec<Section<T>>, folded: &BTreeSet<String>) {
        self.shortcuts = sections
            .iter()
            .map(|section| Shortcut {
                id: section.id.clone(),
                title: section.title.clone(),
                face: section.face.clone(),
            })
            .collect();
        self.sections = sections;
        self.lay_out(folded);
    }

    pub fn show_found(&mut self, items: Vec<T>) {
        self.sections = vec![Section {
            id: "found".to_owned(),
            title: String::new(),
            face: Face::Picture(None),
            items,
        }];
        self.lay_out(&BTreeSet::new());
    }

    pub fn lay_out(&mut self, folded: &BTreeSet<String>) {
        self.rows.clear();
        for (index, section) in self.sections.iter().enumerate() {
            let folded = folded.contains(&section.id);
            if !section.title.is_empty() {
                self.rows.push(Row::Heading {
                    section: index,
                    folded,
                });
            }
            if folded {
                continue;
            }
            let count = section.items.len();
            self.rows
                .extend((0..count).step_by(self.columns).map(|item| Row::Items {
                    first: At {
                        section: index,
                        item,
                    },
                    last: item + self.columns >= count,
                }));
        }
        self.revision = self.revision.wrapping_add(1);
        self.selected = None;
        self.top = 0;
    }

    pub fn item(&self, at: At) -> Option<&T> {
        self.sections.get(at.section)?.items.get(at.item)
    }

    pub fn row_items(&self, first: At) -> impl Iterator<Item = (At, &T)> {
        self.sections
            .get(first.section)
            .into_iter()
            .flat_map(|section| section.items.iter().enumerate())
            .skip(first.item)
            .take(self.columns)
            .map(move |(item, value)| (At { item, ..first }, value))
    }

    pub fn row_key(&self, index: usize) -> String {
        let id = |section: usize| {
            self.sections
                .get(section)
                .map_or("", |section| section.id.as_str())
        };
        match self.rows.get(index) {
            Some(Row::Heading { section, .. }) => format!("heading-{}", id(*section)),
            Some(Row::Items { first, .. }) => format!("row-{}-{}", id(first.section), first.item),
            None => format!("row-{index}"),
        }
    }

    pub fn row_height(&self, index: usize) -> f32 {
        match self.rows.get(index) {
            Some(Row::Heading { .. }) => HEADING,
            Some(Row::Items { last, .. }) => self.cell + if *last { SECTION_GAP } else { 0.0 },
            None => 0.0,
        }
    }

    pub fn offset_of(&self, id: &str) -> Option<f32> {
        let section = self.sections.iter().position(|section| section.id == id)?;
        let row = self.rows.iter().position(|row| row.section() == section)?;
        Some((0..row).map(|index| self.row_height(index)).sum())
    }

    pub fn selected(&self) -> Option<At> {
        self.selected.or_else(|| {
            self.rows.iter().find_map(|row| match row {
                Row::Items { first, .. } => Some(*first),
                Row::Heading { .. } => None,
            })
        })
    }

    pub fn select(&mut self, at: At) {
        self.selected = Some(at);
    }

    pub fn top_section(&self) -> Option<&Section<T>> {
        self.sections.get(self.top)
    }

    pub fn scrolled(&mut self, visible: &Range<usize>) -> bool {
        let Some(row) = self.rows.get(visible.start) else {
            return false;
        };
        std::mem::replace(&mut self.top, row.section()) != row.section()
    }

    pub fn step(&mut self, step: Step) -> Option<String> {
        let at = self.selected()?;
        let lines: Vec<(usize, At)> = self
            .rows
            .iter()
            .enumerate()
            .filter_map(|(index, row)| match row {
                Row::Items { first, .. } => Some((index, *first)),
                Row::Heading { .. } => None,
            })
            .collect();
        let line = lines.iter().position(|(_, first)| {
            first.section == at.section
                && (first.item..first.item + self.columns).contains(&at.item)
        })?;
        let column = at.item % self.columns;
        let (line, column) = match step {
            Step::Up => (line.checked_sub(1)?, column),
            Step::Down => (line + 1, column),
            Step::Left => match column.checked_sub(1) {
                Some(column) => (line, column),
                None => (line.checked_sub(1)?, self.columns),
            },
            Step::Right => {
                let next = At {
                    item: at.item + 1,
                    ..at
                };
                if column + 1 < self.columns && self.item(next).is_some() {
                    (line, column + 1)
                } else {
                    (line + 1, 0)
                }
            }
        };
        let (row, first) = *lines.get(line)?;
        let (at, _) = self.row_items(first).take(column + 1).last()?;
        self.selected = Some(at);
        Some(self.row_key(row))
    }
}

#[cfg(test)]
mod tests;
