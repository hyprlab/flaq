//! Signs in at a home (or with `sign-up`, makes the account there and waits
//! for its address to be confirmed), then joins another server as that
//! account with a passport, lists it, and renews the session
//! (docs/IDENTITY.md):
//! `cargo run --example passport -- HOME EMAIL PASSWORD SERVER [sign-up]`.

use std::time::Duration;

use flaq_core::home::{Listed, join, renew};
use flaq_core::session::{NewAccount, sign_in, sign_up};

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (home_at, email, password, server) = match &args[..] {
        [a, b, c, d] | [a, b, c, d, _] => (a, b, c, d),
        _ => panic!("usage: passport HOME EMAIL PASSWORD SERVER [sign-up]"),
    };
    let signed = if args.len() == 5 {
        let account = NewAccount { name: "Ana", handle: "", invite: None, email, password };
        sign_up(home_at, &account, "passport example").await.expect("signs up at the home")
    } else {
        sign_in(home_at, email, password, "passport example").await.expect("signs in at the home")
    };
    let home = signed.home.expect("the address is a home");
    println!("home account {} ({})", home.handle, home.account);
    for _ in 0..90 {
        match home.passport().await {
            Ok(_) => break,
            Err(err) => println!("waiting: {}", err.message),
        }
        tokio::time::sleep(Duration::from_secs(2)).await;
    }
    let (session, saved) = join(&home, server, "passport example").await.expect("joins with a passport");
    let me: serde_json::Value = session.client.get("/api/v1/me").await.expect("signed in there");
    println!("joined {server} as {} from {}, until {:?}", me["user"]["handle"], me["user"]["home"], saved.expires_at);
    let id = saved.server_id.clone().expect("the server said its id");
    home.remember(Listed { id, address: server.clone() }).await.expect("the list takes it");
    let listed = home.servers().await.expect("the list opens");
    assert_eq!(listed.len(), 1);
    let (_, renewed) = renew(&home, &saved, "passport example").await.expect("renews");
    assert_eq!(renewed.token, saved.token, "renewed, not joined again");
    println!("listed {listed:?}; renewed until {:?}", renewed.expires_at);
}
