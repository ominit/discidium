use super::*;

fn index() -> Value {
    json!({
        "applications": [{"id": "9", "name": "Helper"}],
        "application_commands": [
            {
                "id": "1", "application_id": "9", "version": "11", "type": 1, "name": "roll",
                "description": "Roll dice",
                "options": [
                    {"type": 4, "name": "sides", "description": "How many", "required": true},
                    {"type": 3, "name": "style", "description": "Look", "choices": [
                        {"name": "Plain", "value": "plain"},
                    ]},
                ],
            },
            {
                "id": "2", "application_id": "9", "version": "12", "type": 1, "name": "tag",
                "description": "Tags",
                "options": [
                    {"type": 1, "name": "show", "description": "Show one", "options": []},
                    {"type": 2, "name": "admin", "description": "Manage", "options": [
                        {"type": 1, "name": "drop", "description": "Delete one", "options": [
                            {"type": 3, "name": "name", "description": "Which"},
                        ]},
                    ]},
                ],
            },
            {"id": "3", "application_id": "9", "type": 3, "name": "Quote", "description": ""},
            {
                "id": "4", "application_id": "9", "type": 1, "name": "secret", "description": "",
                "permissions": {"user": false},
            },
        ],
    })
}

#[test]
fn subcommands_become_commands_of_their_own() {
    let commands = read_index(&index());
    let names: Vec<&str> = commands
        .iter()
        .map(|command| command.name.as_str())
        .collect();
    assert_eq!(names, ["roll", "tag show", "tag admin drop"]);
    assert!(commands.iter().all(|command| command.app == "Helper"));
    assert_eq!(commands[0].options[1].choices.len(), 1);
}

#[test]
fn values_go_inside_the_chosen_subcommand() {
    let commands = read_index(&index());
    let data = commands[2].data(&[("name".to_owned(), json!("faq"))]);
    assert_eq!(data["id"], "2");
    assert_eq!(data["name"], "tag");
    assert_eq!(data["application_command"]["version"], "12");
    assert_eq!(
        data["options"],
        json!([{"type": 2, "name": "admin", "options": [
            {"type": 1, "name": "drop", "options": [
                {"type": 3, "name": "name", "value": "faq"},
            ]},
        ]}])
    );
}
