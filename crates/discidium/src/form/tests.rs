use discidium_replay::Recording;

use super::*;

const GUILD: Option<GuildId> = Some(GuildId::new(2000));

fn fill(form: &mut Form, index: usize, text: &str) {
    form.fields.get_mut(index).unwrap().edit = TextEdit::new(text);
}

fn sample() -> Form {
    Form::modal(Arc::new(json!({
        "id": "77", "custom_id": "report", "title": "Report",
        "application": {"id": "9", "name": "Helper"},
        "components": [
            {"type": 10, "content": "Tell us more."},
            {"type": 1, "components": [
                {"type": 4, "custom_id": "why", "label": "Why", "style": 2},
            ]},
            {"type": 18, "label": "Who", "description": "Their name", "component":
                {"type": 5, "custom_id": "who", "required": false}},
            {"type": 18, "label": "Kind", "component": {
                "type": 3, "custom_id": "kind", "max_values": 2, "options": [
                    {"label": "Spam", "value": "spam"},
                    {"label": "Other", "value": "other", "default": true},
                ],
            }},
        ],
    })))
}

#[test]
fn a_modal_sends_back_the_layout_it_came_with() {
    let cache = crate::demo::cache(&Recording::demo());
    let mut form = sample();
    assert_eq!(form.notes, ["Tell us more."]);
    assert_eq!(form.answers(&cache, GUILD).unwrap_err(), "Why is required.");
    fill(&mut form, 0, "because");
    fill(&mut form, 1, "@Grace");
    form.choose(2, 0);
    let answers = form.answers(&cache, GUILD).unwrap();
    let Purpose::Modal { rows, .. } = &form.purpose else {
        panic!("not a modal");
    };
    assert_eq!(
        modal_components(rows, answers),
        [
            json!({"type": 1, "components": [
                {"type": 4, "custom_id": "why", "value": "because"},
            ]}),
            json!({"type": 18, "component":
                {"type": 5, "custom_id": "who", "values": ["1002"]}}),
            json!({"type": 18, "component":
                {"type": 3, "custom_id": "kind", "values": ["other", "spam"]}}),
        ]
    );
}

#[test]
fn names_that_match_nothing_are_explained() {
    let cache = crate::demo::cache(&Recording::demo());
    let mut form = sample();
    fill(&mut form, 0, "because");
    fill(&mut form, 1, "nobody");
    assert_eq!(
        form.answers(&cache, GUILD).unwrap_err(),
        "There's no person called nobody here."
    );
}

#[test]
fn text_is_checked_against_what_the_option_needs() {
    let cache = crate::demo::cache(&Recording::demo());
    let field = |text: &str| Field {
        name: "x".to_owned(),
        label: "Sides".to_owned(),
        hint: String::new(),
        required: true,
        input: Input::Unsupported,
        edit: TextEdit::new(text),
    };
    let parse = |kind, text: &str| field(text).parse(kind, text, &cache, GUILD);
    assert_eq!(parse(OptionKind::Integer, "6"), Ok(json!(6)));
    assert_eq!(
        parse(OptionKind::Integer, "6.5").unwrap_err(),
        "Sides needs a whole number."
    );
    assert_eq!(parse(OptionKind::Number, "6.5"), Ok(json!(6.5)));
    assert_eq!(parse(OptionKind::Channel, "#help"), Ok(json!("2102")));
    assert_eq!(
        parse(OptionKind::User, "<@123456789012345678>"),
        Ok(json!("123456789012345678"))
    );
}
