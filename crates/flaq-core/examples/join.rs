//! Joins a server by an invite link and signs in, as the desktop app does,
//! then reaches it again as a restarted app would, by its saved route
//! secret: for trying Flaq Connect end to end (docs/CONNECT.md).
//!
//!     cargo run -p flaq-core --example join -- 'https://connect.example/s/<id>#k=…' EMAIL PASSWORD

use flaq_core::api::probe;
use flaq_core::models::ServerInfo;
use flaq_core::reach::join;
use flaq_core::session::{restore, sign_in};

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [link, email, password] = &args[..] else { panic!("usage: join INVITE_LINK EMAIL PASSWORD") };
    let found = probe(link).await.expect("the address answers");
    let via = join(&found.origin, &found.path, found.fragment.as_deref()).await.expect("the invite resolves");
    println!("found {} ({})", via.name, via.id);
    let label = flaq_core::reach::label(&via);
    let signed = sign_in(&label, email, password, "join example").await.expect("signs in");
    let (session, saved) = (signed.session, signed.saved);
    let info: serde_json::Value = session.client.get("/api/v1/server").await.expect("the server answers");
    let info: ServerInfo = serde_json::from_value(info["server"].clone()).expect("a server");
    println!("signed in to {:?} through {}, id {}", info.name, session.client.base(), info.id);
    let via = saved.via.clone().expect("a Connect account saves its route");
    assert!(via.device.is_some() && via.invite.is_none(), "the invite secret is forgotten");
    let again = restore(&saved).expect("restores");
    let me: serde_json::Value = again.client.get("/api/v1/me").await.expect("reached again by the route secret");
    println!("reached again as {}", me["user"]["display_name"]);
}
