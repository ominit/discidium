use super::*;

fn grid(folded: &[&str]) -> Grid<u32> {
    let section = |id: &str, items: Range<u32>| Section {
        id: id.to_owned(),
        title: id.to_owned(),
        face: Face::Picture(None),
        items: items.collect(),
    };
    let mut grid = Grid::new(3, 48.0);
    let folded = folded.iter().map(|id| (*id).to_owned()).collect();
    grid.show(vec![section("a", 0..4), section("b", 10..12)], &folded);
    grid
}

fn selected(grid: &Grid<u32>) -> u32 {
    *grid.item(grid.selected().unwrap()).unwrap()
}

#[test]
fn arrows_walk_through_rows_and_sections() {
    let mut grid = grid(&[]);
    let mut walk = |step| {
        grid.step(step);
        selected(&grid)
    };
    assert_eq!(walk(Step::Up), 0);
    assert_eq!(walk(Step::Right), 1);
    assert_eq!(walk(Step::Right), 2);
    assert_eq!(walk(Step::Down), 3, "a short row stops at its last item");
    assert_eq!(walk(Step::Right), 10);
    assert_eq!(walk(Step::Right), 11);
    assert_eq!(walk(Step::Right), 11, "the end stays put");
    assert_eq!(walk(Step::Up), 3);
    assert_eq!(walk(Step::Left), 2);
}

#[test]
fn a_folded_section_keeps_only_its_heading() {
    let open = grid(&[]);
    assert_eq!(open.rows.len(), 5);
    assert_eq!(open.offset_of("b"), Some(HEADING + 96.0 + SECTION_GAP));
    let mut folded = grid(&["a"]);
    assert_eq!(folded.rows.len(), 3);
    assert_eq!(folded.offset_of("b"), Some(HEADING));
    assert_eq!(selected(&folded), 10);
    assert!(folded.scrolled(&(1..3)));
    assert_eq!(folded.top_section().unwrap().id, "b");
    assert!(!folded.scrolled(&(1..3)));
}

#[test]
fn search_results_have_no_heading_and_keep_the_shortcuts() {
    let mut grid = grid(&[]);
    grid.show_found(vec![7, 8]);
    assert_eq!(grid.rows.len(), 1);
    assert_eq!(grid.shortcuts.len(), 2);
    assert_eq!(selected(&grid), 7);
}
