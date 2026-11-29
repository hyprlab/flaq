//! Signs in and adds the session to those the desktop app restores, for
//! screenshots on a display that can't be typed into (run it once per server):
//! `XDG_CONFIG_HOME=DIR cargo run --example sign-in -- SERVER EMAIL PASSWORD`.

use flaq_core::{session::sign_in, vault};

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().collect();
    let (server, email, password) = (&args[1], &args[2], &args[3]);
    let signed = sign_in(server, email, password, "Flaq desktop (dev)").await.expect("signs in");
    let mut accounts = vault::load();
    accounts.put(signed.saved);
    accounts.home = signed.home.or(accounts.home);
    vault::save(&accounts).expect("the session saves");
    println!("signed in to {server} as {email}");
}
