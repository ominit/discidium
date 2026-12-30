use super::*;

fn styled(rendered: &Rendered) -> Vec<(&str, Style)> {
    rendered
        .styles
        .iter()
        .map(|&(start, end, style)| (rendered.text.get(start..end).unwrap(), style))
        .collect()
}

#[test]
fn strips_markers_and_keeps_ranges() {
    let rendered = render("a **bold** and *it* plus `code` and __under__");
    assert_eq!(rendered.text, "a bold and it plus code and under");
    assert_eq!(
        styled(&rendered),
        [
            ("bold", Style::Bold),
            ("it", Style::Italic),
            ("code", Style::Code),
            ("under", Style::Underline),
        ]
    );
}

#[test]
fn nests_styles() {
    let rendered = render("**bold *both***");
    assert_eq!(rendered.text, "bold both");
    assert!(styled(&rendered).contains(&("both", Style::Italic)));
    assert!(styled(&rendered).contains(&("bold both", Style::Bold)));
}

#[test]
fn leaves_snake_case_and_lone_markers_alone() {
    assert_eq!(render("snake_case_name").text, "snake_case_name");
    assert_eq!(render("2 * 3 * 4").text, "2 * 3 * 4");
    assert_eq!(render("**").text, "**");
    assert!(render("snake_case_name").styles.is_empty());
}

#[test]
fn code_is_literal() {
    let rendered = render("```rust\nlet **x** = 1;\n```");
    assert_eq!(rendered.text, "let **x** = 1;");
    assert!(
        styled(&rendered)
            .iter()
            .all(|(_, style)| matches!(style, Style::Code | Style::Syntax(_)))
    );

    assert_eq!(render("`*not italic*`").text, "*not italic*");
}

#[test]
fn finds_links_and_spoilers() {
    let rendered = render("see https://example.com/a_b_c now ||secret||");
    assert_eq!(rendered.text, "see https://example.com/a_b_c now secret");
    assert_eq!(
        styled(&rendered),
        [
            ("https://example.com/a_b_c", Style::Link),
            ("secret", Style::Spoiler),
        ]
    );
}

#[test]
fn handles_unicode() {
    let rendered = render("héllo **wörld** 👋");
    assert_eq!(rendered.text, "héllo wörld 👋");
    assert_eq!(styled(&rendered), [("wörld", Style::Bold)]);
}

#[test]
fn custom_emoji_keep_their_name_and_remember_where_they_are() {
    let rendered = render("nice <:party:42> **<a:dance:7>** <:bad name:1> `<:raw:3>`");
    assert_eq!(rendered.text, "nice :party: :dance: <:bad name:1> <:raw:3>");
    let emojis: Vec<(&str, u64, bool)> = rendered
        .emojis
        .iter()
        .map(|(start, end, emoji)| {
            (
                rendered.text.get(*start..*end).unwrap(),
                emoji.id,
                emoji.animated,
            )
        })
        .collect();
    assert_eq!(emojis, [(":party:", 42, false), (":dance:", 7, true)]);
    assert!(!rendered.only_emoji());
    assert!(render(" <:a:1> <:b:2> ").only_emoji());
    assert!(!render("hello").only_emoji());
}

#[test]
fn mentions_become_pills_except_inside_code() {
    let names = Names {
        user: &|_| Some("ada".to_owned()),
        channel: &|_| Some("general".to_owned()),
        role: &|_| None,
        color: &|mentioned| matches!(mentioned, crate::format::Mentioned::Person(_)).then_some(7),
        avatar: &|_| None,
        today: None,
    };
    let rendered = render_with(
        "hey <@1> see <#2> but `<@1>` and <https://example.com/x>",
        &names,
    );
    assert_eq!(
        rendered.text,
        "hey @ada see #general but <@1> and https://example.com/x"
    );
    assert_eq!(
        styled(&rendered),
        [
            ("@ada", Style::PersonMention(Some(7))),
            ("#general", Style::Mention(None)),
            ("<@1>", Style::Code),
            ("https://example.com/x", Style::Link),
        ]
    );
    let channel: Vec<_> = rendered
        .channels
        .iter()
        .map(|&(start, end, id)| (rendered.text.get(start..end), id.get()))
        .collect();
    assert_eq!(channel, [(Some("#general"), 2)]);
}

#[test]
fn reads_quotes_headings_subtext_and_lists() {
    let rendered =
        render("# Title\n> quoted **bold**\n- one\n* two\n-# small print\nplain # not a heading");
    assert_eq!(
        rendered.text,
        "Title\nquoted bold\n• one\n• two\nsmall print\nplain # not a heading"
    );
    let found = styled(&rendered);
    assert!(found.contains(&("Title", Style::Heading(1))));
    let blocks: Vec<(Option<Block>, String)> = rendered
        .pieces()
        .into_iter()
        .map(|piece| (piece.block, piece.body.text))
        .collect();
    assert_eq!(
        blocks,
        [
            (None, "Title".to_owned()),
            (Some(Block::Quote), "quoted bold".to_owned()),
            (
                None,
                "• one\n• two\nsmall print\nplain # not a heading".to_owned()
            ),
        ]
    );
    assert!(found.contains(&("bold", Style::Bold)));
    assert!(found.contains(&("small print", Style::Subtext)));

    let all = render(">>> first\nsecond");
    assert_eq!(all.text, "first\nsecond");
    assert_eq!(all.blocks, [(0, 12, Block::Quote)]);

    let code = render("```\n# not a heading\n```\n## after");
    assert_eq!(code.text, "# not a heading\nafter");
    assert!(styled(&code).contains(&("after", Style::Heading(2))));
}

#[test]
fn code_blocks_keep_their_highlighting_when_split_out() {
    let rendered = render("look:\n```rust\nlet x = 1;\n```\n**done**");
    let pieces = rendered.pieces();
    let shape: Vec<(Option<Block>, &str)> = pieces
        .iter()
        .map(|piece| (piece.block, piece.body.text.as_str()))
        .collect();
    assert_eq!(
        shape,
        [
            (None, "look:"),
            (Some(Block::Code), "let x = 1;"),
            (None, "done"),
        ]
    );
    assert!(styled(&pieces[1].body).contains(&("let ", Style::Syntax(Syntax::Keyword))));
    assert_eq!(styled(&pieces[2].body), [("done", Style::Bold)]);
}

#[test]
fn masked_links_point_at_their_target() {
    let rendered = render("see [the **docs**](https://example.com/docs) or [x](javascript:bad)");
    assert_eq!(rendered.text, "see the docs or [x](javascript:bad)");
    let (start, end, _) = *rendered
        .styles
        .iter()
        .find(|(_, _, style)| *style == Style::Link)
        .unwrap();
    assert_eq!(rendered.text.get(start..end), Some("the docs"));
    assert_eq!(
        rendered.link_target(start, end),
        Some("https://example.com/docs")
    );
    assert!(styled(&rendered).contains(&("docs", Style::Bold)));
}

#[test]
fn animated_emoji_load_as_gifs() {
    assert!(
        Emoji::parse("a:dance:7")
            .unwrap()
            .url()
            .ends_with("/7.gif?size=48")
    );
    assert!(
        Emoji::parse(":wave:8")
            .unwrap()
            .url()
            .ends_with("/8.png?size=48")
    );
}

#[test]
fn unfinished_syntax_does_not_carry_into_the_next_message() {
    let first = render("```rust\n/* unfinished\n```");
    assert!(styled(&first).contains(&("/* unfinished", Style::Syntax(Syntax::Comment))));
    let next = render("```rust\nlet x = 1;\n```");
    assert!(styled(&next).contains(&("let ", Style::Syntax(Syntax::Keyword))));
}

#[test]
fn highlights_code_blocks_with_a_language() {
    let rendered = render("```rust\nfn main() { let x = \"hi\"; }\n```");
    assert_eq!(rendered.text, "fn main() { let x = \"hi\"; }");
    let found = styled(&rendered);
    assert!(
        found.contains(&("main", Style::Syntax(Syntax::Function))),
        "{found:?}"
    );
    assert!(
        found.contains(&("\"hi\"", Style::Syntax(Syntax::String))),
        "{found:?}"
    );
    let plain = render("```\nfn main() {}\n```");
    assert!(
        styled(&plain)
            .iter()
            .all(|(_, style)| *style == Style::Code)
    );
}

#[test]
fn masked_links_keep_parentheses_and_never_disguise_urls() {
    let rendered = render("[Rust](https://en.wikipedia.org/wiki/Rust_(language)) ok");
    assert_eq!(rendered.text, "Rust ok");
    let (start, end, _) = *rendered.styles.first().unwrap();
    assert_eq!(
        rendered.link_target(start, end),
        Some("https://en.wikipedia.org/wiki/Rust_(language)")
    );
    let disguised = render("[https://good.example](https://evil.example)");
    assert!(disguised.targets.is_empty());
    assert!(disguised.text.contains("https://evil.example"));
}

#[test]
fn channel_mentions_keep_their_place_when_split_out() {
    let rendered = render("before\n> see <#2>\nafter <#3>");
    let found: Vec<(String, u64)> = rendered
        .pieces()
        .iter()
        .flat_map(|piece| {
            piece.body.channels.iter().map(|&(start, end, id)| {
                let shown = piece.body.text.get(start..end).unwrap();
                (shown.to_owned(), id.get())
            })
        })
        .collect();
    assert_eq!(
        found,
        [
            ("#unknown-channel".to_owned(), 2),
            ("#unknown-channel".to_owned(), 3),
        ]
    );
}
