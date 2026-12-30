//! The session's text chat, and reactions to what's said in it.
//!
//! Nobody keeps the chat for everyone. Each person sends what they wrote, and
//! how they reacted, to each other person directly, and sends it all again to
//! anyone who connects. So people who drop out catch up, those who arrive late
//! see what everyone present has said, and nobody can speak for anyone else.
//! Hearing something twice changes nothing.

use anyhow::{Result, ensure};
use serde::Serialize;
use spacetime_wormhole::{ChatItem, EndpointId};
use std::collections::BTreeMap;
use std::time::{SystemTime, UNIX_EPOCH};

/// In characters.
const MAX_TEXT: usize = 2000;
/// The oldest make way. Nobody can fill our memory.
const MAX_MESSAGES: usize = 2000;
const MAX_REACTIONS: usize = 10_000;

/// Who wrote it, and which of theirs it is.
type MessageId = (EndpointId, u64);

struct Message {
    id: MessageId,
    text: String,
    /// By our clock, in milliseconds since 1970.
    at_ms: u64,
}

struct Reaction {
    to: MessageId,
    by: EndpointId,
    emoji: String,
    /// False once taken back, which others may have yet to hear.
    on: bool,
}

pub(crate) struct Chat {
    me: EndpointId,
    /// Goes up with every change, so a UI knows when to look.
    revision: u64,
    next: u64,
    /// In the order they were written.
    messages: Vec<Message>,
    /// In the order they were first made. Some may be to messages that haven't
    /// arrived, since those come from someone else.
    reactions: Vec<Reaction>,
    /// Including people who have left.
    names: BTreeMap<EndpointId, String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct MessageView {
    pub id: String,
    /// Tells apart people with the same name.
    pub author: String,
    pub name: String,
    pub mine: bool,
    pub text: String,
    /// Milliseconds since 1970.
    pub at_ms: u64,
    pub reactions: Vec<ReactionView>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ReactionView {
    pub emoji: String,
    /// Their names.
    pub people: Vec<String>,
    /// We are among them.
    pub mine: bool,
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

fn clean_text(text: &str) -> String {
    let kept = text.chars().filter(|c| !c.is_control() || *c == '\n');
    kept.take(MAX_TEXT).collect::<String>().trim().to_string()
}

/// Roughly: short, and not words.
fn is_emoji(text: &str) -> bool {
    !text.is_empty() && text.chars().count() <= 10 && !text.chars().any(|c| c.is_ascii())
}

fn show_id((author, number): MessageId) -> String {
    format!("{author}:{number}")
}

fn parse_id(id: &str) -> Option<MessageId> {
    let (author, number) = id.split_once(':')?;
    Some((author.parse().ok()?, number.parse().ok()?))
}

impl Chat {
    pub fn new(me: EndpointId, name: &str) -> Self {
        Self {
            me,
            revision: 0,
            next: 0,
            messages: Vec::new(),
            reactions: Vec::new(),
            names: BTreeMap::from([(me, name.to_string())]),
        }
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn me(&self) -> EndpointId {
        self.me
    }

    pub fn name(&mut self, who: EndpointId, name: &str) {
        if self.names.get(&who).is_none_or(|old| old != name) {
            self.names.insert(who, name.to_string());
            self.revision += 1;
        }
    }

    /// Say something ourselves. Returns what to tell everyone.
    pub fn say(&mut self, text: &str) -> Result<ChatItem> {
        ensure!(
            text.trim().chars().count() <= MAX_TEXT,
            "That's too long. Messages can have {MAX_TEXT} characters."
        );
        let text = clean_text(text.trim());
        ensure!(!text.is_empty(), "There's nothing to send.");
        let item = ChatItem::Message {
            number: self.next,
            text,
            age_ms: 0,
        };
        self.next += 1;
        self.receive(self.me, item.clone());
        Ok(item)
    }

    /// React ourselves, or take it back. Returns what to tell everyone.
    pub fn react(&mut self, message: &str, emoji: &str, on: bool) -> Result<ChatItem> {
        let to = parse_id(message).filter(|id| self.messages.iter().any(|m| m.id == *id));
        let Some((author, number)) = to else {
            anyhow::bail!("That message isn't here.");
        };
        ensure!(is_emoji(emoji), "That isn't an emoji.");
        let item = ChatItem::Reaction {
            author,
            number,
            emoji: emoji.to_string(),
            on,
        };
        self.receive(self.me, item.clone());
        Ok(item)
    }

    /// Take in what `from` said, perhaps not for the first time.
    pub fn receive(&mut self, from: EndpointId, item: ChatItem) {
        match item {
            ChatItem::Message {
                number,
                text,
                age_ms,
            } => {
                let (id, text) = ((from, number), clean_text(&text));
                if text.is_empty() || self.messages.iter().any(|m| m.id == id) {
                    return;
                }
                let at_ms = now_ms().saturating_sub(age_ms);
                let place = self.messages.partition_point(|m| m.at_ms <= at_ms);
                self.messages.insert(place, Message { id, text, at_ms });
                if self.messages.len() > MAX_MESSAGES {
                    let gone = self.messages.remove(0).id;
                    self.reactions.retain(|r| r.to != gone);
                }
            }
            ChatItem::Reaction {
                author,
                number,
                emoji,
                on,
            } => {
                let to = (author, number);
                let known = self
                    .reactions
                    .iter_mut()
                    .find(|r| r.to == to && r.by == from && r.emoji == emoji);
                match known {
                    Some(known) if known.on == on => return,
                    Some(known) => known.on = on,
                    None => {
                        if !is_emoji(&emoji) || self.reactions.len() >= MAX_REACTIONS {
                            return;
                        }
                        self.reactions.push(Reaction {
                            to,
                            by: from,
                            emoji,
                            on,
                        });
                    }
                }
            }
        }
        self.revision += 1;
    }

    /// Everything we have said, for someone who may have missed it.
    pub fn ours(&self) -> Vec<ChatItem> {
        let now = now_ms();
        let messages = self.messages.iter().filter(|m| m.id.0 == self.me);
        let reactions = self.reactions.iter().filter(|r| r.by == self.me);
        messages
            .map(|m| ChatItem::Message {
                number: m.id.1,
                text: m.text.clone(),
                age_ms: now.saturating_sub(m.at_ms),
            })
            .chain(reactions.map(|r| ChatItem::Reaction {
                author: r.to.0,
                number: r.to.1,
                emoji: r.emoji.clone(),
                on: r.on,
            }))
            .collect()
    }

    pub fn view(&self) -> Vec<MessageView> {
        let name = |who: &EndpointId| self.names.get(who).cloned().unwrap_or_default();
        let mut reactions: BTreeMap<MessageId, Vec<ReactionView>> = BTreeMap::new();
        for r in self.reactions.iter().filter(|r| r.on) {
            let to = reactions.entry(r.to).or_default();
            let place = to.iter().position(|v| v.emoji == r.emoji);
            let place = place.unwrap_or_else(|| {
                to.push(ReactionView {
                    emoji: r.emoji.clone(),
                    people: Vec::new(),
                    mine: false,
                });
                to.len() - 1
            });
            to[place].people.push(name(&r.by));
            to[place].mine |= r.by == self.me;
        }
        self.messages
            .iter()
            .map(|m| MessageView {
                id: show_id(m.id),
                author: m.id.0.to_string(),
                name: name(&m.id.0),
                mine: m.id.0 == self.me,
                text: m.text.clone(),
                at_ms: m.at_ms,
                reactions: reactions.remove(&m.id).unwrap_or_default(),
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn someone() -> EndpointId {
        spacetime_wormhole::bind_endpoint(true).await.unwrap().id()
    }

    fn texts(chat: &Chat) -> Vec<String> {
        chat.view().into_iter().map(|m| m.text).collect()
    }

    #[tokio::test]
    async fn hearing_it_all_again_changes_nothing() {
        let (a, b) = (someone().await, someone().await);
        let (mut ana, mut ben) = (Chat::new(a, "Ana"), Chat::new(b, "Ben"));
        ana.say(" hello\nthere\u{7} ").unwrap();
        ana.say("again").unwrap();
        let first = ana.view()[0].id.clone();
        ana.react(&first, "🎉", true).unwrap();
        ana.react(&first, "👍", true).unwrap();
        ana.react(&first, "👍", false).unwrap();
        ben.name(a, "Ana");
        for item in ana.ours() {
            ben.receive(a, item);
        }
        assert_eq!(texts(&ben), ["hello\nthere", "again"]);
        let (view, revision) = (ben.view(), ben.revision());
        assert_eq!((view[0].name.as_str(), view[0].mine), ("Ana", false));
        assert_eq!(view[0].reactions.len(), 1);
        assert_eq!(view[0].reactions[0].people, ["Ana"]);
        for item in ana.ours() {
            ben.receive(a, item);
        }
        assert_eq!((ben.view(), ben.revision()), (view, revision));
    }

    #[tokio::test]
    async fn late_news_lands_where_it_belongs() {
        let (a, b, c) = (someone().await, someone().await, someone().await);
        let mut chat = Chat::new(a, "Ana");
        chat.say("now").unwrap();
        // A reaction can beat the message it's for.
        let emoji = "❤️".to_string();
        let (author, number, on) = (b, 0, true);
        chat.receive(
            c,
            ChatItem::Reaction {
                author,
                number,
                emoji,
                on,
            },
        );
        let (text, age_ms) = ("earlier".to_string(), 60_000);
        chat.receive(
            b,
            ChatItem::Message {
                number,
                text,
                age_ms,
            },
        );
        assert_eq!(texts(&chat), ["earlier", "now"]);
        assert_eq!(chat.view()[0].reactions[0].emoji, "❤️");
    }

    #[tokio::test]
    async fn nonsense_is_refused_and_memory_is_bounded() {
        let (a, b) = (someone().await, someone().await);
        let mut chat = Chat::new(a, "Ana");
        assert!(chat.say(" \n ").is_err());
        assert!(chat.say(&"x".repeat(MAX_TEXT + 1)).is_err());
        assert!(chat.react("nothing", "👍", true).is_err());
        chat.say("hi").unwrap();
        let id = chat.view()[0].id.clone();
        assert!(chat.react(&id, "rude words", true).is_err());
        for number in 0..MAX_MESSAGES as u64 + 5 {
            let (text, age_ms) = ("spam".to_string(), 0);
            chat.receive(
                b,
                ChatItem::Message {
                    number,
                    text,
                    age_ms,
                },
            );
        }
        assert_eq!(chat.view().len(), MAX_MESSAGES);
    }
}
