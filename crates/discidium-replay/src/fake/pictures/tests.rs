use super::draw;

#[test]
fn pictures_stay_the_same_and_differ_by_person() {
    let ada = "cdn.discordapp.com/avatars/1001/a.png?size=96";
    assert_eq!(
        draw(ada),
        draw("cdn.discordapp.com/avatars/1001/a.png?size=256")
    );
    assert_ne!(
        draw(ada),
        draw("cdn.discordapp.com/avatars/1002/a.png?size=96")
    );
}

#[test]
fn banners_are_wide_and_the_rest_is_square() {
    assert!(draw("cdn.discordapp.com/banners/1/b.png").contains(r#"width="1024" height="410""#));
    for path in ["icons/1/a.png", "badge-icons/a.png", "app-assets/42/7.png"] {
        let drawn = draw(&format!("cdn.discordapp.com/{path}"));
        let square = drawn.contains(r#"width="256" height="256""#)
            || drawn.contains(r#"width="48" height="48""#);
        assert!(square, "{path}");
    }
}
