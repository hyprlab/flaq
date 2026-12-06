//! The app's keyboard shortcuts, as Discord's Keybinds settings have them:
//! each action has a key of its own by default, which App settings >
//! Keybinds changes by pressing the new one, kept on this computer. A key is
//! written as its modifiers then the key: "ctrl-shift-u".

use std::collections::BTreeMap;

use gpui_kit::Keystroke;

/// (action, its key by default, what it does: marked for translation).
pub const ACTIONS: [(&str, &str, &str); 12] = [
    ("switcher", "ctrl-k", tr_noop!("Find or start a conversation")),
    ("shortcuts", "ctrl-/", tr_noop!("The sheet of shortcuts")),
    ("previous", "alt-up", tr_noop!("The conversation above")),
    ("next", "alt-down", tr_noop!("The conversation below")),
    ("previous_unread", "alt-shift-up", tr_noop!("The unread conversation above")),
    ("next_unread", "alt-shift-down", tr_noop!("The unread conversation below")),
    ("inbox", "ctrl-i", tr_noop!("Open the Inbox")),
    ("search", "ctrl-f", tr_noop!("Search")),
    ("member_list", "ctrl-u", tr_noop!("Show or hide the member list")),
    ("toggle_mute", "ctrl-shift-m", tr_noop!("Toggle Mute")),
    ("toggle_deafen", "ctrl-shift-d", tr_noop!("Toggle Deafen")),
    ("push_to_talk", "ctrl-`", tr_noop!("Push to Talk, while Flaq is in front")),
];

/// A keystroke as a key's name: "ctrl-alt-shift-x".
pub fn combo(k: &Keystroke) -> String {
    let m = k.modifiers;
    let mut out = String::new();
    for (on, name) in [(m.control, "ctrl-"), (m.alt, "alt-"), (m.shift, "shift-"), (m.platform, "super-")] {
        if on {
            out.push_str(name);
        }
    }
    out.push_str(&k.key);
    out
}

/// The key an action has now.
pub fn key_of<'a>(chosen: &'a BTreeMap<String, String>, action: &str) -> &'a str {
    chosen
        .get(action)
        .map(String::as_str)
        .unwrap_or_else(|| ACTIONS.iter().find(|(a, _, _)| *a == action).map_or("", |(_, key, _)| key))
}

/// Which action a key does, if any.
pub fn action_of(chosen: &BTreeMap<String, String>, combo: &str) -> Option<&'static str> {
    ACTIONS.iter().map(|(a, _, _)| *a).find(|a| key_of(chosen, a) == combo)
}

/// A key as people read it: "Ctrl+Shift+U".
pub fn shown(combo: &str) -> String {
    combo
        .split('-')
        .map(|part| match part {
            "ctrl" => "Ctrl".to_owned(),
            "alt" => "Alt".to_owned(),
            "shift" => "Shift".to_owned(),
            "super" => "Super".to_owned(),
            "up" => "Up".to_owned(),
            "down" => "Down".to_owned(),
            other => other.to_uppercase(),
        })
        .collect::<Vec<_>>()
        .join("+")
}

/// Whether a keystroke can be a shortcut: a modifier and a key, not a modifier alone.
pub fn usable(k: &Keystroke) -> bool {
    let m = k.modifiers;
    (m.control || m.alt || m.platform) && !matches!(k.key.as_str(), "control" | "alt" | "shift" | "platform" | "")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_and_changes() {
        let mut chosen = BTreeMap::new();
        assert_eq!(action_of(&chosen, "ctrl-k"), Some("switcher"));
        chosen.insert("switcher".into(), "ctrl-shift-p".into());
        assert_eq!(action_of(&chosen, "ctrl-k"), None);
        assert_eq!(action_of(&chosen, "ctrl-shift-p"), Some("switcher"));
        assert_eq!(shown("ctrl-shift-u"), "Ctrl+Shift+U");
    }
}
