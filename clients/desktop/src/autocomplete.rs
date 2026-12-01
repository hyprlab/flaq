//! What the composer's suggestions are made from (composer_suggest.rs):
//! the people, roles and channels of this server, and emoji; and role
//! mentions made into tokens as a message leaves, their holders mentioned.

use flaq_core::conversation::Outgoing;

use crate::composer_suggest::Suggestion;
use crate::workspace::Workspace;

const MOST: usize = 8;

impl Workspace {
    pub fn suggestions(&self, kind: char, query: &str) -> Vec<Suggestion> {
        let q = query.to_lowercase();
        let mut out = match kind {
            '@' => self.mention_suggestions(&q),
            '#' => self.channel_suggestions(&q),
            '/' => self.command_suggestions(&q),
            _ => self.emoji_suggestions(&q),
        };
        out.truncate(MOST);
        out
    }

    fn mention_suggestions(&self, q: &str) -> Vec<Suggestion> {
        let blank = |label: String, insert: String| Suggestion {
            label,
            detail: String::new(),
            insert,
            icon: None,
            emoji: None,
            picture: None,
            color: None,
        };
        let mut people: Vec<_> = self
            .users
            .values()
            .filter(|u| u.is_active && (u.handle.starts_with(q) || u.display_name.to_lowercase().contains(q)))
            .collect();
        people.sort_by_key(|u| (!u.handle.starts_with(q), u.display_name.to_lowercase()));
        let mut out: Vec<Suggestion> = people
            .into_iter()
            .map(|u| Suggestion {
                detail: format!("@{}", u.handle),
                icon: Some("account"),
                color: self.name_color(u.id),
                ..blank(u.display_name.clone(), format!("@{}", u.handle))
            })
            .collect();
        let conv = self.active.and_then(|id| self.convs.get(&id));
        let everyone = self.can(conv, "mention_everyone");
        out.extend(
            self.roles
                .iter()
                .filter(|r| !r.everyone && (r.mentionable || everyone) && r.name.to_lowercase().starts_with(q))
                .map(|r| Suggestion {
                    detail: tr!("Role"),
                    icon: Some("people"),
                    color: (r.color != 0).then(|| gpui_kit::rgb(r.color as u32).into()),
                    ..blank(format!("@{}", r.name), format!("@{}", r.name))
                }),
        );
        if everyone {
            for (word, about) in
                [("everyone", tr!("Everyone in this channel")), ("here", tr!("Everyone here and online"))]
            {
                if word.starts_with(q) {
                    out.push(Suggestion {
                        detail: about,
                        icon: Some("at"),
                        ..blank(format!("@{word}"), format!("@{word}"))
                    });
                }
            }
        }
        out
    }

    fn channel_suggestions(&self, q: &str) -> Vec<Suggestion> {
        let (channels, _) = self.sidebar_order();
        channels
            .into_iter()
            .filter(|c| c.name.contains(q))
            .map(|c| Suggestion {
                label: c.name.clone(),
                detail: String::new(),
                insert: format!("#{}", c.name),
                icon: Some(crate::categories::channel_icon(c)),
                emoji: None,
                picture: None,
                color: None,
            })
            .collect()
    }

    fn emoji_suggestions(&self, q: &str) -> Vec<Suggestion> {
        let mut own: Vec<_> = self.custom_emoji.iter().filter(|(name, _)| name.contains(q)).collect();
        own.sort();
        let custom = own.into_iter().map(|(name, url)| Suggestion {
            label: format!(":{name}:"),
            detail: tr!("This server"),
            insert: format!(":{name}:"),
            icon: None,
            emoji: None,
            picture: Some(url.clone()),
            color: None,
        });
        let standard = crate::emoji_picker::shortcodes_matching(q).into_iter().map(|(code, e)| Suggestion {
            label: format!(":{code}:"),
            detail: String::new(),
            insert: e.to_owned(),
            icon: None,
            emoji: crate::emoji::parts(e).into_iter().find_map(|p| match p {
                crate::emoji::Part::Emoji(name) => Some(name),
                crate::emoji::Part::Text(_) => None,
            }),
            picture: None,
            color: None,
        });
        custom.chain(standard).collect()
    }

    /// The roles a message can mention: each one's name, id and holders.
    pub fn mentionable(&self) -> Vec<RoleMention> {
        let roles = self.roles.iter().filter(|r| !r.everyone);
        roles
            .map(|r| RoleMention {
                name: r.name.clone(),
                id: r.id,
                holders: self.users.values().filter(|u| u.role_ids.contains(&r.id)).map(|u| u.id).collect(),
            })
            .collect()
    }

    pub fn role_mentions(&self, out: &mut Outgoing) {
        apply_roles(out, &self.mentionable());
    }
}

/// A role as a message mentions it.
#[derive(Clone)]
pub struct RoleMention {
    pub name: String,
    pub id: i64,
    pub holders: Vec<i64>,
}

/// `@Role` made into its token, and everyone holding it mentioned.
pub fn apply_roles(out: &mut Outgoing, roles: &[RoleMention]) {
    for r in roles {
        let typed = format!("@{}", r.name);
        if out.text.contains(&typed) {
            out.text = out.text.replace(&typed, &format!("<@&{}>", r.id));
            out.mentions.extend(&r.holders);
        }
    }
}

/// `<@&3>` as it was typed: `@Role`.
pub fn typed_roles(text: &str, roles: &[RoleMention]) -> String {
    roles.iter().fold(text.to_owned(), |t, r| t.replace(&format!("<@&{}>", r.id), &format!("@{}", r.name)))
}
