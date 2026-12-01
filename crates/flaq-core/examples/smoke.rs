//! Signs in to a real server and reads and writes as the desktop app will:
//! `cargo run --example smoke -- SERVER EMAIL PASSWORD`.

use std::collections::HashMap;

use flaq_core::conversation::{Outgoing, Place, latest, open_all, send};
use flaq_core::models::Bootstrap;
use flaq_core::outgoing::Names;
use flaq_core::session::sign_in;

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().collect();
    let (server, email, password) = (&args[1], &args[2], &args[3]);
    let session = sign_in(server, email, password, "smoke test").await.expect("signs in").session;
    let boot: Bootstrap = session.client.get("/api/v1/bootstrap").await.expect("bootstrap");
    session.keyring.load_envelopes().await.expect("envelopes");
    println!("signed in as {} ({} conversations)", boot.me.display_name, boot.conversations.len());
    let general = boot.conversations.iter().find(|c| c.name == "general").expect("#general");
    let page = latest(&session.client, general.id).await.expect("messages");
    for (m, body) in page.messages.iter().zip(open_all(&session.keyring, &page.messages).await) {
        println!("  {:>3} {:?}", m.id, body);
    }
    let handles: HashMap<_, _> = boot.users.iter().map(|u| (u.handle.clone(), u.id)).collect();
    let channels: HashMap<_, _> =
        boot.conversations.iter().filter(|c| c.is_channel()).map(|c| (c.name.clone(), c.id)).collect();
    let names = Names { handles: &handles, channels: &channels };
    let out = Outgoing { text: "Hello from the *desktop* app, @bob".into(), ..Outgoing::default() };
    let sent = send(&session.client, &session.keyring, general.id, &out, &names, Place::default(), "smoke-1")
        .await
        .expect("sends");
    let body = open_all(&session.keyring, std::slice::from_ref(&sent)).await;
    println!("sent {} -> {:?} mentions {:?}", sent.id, body[0], sent.mentions);
    println!("shared {} keys", session.keyring.share_all().await.expect("shares"));
}
