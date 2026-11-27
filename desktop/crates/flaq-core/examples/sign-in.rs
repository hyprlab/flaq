//! Signs in and saves the session where the desktop app restores it from,
//! for screenshots on a display that can't be typed into:
//! `XDG_CONFIG_HOME=DIR cargo run --example sign-in -- SERVER EMAIL PASSWORD`.

use flaq_core::{session::sign_in, vault};

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().collect();
    let (server, email, password) = (&args[1], &args[2], &args[3]);
    let (_, saved) = sign_in(server, email, password, "Flaq desktop (dev)").await.expect("signs in");
    vault::save(&saved).expect("the session saves");
    println!("signed in to {server} as {email}");
}
