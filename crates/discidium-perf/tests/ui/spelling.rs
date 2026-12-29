use std::cell::Cell;

use rune::Key;

use crate::chat::Chat;

#[test]
fn type_with_spellcheck() {
    thread_local! {
        static CHECKED: Cell<usize> = const { Cell::new(0) };
    }
    let mut chat = Chat::open().unwrap();
    let _checker = rune::spell::with_test_misspelled(|text| {
        CHECKED.set(CHECKED.get().max(text.len()));
        text.match_indices("teh")
            .map(|(at, word)| (at, at + word.len()))
            .collect()
    });
    let draft = "I can reproduce teh error with `teh` in the input file. The preview updates when I save, but the sidebar still shows the old filename.\n";
    let typed = "Could you check teh last commit before we ship it?";
    chat.click("composer").unwrap();
    chat.press(Key::Text(draft.into()));
    chat.settle();
    CHECKED.set(0);

    chat.measure(u64::try_from(typed.len()).unwrap() + 8, |chat| {
        chat.type_text(typed);
    });
    let state = &chat.ui.state;
    let text = &state.client().unwrap().composer.text;
    assert_eq!(text, &format!("{draft}{typed}"));
    assert_eq!(CHECKED.get(), text.len());
    let start = text.find("`teh`").unwrap();
    assert_eq!(state.spelling.unchecked(text), vec![start..start + 5]);
}
