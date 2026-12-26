use super::*;

#[test]
fn tiles_use_the_room_and_stay_inside_it() {
    for room in [(600.0, 400.0), (1_800.0, 700.0), (500.0, 900.0)] {
        for count in 1..=6_u16 {
            let (width, height) = largest_tile(usize::from(count), room);
            let fits = (1..=count).any(|columns| {
                let rows = count.div_ceil(columns);
                let needs =
                    |size: f32, parts: u16| size * f32::from(parts) + GAP * f32::from(parts - 1);
                needs(width, columns) <= room.0 && needs(height, rows) <= room.1
            });
            assert!(fits, "{count} tiles of {width} by {height} in {room:?}");
        }
    }
    assert_eq!(strip_tile(3, 384.0), (122.0, 68.0));
    assert_eq!(strip_tile(2, 900.0), STRIP);
    assert_eq!(strip_tile(40, 900.0).0, NARROWEST_STRIP);
    assert_eq!(largest_tile(1, (600.0, 400.0)), (600.0, 337.0));
    assert_eq!(largest_tile(2, (1_800.0, 400.0)), (711.0, 399.0));
    assert_eq!(largest_tile(30, (300.0, 100.0)), SMALLEST);
}
