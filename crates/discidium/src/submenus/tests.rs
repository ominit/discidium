use super::*;

const CARD: [f32; 4] = [0.0, 0.0, 200.0, 120.0];
const BESIDE: [f32; 4] = [210.0, 0.0, 180.0, 300.0];

fn menus() -> Submenus {
    let mut menus = Submenus::new("root");
    menus.laid_out("root", CARD);
    menus.open("root", "status");
    menus.laid_out("status", BESIDE);
    menus
}

#[test]
fn opening_a_neighbour_closes_everything_below_it() {
    let mut menus = menus();
    menus.open("status", "idle");
    assert!(menus.is_open("status") && menus.is_open("idle"));
    assert!(menus.open("status", "invisible"));
    assert!(!menus.is_open("idle") && menus.is_open("invisible"));
    assert!(menus.open("root", "accounts"));
    assert!(!menus.is_open("status") && !menus.is_open("invisible"));
}

#[test]
fn opening_the_same_entry_again_keeps_its_submenus() {
    let mut menus = menus();
    menus.open("status", "idle");
    assert!(!menus.open("root", "status"));
    assert!(menus.is_open("idle"));
}

#[test]
fn closing_goes_one_level_at_a_time() {
    let mut menus = menus();
    menus.open("status", "idle");
    assert!(menus.close_last());
    assert!(menus.is_open("status") && !menus.is_open("idle"));
    assert!(menus.close_last());
    assert!(!menus.close_last());
}

#[test]
fn a_neighbour_waits_while_the_pointer_heads_for_the_submenu() {
    let mut menus = menus();
    menus.pointer_moved("root", [60.0, 20.0], 1.0);
    menus.pointer_moved("root", [100.0, 60.0], 1.05);
    assert!(matches!(
        menus.rest_on("root", Some("accounts"), 1.06),
        Rest::Wait(_)
    ));
    assert!(menus.is_open("status"));
    assert_eq!(menus.rest_on("root", Some("accounts"), 1.5), Rest::Changed);
    assert!(menus.is_open("accounts") && !menus.is_open("status"));
}

#[test]
fn moving_straight_down_switches_at_once() {
    let mut menus = menus();
    menus.pointer_moved("root", [100.0, 20.0], 1.0);
    menus.pointer_moved("root", [80.0, 60.0], 1.05);
    assert_eq!(menus.rest_on("root", None, 1.06), Rest::Changed);
    assert!(!menus.is_open("status"));
}
