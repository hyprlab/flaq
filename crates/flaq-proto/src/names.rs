//! Names a server can be listed under on a Connect (docs/CONNECT.md#names):
//! `https://connect.example/ana`. Lower case letters, digits and single
//! hyphens, 3 to 32 of them, not starting or ending with a hyphen, and not
//! one of the words a Connect keeps for itself.

/// Words that are a Connect's own paths, or would mislead.
pub const RESERVED: &[&str] = &[
    "about",
    "abuse",
    "admin",
    "api",
    "app",
    "apps",
    "connect",
    "download",
    "flaq",
    "help",
    "invite",
    "join",
    "legal",
    "privacy",
    "relay",
    "security",
    "server",
    "servers",
    "settings",
    "static",
    "status",
    "support",
    "terms",
    "v1",
    "well-known",
    "www",
];

/// What is wrong with `name` as a name, for a person to read, or nothing.
pub fn problem(name: &str) -> Option<&'static str> {
    let ok_chars = name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
    if !(3..=32).contains(&name.len()) {
        Some("A name has 3 to 32 letters, digits or hyphens.")
    } else if !ok_chars {
        Some("A name has only lower-case letters, digits and hyphens.")
    } else if name.starts_with('-') || name.ends_with('-') || name.contains("--") {
        Some("A name can't start or end with a hyphen, or have two together.")
    } else if RESERVED.contains(&name) {
        Some("That name is kept for the Connect itself.")
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::problem;

    #[test]
    fn names_are_short_plain_words() {
        for good in ["ana", "anas-place", "team42"] {
            assert_eq!(problem(good), None, "{good}");
        }
        for bad in ["an", "Ana", "ana_b", "-ana", "ana-", "a--b", "admin", &"x".repeat(33)] {
            assert!(problem(bad).is_some(), "{bad}");
        }
    }
}
