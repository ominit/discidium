use discidium_core::NewPoll;
use discidium_core::model::ReactionEmoji;

use super::password_login::focused;
use super::*;
use crate::emoji::Choice;
use crate::unsent::{SavedPoll, SavedText};

pub const DURATIONS: [(u32, &str); 7] = [
    (1, "1 hour"),
    (4, "4 hours"),
    (8, "8 hours"),
    (24, "24 hours"),
    (72, "3 days"),
    (168, "1 week"),
    (336, "2 weeks"),
];
pub const MOST_ANSWERS: usize = 10;
pub const FEWEST_ANSWERS: usize = 2;
const LONGEST_QUESTION: usize = 300;
const LONGEST_ANSWER: usize = 55;

pub struct Answer {
    pub id: u64,
    pub text: TextEdit,
    pub emoji: Option<Choice>,
}

pub struct PollDraft {
    pub channel: ChannelId,
    pub question: TextEdit,
    pub answers: Vec<Answer>,
    pub hours: u32,
    pub several: bool,
    pub sending: bool,
    pub error: Option<String>,
    next: u64,
}

impl PollDraft {
    fn empty(channel: ChannelId) -> Self {
        Self {
            channel,
            question: focused(TextEdit::new("")),
            answers: Vec::new(),
            hours: 24,
            several: false,
            sending: false,
            error: None,
            next: 0,
        }
    }

    fn new(channel: ChannelId) -> Self {
        let mut draft = Self::empty(channel);
        for _ in 0..FEWEST_ANSWERS {
            draft.add_answer();
        }
        draft
    }

    fn add_answer(&mut self) {
        if self.answers.len() < MOST_ANSWERS {
            self.answers.push(Answer {
                id: self.next,
                text: TextEdit::new(""),
                emoji: None,
            });
            self.next += 1;
        }
    }

    pub(super) fn save(&self) -> SavedPoll {
        let answers = self.answers.iter();
        SavedPoll {
            question: SavedText::of(&self.question),
            answers: answers
                .map(|answer| (SavedText::of(&answer.text), answer.emoji.clone()))
                .collect(),
            hours: self.hours,
            several: self.several,
        }
    }

    pub(super) fn restore(channel: ChannelId, saved: SavedPoll) -> Self {
        let answers = (0..).zip(saved.answers).map(|(id, (text, emoji))| Answer {
            id,
            text: text.open(),
            emoji,
        });
        let answers: Vec<Answer> = answers.collect();
        Self {
            question: focused(saved.question.open()),
            next: answers.last().map_or(0, |answer| answer.id + 1),
            answers,
            hours: saved.hours,
            several: saved.several,
            ..Self::empty(channel)
        }
    }

    fn finished(&self) -> Result<NewPoll, String> {
        let question = self.question.text.trim();
        if question.is_empty() {
            return Err("Write a question first.".to_owned());
        }
        if question.chars().count() > LONGEST_QUESTION {
            return Err(format!(
                "The question can have at most {LONGEST_QUESTION} characters."
            ));
        }
        let answers: Vec<(String, Option<ReactionEmoji>)> = self
            .answers
            .iter()
            .filter(|answer| !answer.text.text.trim().is_empty())
            .map(|answer| {
                let emoji = answer.emoji.as_ref().map(|choice| choice.emoji.clone());
                (answer.text.text.trim().to_owned(), emoji)
            })
            .collect();
        if answers.len() < FEWEST_ANSWERS {
            return Err(format!("Write at least {FEWEST_ANSWERS} answers."));
        }
        if answers
            .iter()
            .any(|(text, _)| text.chars().count() > LONGEST_ANSWER)
        {
            return Err(format!(
                "Each answer can have at most {LONGEST_ANSWER} characters."
            ));
        }
        Ok(NewPoll {
            question: question.to_owned(),
            answers,
            hours: self.hours,
            several: self.several,
        })
    }
}

impl ClientScreen {
    pub(super) fn put_down_poll(&mut self) -> bool {
        let Some(mut poll) = self.poll.take() else {
            return false;
        };
        if poll.save().is_written() {
            for answer in &mut poll.answers {
                answer.text.focused = false;
            }
            poll.question.focused = true;
            self.polls.insert(poll.channel, poll);
        }
        true
    }
}

impl State {
    fn poll_mut(&mut self) -> Option<&mut PollDraft> {
        self.client_mut()?.poll.as_mut()
    }

    pub fn open_attach(&mut self, tx: &mut Tx) {
        let polls = self
            .client()
            .and_then(|client| client.snapshot.channel.as_ref())
            .is_some_and(|channel| channel.can_poll);
        if !polls {
            self.choose_files(tx);
        } else if let Some(client) = self.client_mut() {
            client.attach_menu = true;
        }
    }

    pub fn close_attach(&mut self) {
        if let Some(client) = self.client_mut() {
            client.attach_menu = false;
        }
    }

    pub fn open_poll(&mut self) {
        if let Some(client) = self.client_mut()
            && let Some(channel) = client.channel
        {
            client.attach_menu = false;
            client.composer.focused = false;
            let kept = client.polls.remove(&channel);
            client.poll = Some(kept.unwrap_or_else(|| PollDraft::new(channel)));
        }
    }

    pub fn close_poll(&mut self) {
        if let Some(client) = self.client_mut() {
            client.put_down_poll();
            client.composer.focused = true;
        }
    }

    pub fn poll_question(&mut self) -> &mut TextEdit {
        match &mut self.screen {
            Screen::Client(client) => match &mut client.poll {
                Some(poll) => &mut poll.question,
                None => &mut self.scratch,
            },
            Screen::Starting | Screen::Login(_) => &mut self.scratch,
        }
    }

    pub fn poll_answer(&mut self, id: u64) -> &mut TextEdit {
        let draft = match &mut self.screen {
            Screen::Client(client) => client.poll.as_mut(),
            Screen::Starting | Screen::Login(_) => None,
        };
        let answer = draft.and_then(|poll| poll.answers.iter_mut().find(|answer| answer.id == id));
        match answer {
            Some(answer) => &mut answer.text,
            None => &mut self.scratch,
        }
    }

    pub fn add_poll_answer(&mut self) {
        if let Some(poll) = self.poll_mut() {
            poll.add_answer();
            if let Some(answer) = poll.answers.last_mut() {
                answer.text.focused = true;
            }
        }
    }

    pub fn remove_poll_answer(&mut self, id: u64) {
        if let Some(poll) = self.poll_mut()
            && poll.answers.len() > FEWEST_ANSWERS
        {
            poll.answers.retain(|answer| answer.id != id);
        }
    }

    pub fn choose_poll_emoji(&mut self, id: u64, spot: Spot) {
        let habits = self.settings.picker.clone();
        if let Some(client) = self.client_mut() {
            client.spot = spot;
            client.open_emoji(Purpose::Answer(id), habits);
            client.session.load_emoji_uses();
        }
    }

    pub(super) fn set_poll_emoji(&mut self, id: u64, choice: Choice) {
        if let Some(poll) = self.poll_mut()
            && let Some(answer) = poll.answers.iter_mut().find(|answer| answer.id == id)
        {
            answer.emoji = Some(choice);
            answer.text.focused = true;
        }
    }

    pub fn set_poll_hours(&mut self, hours: u32) {
        if let Some(poll) = self.poll_mut() {
            poll.hours = hours;
        }
    }

    pub fn toggle_poll_several(&mut self) {
        if let Some(poll) = self.poll_mut() {
            poll.several = !poll.several;
        }
    }

    pub fn send_poll(&mut self) {
        if !self.can_submit() {
            return;
        }
        let Some(client) = self.client_mut() else {
            return;
        };
        let Some(poll) = client.poll.as_mut().filter(|poll| !poll.sending) else {
            return;
        };
        match poll.finished() {
            Ok(finished) => {
                poll.sending = true;
                poll.error = None;
                client.session.send_poll(poll.channel, &finished);
            }
            Err(error) => poll.error = Some(error),
        }
    }

    pub(super) fn poll_sent(&mut self, problem: Option<String>) {
        let Some(client) = self.client_mut() else {
            return;
        };
        let Some(problem) = problem else {
            client.polls.retain(|_, poll| !poll.sending);
            if client.poll.take_if(|poll| poll.sending).is_some() {
                client.composer.focused = true;
                client.jump = Some(Jump::Newest);
            }
            return;
        };
        let shown = client.poll.as_ref().is_some_and(|poll| poll.sending);
        let polls = client.poll.iter_mut().chain(client.polls.values_mut());
        for poll in polls.filter(|poll| poll.sending) {
            poll.sending = false;
            poll.error = Some(problem.clone());
        }
        if !shown {
            self.notify_problem(format!("Couldn't send the poll: {problem}"));
        }
    }

    pub fn end_poll(&mut self, message: MessageId) {
        if let Some(client) = self.client_mut() {
            client.menu = None;
            client.confirm = Some(Confirm::EndPoll(message));
        }
    }
}
