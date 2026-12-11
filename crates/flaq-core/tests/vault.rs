//! The vault keeps one session per server, and takes over the single
//! session.json of the versions before there could be several. Its own
//! test binary, since it points the config directory somewhere else.

use flaq_core::session::Saved;
use flaq_core::vault;

fn saved(server: &str, token: &str) -> Saved {
    Saved {
        server: server.into(),
        token: token.into(),
        user_id: 1,
        keys_version: 1,
        ecdh: String::new(),
        sign: String::new(),
        kem: None,
        via: None,
        server_id: None,
        home: None,
        expires_at: None,
    }
}

#[test]
fn sessions_are_kept_per_server_and_the_old_file_is_taken_over() {
    let home = std::env::temp_dir().join(format!("flaq-vault-{}", std::process::id()));
    let dir = home.join("flaq");
    std::fs::create_dir_all(&dir).unwrap();
    // FLAQ_CONFIG_DIR, not XDG_CONFIG_HOME, which Windows doesn't follow.
    // SAFETY: this binary's only test, so no other thread reads the environment.
    unsafe { std::env::set_var("FLAQ_CONFIG_DIR", &dir) };
    std::fs::write(dir.join("session.json"), serde_json::to_vec(&saved("https://a.example", "t1")).unwrap()).unwrap();

    let mut accounts = vault::load();
    assert_eq!(accounts.active.as_deref(), Some("https://a.example"));
    assert!(!dir.join("session.json").exists() && dir.join("accounts.json").exists());

    accounts.put(saved("https://b.example", "t2"));
    accounts.put(saved("https://a.example", "t3")); // signed in again: same place, new session
    let servers: Vec<_> = accounts.sessions.iter().map(|s| (s.server.as_str(), s.token.as_str())).collect();
    assert_eq!(servers, [("https://a.example", "t3"), ("https://b.example", "t2")]);
    assert_eq!(accounts.active.as_deref(), Some("https://a.example"));

    accounts.remove("https://a.example");
    assert_eq!(accounts.active.as_deref(), Some("https://b.example"));
    vault::save(&accounts).unwrap();
    assert_eq!(vault::load().sessions.len(), 1);
    std::fs::remove_dir_all(&home).unwrap();
}
