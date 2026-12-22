use super::*;

#[test]
fn votes_change_the_right_answer() {
    let mut poll: Poll = serde_json::from_str(
        r#"{"question":{"text":"Tabs?"},"answers":[
            {"answer_id":1,"poll_media":{"text":"Yes"}},{"answer_id":2,"poll_media":{"text":"No"}}
        ],"allow_multiselect":false,"results":{"answer_counts":[{"id":1,"count":2,"me_voted":false}]}}"#,
    )
    .unwrap();
    poll.vote(1, true, false);
    poll.vote(2, true, true);
    assert_eq!((poll.votes(1), poll.votes(2)), ((3, false), (1, true)));
    assert_eq!(poll.my_votes(), [2]);
    poll.vote(2, false, true);
    assert_eq!(poll.votes(2), (0, false));
    assert!(!poll.is_finalized());
}
