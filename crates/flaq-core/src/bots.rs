//! Bots and webhooks, the app's side (docs/BOTS.md, docs/API.md#bots): the
//! slash commands bots register, an invocation sealed in a message
//! (`interaction`), buttons on a bot's message (`components`) and a press on
//! one, sent to the bot alone; making bots and webhooks in Integrations.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::api::{ApiResult, Client, Method};
use crate::models::User;

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(default)]
pub struct CommandOption {
    pub name: String,
    pub description: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub required: bool,
}

/// A bot's slash command.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(default)]
pub struct AppCommand {
    pub id: i64,
    pub bot_id: i64,
    pub name: String,
    pub description: String,
    pub options: Vec<CommandOption>,
}

/// Sealed in a message: a command for a bot, or a press on its button.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(default)]
pub struct Interaction {
    /// "command" or "component".
    #[serde(rename = "type")]
    pub kind: String,
    pub bot_id: i64,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub command: String,
    #[serde(skip_serializing_if = "Map::is_empty")]
    pub options: Map<String, Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message_id: Option<i64>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub custom_id: String,
}

/// A button on a bot's message: `style` primary, secondary, danger, or
/// link (with `url`, opened in the browser).
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(default)]
pub struct Component {
    #[serde(rename = "type")]
    pub kind: String,
    pub label: String,
    pub style: String,
    pub custom_id: String,
    pub url: String,
}

/// What `/name rest` asks of a command: `key: value` pairs where the text
/// has them, else the rest as its first option.
pub fn invocation(cmd: &AppCommand, rest: &str) -> Interaction {
    let mut options = Map::new();
    let rest = rest.trim();
    let named = cmd.options.iter().any(|o| rest.contains(&format!("{}:", o.name)));
    if named {
        let mut current: Option<String> = None;
        for word in rest.split_whitespace() {
            match word.strip_suffix(':').filter(|n| cmd.options.iter().any(|o| o.name == *n)) {
                Some(name) => current = Some(name.to_owned()),
                None => {
                    if let Some(name) = &current {
                        let entry = options.entry(name.clone()).or_insert_with(|| json!(""));
                        let joined = [entry.as_str().unwrap_or_default(), word].join(" ");
                        *entry = json!(joined.trim());
                    }
                }
            }
        }
    } else if let (Some(first), false) = (cmd.options.first(), rest.is_empty()) {
        options.insert(first.name.clone(), json!(rest));
    }
    for o in &cmd.options {
        if o.kind == "integer"
            && let Some(n) = options.get(&o.name).and_then(|v| v.as_str()).and_then(|s| s.parse::<i64>().ok())
        {
            options.insert(o.name.clone(), json!(n));
        }
    }
    Interaction {
        kind: "command".into(),
        bot_id: cmd.bot_id,
        command: cmd.name.clone(),
        options,
        ..Interaction::default()
    }
}

/// A press on `custom_id`, on message `message_id` of bot `bot_id`.
pub fn press(bot_id: i64, message_id: i64, custom_id: &str) -> Interaction {
    Interaction {
        kind: "component".into(),
        bot_id,
        message_id: Some(message_id),
        custom_id: custom_id.into(),
        ..Interaction::default()
    }
}

pub async fn bots(client: &Client) -> ApiResult<Vec<User>> {
    #[derive(Deserialize)]
    struct Listing {
        bots: Vec<User>,
    }
    Ok(client.get::<Listing>("/api/v1/bots").await?.bots)
}

/// A new bot, and its token, shown only now.
pub async fn make_bot(client: &Client, name: &str) -> ApiResult<(User, String)> {
    #[derive(Deserialize)]
    struct Made {
        bot: User,
        token: String,
    }
    let made: Made = client.post("/api/v1/bots", &json!({ "name": name })).await?;
    Ok((made.bot, made.token))
}

pub async fn new_token(client: &Client, bot_id: i64) -> ApiResult<String> {
    let got: Value = client.post(&format!("/api/v1/bots/{bot_id}/token"), &json!({})).await?;
    Ok(got["token"].as_str().unwrap_or_default().to_owned())
}

pub async fn remove_bot(client: &Client, bot_id: i64) -> ApiResult<()> {
    client.act(Method::DELETE, &format!("/api/v1/bots/{bot_id}"), None).await
}

pub async fn commands(client: &Client) -> ApiResult<Vec<AppCommand>> {
    #[derive(Deserialize)]
    struct Listing {
        commands: Vec<AppCommand>,
    }
    Ok(client.get::<Listing>("/api/v1/app-commands").await?.commands)
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Webhook {
    pub id: i64,
    pub conversation_id: i64,
    pub name: String,
    pub url: String,
}

pub async fn webhooks(client: &Client, conv_id: i64) -> ApiResult<Vec<Webhook>> {
    #[derive(Deserialize)]
    struct Listing {
        webhooks: Vec<Webhook>,
    }
    Ok(client.get::<Listing>(&format!("/api/v1/conversations/{conv_id}/webhooks")).await?.webhooks)
}

pub async fn make_webhook(client: &Client, conv_id: i64, name: &str) -> ApiResult<Webhook> {
    #[derive(Deserialize)]
    struct Made {
        webhook: Webhook,
    }
    let path = format!("/api/v1/conversations/{conv_id}/webhooks");
    Ok(client.post::<Made>(&path, &json!({ "name": name })).await?.webhook)
}

pub async fn remove_webhook(client: &Client, id: i64) -> ApiResult<()> {
    client.act(Method::DELETE, &format!("/api/v1/webhooks/{id}"), None).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cmd() -> AppCommand {
        let opt =
            |name: &str, kind: &str| CommandOption { name: name.into(), kind: kind.into(), ..CommandOption::default() };
        AppCommand {
            bot_id: 9,
            name: "roll".into(),
            options: vec![opt("sides", "integer"), opt("note", "string")],
            ..AppCommand::default()
        }
    }

    #[test]
    fn options_by_name_or_the_first() {
        let named = invocation(&cmd(), "sides: 20 note: for luck");
        assert_eq!(named.options["sides"], json!(20));
        assert_eq!(named.options["note"], json!("for luck"));
        let first = invocation(&cmd(), "12");
        assert_eq!(first.options["sides"], json!(12));
        assert!(invocation(&cmd(), "").options.is_empty());
        assert_eq!(press(9, 4, "go").custom_id, "go");
    }
}
