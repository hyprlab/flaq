//! Signs in at a home, then joins another server as that account with a
//! passport, lists it, and renews the session (docs/IDENTITY.md):
//! `cargo run --example passport -- HOME EMAIL PASSWORD SERVER`.

use flaq_core::home::{Listed, join, renew};
use flaq_core::session::sign_in;

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [home_at, email, password, server] = &args[..] else { panic!("usage: passport HOME EMAIL PASSWORD SERVER") };
    let signed = sign_in(home_at, email, password, "passport example").await.expect("signs in at the home");
    let home = signed.home.expect("the server is a home");
    println!("home account {} ({})", home.handle, home.account);
    let (session, saved) = join(&home, server, "passport example").await.expect("joins with a passport");
    let me: serde_json::Value = session.client.get("/api/v1/me").await.expect("signed in there");
    println!("joined {server} as {} @{}, until {:?}", me["user"]["handle"], me["user"]["home"], saved.expires_at);
    let id = saved.server_id.clone().expect("the server said its id");
    home.remember(Listed { id, address: server.clone() }).await.expect("the list takes it");
    let listed = home.servers().await.expect("the list opens");
    assert_eq!(listed.len(), 1);
    let (_, renewed) = renew(&home, &saved, "passport example").await.expect("renews");
    assert_eq!(renewed.token, saved.token, "renewed, not joined again");
    assert!(join(&home, home_at, "x").await.is_err(), "a home is signed in to with a password");
    println!("listed {listed:?}; renewed until {:?}", renewed.expires_at);
}
