//! Follows an invite link to its server and asks it its name, printing how
//! the server was reached (the local network, directly, punched through, or
//! by its relay) or why it couldn't be: for tools/nat-lab.sh.
//!
//!     cargo run -p flaq-core --example reach -- 'https://connect.example/s/<id>#k=…'

use flaq_core::api::{Client, probe};
use flaq_core::reach::{join, label, won};

#[tokio::main]
async fn main() {
    let link = std::env::args().nth(1).expect("usage: reach INVITE_LINK");
    let found = probe(&link).await.expect("the Connect answers");
    let via = join(&found.origin, &found.path, found.fragment.as_deref()).await.expect("the invite resolves");
    let address = label(&via);
    match Client::new(&address, None).get::<serde_json::Value>("/api/v1/server").await {
        Ok(answer) => println!("reached {} by {:?}", answer["server"]["name"], won(&address).expect("a route")),
        Err(err) => {
            println!("failed: {}", err.message);
            std::process::exit(1);
        }
    }
}
