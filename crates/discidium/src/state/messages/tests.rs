use super::*;

#[test]
fn thread_names_end_at_a_whole_word() {
    assert_eq!(thread_name("  it crashes  "), "it crashes");
    let long = "it still says playing even though it stopped, the bottom part stopped, and so did the rest";
    assert_eq!(
        thread_name(long),
        "it still says playing even though it stopped, the bottom part stopped, and so..."
    );
    assert_eq!(
        thread_name(&"é".repeat(200)),
        format!("{}...", "é".repeat(80))
    );
}
