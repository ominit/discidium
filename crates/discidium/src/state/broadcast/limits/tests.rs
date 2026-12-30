use super::*;

#[test]
fn stream_limits_follow_the_plan_and_the_current_server() {
    for (plan, boost, fps, hd, source) in [
        (None, 0, 30, false, false),
        (Some(3), 0, 30, false, false),
        (Some(1), 0, 60, true, false),
        (Some(2), 0, 60, true, true),
        (None, 1, 60, false, false),
        (Some(3), 2, 60, true, false),
        (None, 3, 60, true, false),
    ] {
        let limits = Limits::new(plan, boost);
        assert!(limits.allows(Quality::default()));
        assert_eq!(limits.max_fps(), fps);
        assert_eq!(limits.resolution(Resolution::P1080), hd);
        assert_eq!(limits.resolution(Resolution::P1440), source);
        assert_eq!(limits.resolution(Resolution::Source), source);
    }
}
