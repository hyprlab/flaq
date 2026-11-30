//! Signs in at a home, joins a server with a passport, then moves the
//! account to a new home, and checks the server followed it
//! (docs/IDENTITY.md#moving-homes):
//! `cargo run --example move-home -- OLD EMAIL PASSWORD SERVER NEW NEW_EMAIL`.

use flaq_core::home::{Listed, join, move_home};
use flaq_core::session::{NewAccount, sign_in};

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [old_at, email, password, server, new_at, new_email] = &args[..] else {
        panic!("usage: move-home OLD EMAIL PASSWORD SERVER NEW NEW_EMAIL")
    };
    let old = sign_in(old_at, email, password, "move example").await.expect("signs in").home.expect("a home");
    let (_, saved) = join(&old, server, "move example").await.expect("joins");
    let id = saved.server_id.clone().expect("an id");
    old.remember(Listed { id, address: server.clone() }).await.expect("listed");
    let account = NewAccount { name: "Ana", handle: "", invite: None, email: new_email, password };
    let (new, joined) = move_home(&old, new_at, &account, "move example").await.expect("moves");
    println!("moved {} -> {} ({}), {} servers joined", old.handle, new.handle, new.account, joined.len());
    assert_eq!(new.account, old.account, "the account id moves with it");
    let (session, _) = joined.iter().find(|(_, s)| &s.server == server).expect("the server followed").clone();
    let me: serde_json::Value = session.client.get("/api/v1/me").await.expect("signed in there");
    assert_eq!(me["user"]["id"], serde_json::json!(saved.user_id), "the same account there");
    println!("on {server}: {} from {}", me["user"]["home_name"], me["user"]["home"]);
    assert_eq!(new.servers().await.expect("the list opens").len(), 1, "the list moved");
}
