//! Whether a new message notifies its reader: Slack's rules, as every app
//! applies them (the server can't, since it can't read who a message names).

/// The conversation's own level, or the person's when it says "default".
pub fn level<'a>(person: &'a str, conversation: &'a str) -> &'a str {
    if conversation.is_empty() || conversation == "default" { person } else { conversation }
}

/// What the reader is to the message.
#[derive(Clone, Copy, Debug, Default)]
pub struct Seen {
    /// Mentioned by name.
    pub named: bool,
    /// Called on by @channel or @here.
    pub called: bool,
    /// A direct or group message, which counts as a mention.
    pub direct: bool,
    /// A thread reply not also sent to the conversation.
    pub reply: bool,
    /// A reply in a thread the reader takes part in.
    pub following: bool,
}

/// `level` is "all", "mentions" or "none"; `dnd`, notifications paused.
pub fn wanted(level: &str, muted: bool, dnd: bool, seen: Seen) -> bool {
    if dnd || level == "none" {
        return false;
    }
    if muted {
        return seen.named;
    }
    if seen.named || seen.called || seen.direct || seen.following {
        return true;
    }
    level == "all" && !seen.reply
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slacks_rules() {
        let plain = Seen::default();
        assert!(wanted("all", false, false, plain));
        assert!(!wanted("mentions", false, false, plain));
        assert!(wanted("mentions", false, false, Seen { direct: true, ..plain }));
        assert!(!wanted("all", false, false, Seen { reply: true, ..plain }));
        assert!(wanted("all", false, false, Seen { reply: true, following: true, ..plain }));
        assert!(!wanted("all", true, false, Seen { called: true, ..plain }));
        assert!(wanted("all", true, false, Seen { named: true, ..plain }));
        assert!(!wanted("all", false, true, Seen { named: true, ..plain }));
        assert!(!wanted("none", false, false, Seen { named: true, ..plain }));
        assert_eq!(level("mentions", "default"), "mentions");
        assert_eq!(level("mentions", "all"), "all");
    }
}
