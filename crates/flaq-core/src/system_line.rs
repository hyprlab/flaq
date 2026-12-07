//! Channel events in the reader's language. The server sends what happened,
//! `{"type": "renamed", "name": "plans"}`, and the sentence is made here, so
//! each person reads it in their own language (docs/API.md).

use crate::models::{Event, Message};

/// Stands in for the person's name while the sentence is made, so the app
/// can draw the name in bold wherever the language puts it.
const WHO: &str = "\u{1}";

/// The sentence around the person's name: what comes before it and after.
/// A line from before events, or an event this app doesn't know, shows the
/// server's English after the name. `me`: who is reading, for a call they missed.
pub fn sentence(m: &Message, channel: bool, me: i64) -> (String, String) {
    let call = m.event.as_ref().filter(|e| e.kind == "call").map(|e| call_words(e, m.user_id == Some(me), me));
    let made = call.or_else(|| m.event.as_ref().and_then(|e| words(e, channel)));
    let text = made.unwrap_or_else(|| format!("{WHO} {}", m.text));
    match text.split_once(WHO) {
        Some((before, after)) => (before.to_owned(), after.to_owned()),
        None => (String::new(), text),
    }
}

/// How long a call lasted, as Discord says it.
fn lasted(seconds: i64) -> String {
    match seconds {
        ..60 => tr!("a few seconds"),
        60..3600 => trn!("a minute", "{n} minutes", seconds / 60),
        _ => trn!("an hour", "{n} hours", seconds / 3600),
    }
}

fn call_words(e: &Event, started: bool, me: i64) -> String {
    let name = WHO;
    match e.seconds {
        None => tr!("{name} started a call.", name = name),
        Some(s) if started || e.joined.contains(&me) => {
            tr!("{name} started a call that lasted {duration}.", name = name, duration = lasted(s))
        }
        Some(s) => tr!("You missed a call from {name} that lasted {duration}.", name = name, duration = lasted(s)),
    }
}

fn words(e: &Event, channel: bool) -> Option<String> {
    let name = WHO;
    let value = e.value.replace(WHO, "");
    let cleared = value.is_empty();
    Some(match (e.kind.as_str(), channel) {
        // Translators: {name} is the person, drawn in bold, wherever it goes in the sentence.
        ("joined", _) => tr!("{name} joined", name = name),
        ("left", _) => tr!("{name} left", name = name),
        ("removed", _) => tr!("{name} was removed", name = name),
        // Translators: {channel} is the channel's new name, after the #.
        ("renamed", _) => tr!("{name} renamed the channel to #{channel}", name = name, channel = e.name),
        ("topic", true) if cleared => tr!("{name} cleared the channel topic", name = name),
        ("topic", true) => tr!("{name} set the channel topic: {topic}", name = name, topic = value),
        ("topic", false) if cleared => tr!("{name} cleared the conversation topic", name = name),
        ("topic", false) => tr!("{name} set the conversation topic: {topic}", name = name, topic = value),
        ("description", true) if cleared => tr!("{name} cleared the channel description", name = name),
        ("description", true) => {
            tr!("{name} set the channel description: {description}", name = name, description = value)
        }
        ("description", false) if cleared => tr!("{name} cleared the conversation description", name = name),
        ("description", false) => {
            tr!("{name} set the conversation description: {description}", name = name, description = value)
        }
        ("archived", _) => tr!("{name} archived the channel", name = name),
        ("unarchived", _) => tr!("{name} unarchived the channel", name = name),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_call_says_how_long_it_lasted_and_who_missed_it() {
        let call = |seconds, joined: Vec<i64>| Message {
            kind: "system".into(),
            user_id: Some(1),
            event: Some(Event { kind: "call".into(), seconds, joined, ..Event::default() }),
            ..Message::default()
        };
        assert_eq!(sentence(&call(None, vec![1]), false, 2).1, " started a call.");
        assert_eq!(sentence(&call(Some(300), vec![1, 2]), false, 2).1, " started a call that lasted 5 minutes.");
        assert_eq!(sentence(&call(Some(20), vec![1]), false, 1).1, " started a call that lasted a few seconds.");
        let missed = sentence(&call(Some(3700), vec![1]), false, 2);
        assert_eq!(missed, ("You missed a call from ".into(), " that lasted an hour.".into()));
    }

    fn line(kind: &str, name: &str, value: &str, text: &str) -> Message {
        let event = (!kind.is_empty()).then(|| Event {
            kind: kind.into(),
            name: name.into(),
            value: value.into(),
            ..Event::default()
        });
        Message { kind: "system".into(), text: text.into(), event, ..Message::default() }
    }

    #[test]
    fn each_event_reads_as_a_sentence_around_the_name() {
        let parts = |m: &Message, channel| sentence(m, channel, 0);
        assert_eq!(parts(&line("joined", "", "", "joined"), true), ("".into(), " joined".into()));
        assert_eq!(
            parts(&line("renamed", "plans", "", ""), true),
            ("".into(), " renamed the channel to #plans".into())
        );
        assert_eq!(
            parts(&line("topic", "", "Ship {name} on Friday", ""), false),
            ("".into(), " set the conversation topic: Ship {name} on Friday".into()),
            "what someone typed stays as typed"
        );
        assert_eq!(
            parts(&line("description", "", "", ""), true),
            ("".into(), " cleared the channel description".into())
        );
    }

    #[test]
    fn a_line_without_a_known_event_shows_the_servers_english() {
        assert_eq!(sentence(&line("", "", "", "waved"), true, 0), ("".into(), " waved".into()));
        assert_eq!(sentence(&line("danced", "", "", "danced"), true, 0), ("".into(), " danced".into()));
    }
}
