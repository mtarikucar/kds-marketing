//! Who of the business wrote what it sent to a customer ([`Writer`]): a person, an automation on
//! its behalf, its automatic assistant, or none of them in particular.
//!
//! A reply a person wrote in the panel is a person's; the automatic replies' own messages, and one
//! of them a person approved, are the assistant's. What the business sent from the platform's own
//! app (an echo Jeeta stored as the business's: the WhatsApp Business app's, the Instagram or
//! TikTok app's) is a person's only by one rule ([`persons_echo`]), because an echo is no proof
//! that a person wrote: the platform's own automations (an instant reply, an away message, a FAQ
//! or keyword answer, TikTok's automatic messages), a third-party tool and a late echo of Jeeta's
//! own send all come back as echoes. An echo is a person's only when it is linked to no send of
//! Jeeta's, no send of Jeeta's in the conversation with the same text was made within
//! [`OWN_ECHO_WINDOW`] of it, it came more than [`AUTOMATION_GAP`] after the customer's message
//! it follows (an automation answers within a second or two, a person does not), and its event
//! carries no automation's marker ([`automation_marker`]). A Messenger echo is no person's: what
//! its echoes look like is not known yet.
//!
//! The consumer (whether an Instagram or TikTok echo answers the customer) and the automatic
//! replies (whether a person is there, and how the model reads the business's messages) both read
//! the same stored messages and events through [`Around`] and apply this one rule.

use std::collections::{HashMap, HashSet};

use jt_connector::Provider;
use jt_inbox::{
    Author, Channel, Conversation, Direction, Message, MessageId, conversation_channel,
};
use serde_json::Value;
use time::{Duration, OffsetDateTime};

use super::consumer::written_text;
use crate::error::AppError;
use crate::ports::TenantRepos;
use crate::ports::inbox::MAX_INBOX_PAGE;

/// How far apart an echo and a send of Jeeta's with the same text may be for the echo to be taken
/// for a late echo of that send ([`persons_echo`]).
pub(crate) const OWN_ECHO_WINDOW: Duration = Duration::minutes(10);
/// How soon after the customer's message an echo is taken for an automation's answer
/// ([`persons_echo`]): a person needs longer to read and write.
pub(crate) const AUTOMATION_GAP: Duration = Duration::seconds(5);

/// Who of the business wrote one of its messages.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Writer {
    /// The automatic replies (or an agent): Jeeta's own automatic messages, an automatic reply a
    /// person approved among them.
    Assistant,
    /// A person of the business: a reply in the panel, or an echo from the business's own app
    /// that passes [`persons_echo`].
    Person,
    /// An automation on the business's behalf: an echo whose event carries an automation's marker,
    /// or that came within [`AUTOMATION_GAP`] of the customer's message.
    Automation,
    /// The business, no one in particular: a late echo of Jeeta's own send, a Messenger echo, a
    /// send of the system's own.
    Business,
}

/// What the rule weighs of one echo ([`persons_echo`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Echo {
    /// It is (bound to) one of Jeeta's own sends.
    pub linked: bool,
    /// Its event carries an automation's marker ([`automation_marker`]).
    pub marked: bool,
    /// A send of Jeeta's in the conversation with the same text was made within
    /// [`OWN_ECHO_WINDOW`] of it.
    pub own_text_lately: bool,
    /// How long after the customer's message it follows it came; none when it follows none.
    pub after_customer: Option<Duration>,
}

/// Whether echo `e` counts as a person's: linked to no send of Jeeta's, no send of Jeeta's with its
/// text lately, more than [`AUTOMATION_GAP`] after the customer's message it follows, and no
/// automation's marker.
pub(crate) fn persons_echo(e: &Echo) -> bool {
    !e.linked
        && !e.marked
        && !e.own_text_lately
        && e.after_customer.is_none_or(|gap| gap > AUTOMATION_GAP)
}

/// Whether a stored echo's event `payload` carries an automation's marker: Meta's `app_id` (the
/// app that sent it, when Meta names one), TikTok's `auto_message_type` (its own automatic
/// messages, `tiktok::is_automatic`), or a TikTok message sent through TikTok's API that is no send
/// of Jeeta's (`origin: API`: a tool, not a person in the app).
pub(crate) fn automation_marker(payload: &Value) -> bool {
    let meta_app = &payload["messaging"]["message"]["app_id"];
    super::tiktok::is_automatic(payload)
        || (super::tiktok::is_dm(payload) && payload["origin"] == "API")
        || !meta_app.is_null()
}

/// Whether two bodies say the same words (each a person's words only, `written_text`, with every
/// run of whitespace one space).
fn same_text(a: &str, b: &str) -> bool {
    let words = |t: &str| {
        written_text(t)
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    };
    let (a, b) = (words(a), words(b));
    !a.is_empty() && a == b
}

/// A conversation's messages read once, with what the rule needs of them: which are Jeeta's own
/// sends (and which of those automatic), and which echoes' events carry an automation's marker.
pub(crate) struct Around {
    channel: Option<Channel>,
    messages: Vec<Message>,
    /// Jeeta's own sends among the messages (an outbox row), `true` for an automatic reply's (its
    /// intent names `auto_reply`).
    sends: HashMap<MessageId, bool>,
    /// The echoes among the messages whose events carry an automation's marker.
    marked: HashSet<MessageId>,
}

impl Around {
    /// Conversation `c`'s messages that arrived or left us since `from` (and [`OWN_ECHO_WINDOW`]
    /// before it, what the rule weighs a message at `from` against), the latest
    /// [`MAX_INBOX_PAGE`]: one indexed read bounded by the time (`MessageRepo::sent_since`), then
    /// [`Around::of`].
    pub(crate) async fn read(
        r: &mut dyn TenantRepos,
        c: &Conversation,
        from: OffsetDateTime,
    ) -> Result<Around, AppError> {
        let messages = r
            .messages()
            .sent_since(c.id, from - OWN_ECHO_WINDOW, MAX_INBOX_PAGE)
            .await?;
        Around::of(r, &c.kind_key, messages).await
    }

    /// `messages` of a conversation of kind `kind_key`, with the outbox rows of its outbound ones
    /// (one read) and the events of its echoes (one read).
    pub(crate) async fn of(
        r: &mut dyn TenantRepos,
        kind_key: &str,
        messages: Vec<Message>,
    ) -> Result<Around, AppError> {
        let outbound: Vec<MessageId> = messages
            .iter()
            .filter(|m| m.direction == Direction::Outbound)
            .map(|m| m.id)
            .collect();
        let sends: HashMap<MessageId, bool> = if outbound.is_empty() {
            HashMap::new()
        } else {
            r.outbox()
                .for_messages(&outbound)
                .await?
                .into_iter()
                .map(|o| (o.message_id, o.intent.get("auto_reply").is_some()))
                .collect()
        };
        let echoes: Vec<(MessageId, String)> = messages
            .iter()
            .filter(|m| {
                m.direction == Direction::Outbound
                    && matches!(m.author, Author::System | Author::BusinessApp)
                    && !sends.contains_key(&m.id)
            })
            .filter_map(|m| {
                let id = m.external_id.as_deref()?;
                Some((m.id, super::tiktok::event_external_id(kind_key, id)))
            })
            .collect();
        let mut marked = HashSet::new();
        if !echoes.is_empty() {
            let provider = if kind_key == super::tiktok::KIND {
                Provider::Tiktok
            } else {
                Provider::Meta
            };
            let keys: Vec<String> = echoes.iter().map(|(_, k)| k.clone()).collect();
            let flagged: HashSet<String> = r
                .inbound_events()
                .find_externals(provider, &keys)
                .await?
                .into_iter()
                .filter(|e| automation_marker(&e.payload))
                .map(|e| e.external_id)
                .collect();
            marked = echoes
                .into_iter()
                .filter(|(_, key)| flagged.contains(key))
                .map(|(id, _)| id)
                .collect();
        }
        Ok(Around {
            channel: conversation_channel(kind_key),
            messages,
            sends,
            marked,
        })
    }

    /// An `Around` of `messages` on `channel` as given, for a test: Jeeta's own sends (`true` for
    /// an automatic reply's) and the echoes marked as an automation's.
    #[cfg(test)]
    pub(crate) fn of_parts(
        channel: Option<Channel>,
        messages: Vec<Message>,
        sends: HashMap<MessageId, bool>,
        marked: HashSet<MessageId>,
    ) -> Around {
        Around {
            channel,
            messages,
            sends,
            marked,
        }
    }

    /// The messages read, in chronological order.
    pub(crate) fn messages(&self) -> &[Message] {
        &self.messages
    }

    /// Who wrote message `m` (one of [`Around::messages`]); `None` for a customer's.
    pub(crate) fn writer(&self, m: &Message) -> Option<Writer> {
        if m.direction == Direction::Inbound {
            return None;
        }
        Some(match m.author {
            Author::Agent => Writer::Assistant,
            Author::Human(_) if self.sends.get(&m.id) == Some(&true) => Writer::Assistant,
            Author::Human(_) => Writer::Person,
            Author::System | Author::BusinessApp => match self.sends.get(&m.id) {
                Some(true) => Writer::Assistant,
                Some(false) => Writer::Business,
                None => self.echo_writer(m),
            },
            Author::Customer => Writer::Business,
        })
    }

    /// Who wrote echo `m` (stored as the business's, linked to no send of Jeeta's): a person, an
    /// automation or no one in particular, by [`persons_echo`]. Only the WhatsApp Business app's,
    /// the Instagram app's and the TikTok app's echoes may be a person's.
    fn echo_writer(&self, m: &Message) -> Writer {
        let app = m.author == Author::BusinessApp
            || matches!(self.channel, Some(Channel::InstagramDm | Channel::TiktokDm));
        if !app {
            return Writer::Business;
        }
        let echo = Echo {
            linked: false,
            marked: self.marked.contains(&m.id),
            own_text_lately: self.messages.iter().any(|o| {
                o.id != m.id
                    && self.sends.contains_key(&o.id)
                    && (m.at - o.at).abs() <= OWN_ECHO_WINDOW
                    && same_text(&o.body, &m.body)
            }),
            after_customer: self
                .messages
                .iter()
                .filter(|o| o.direction == Direction::Inbound && o.at <= m.at)
                .map(|o| m.at - o.at)
                .min(),
        };
        if persons_echo(&echo) {
            Writer::Person
        } else if echo.marked || echo.after_customer.is_some_and(|gap| gap <= AUTOMATION_GAP) {
            Writer::Automation
        } else {
            Writer::Business
        }
    }

    /// When a person of the business last wrote among the messages read, after `after` (a hand-back
    /// to the assistant: nothing before it counts) when given.
    pub(crate) fn person_last_at(&self, after: Option<OffsetDateTime>) -> Option<OffsetDateTime> {
        self.messages
            .iter()
            .filter(|m| after.is_none_or(|a| m.at > a))
            .filter(|m| self.writer(m) == Some(Writer::Person))
            .map(|m| m.at)
            .max()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn echo(gap: Option<i64>) -> Echo {
        Echo {
            linked: false,
            marked: false,
            own_text_lately: false,
            after_customer: gap.map(Duration::seconds),
        }
    }

    /// An echo is a person's only when nothing marks it as an automation's or as Jeeta's own.
    #[test]
    fn an_echo_is_a_persons_only_when_nothing_says_otherwise() {
        assert!(persons_echo(&echo(Some(6))));
        assert!(persons_echo(&echo(None)), "it follows no customer message");
        assert!(!persons_echo(&echo(Some(5))), "an instant answer");
        assert!(!persons_echo(&echo(Some(1))));
        for not in [
            Echo {
                linked: true,
                ..echo(Some(60))
            },
            Echo {
                marked: true,
                ..echo(Some(60))
            },
            Echo {
                own_text_lately: true,
                ..echo(Some(60))
            },
        ] {
            assert!(!persons_echo(&not), "{not:?}");
        }
    }

    /// A message of conversation `kind`'s by `author` in `direction`, `secs` after the epoch.
    fn at(direction: Direction, author: Author, body: &str, secs: i64) -> Message {
        Message {
            id: MessageId::new_v7(),
            workspace_id: jt_tenancy::WorkspaceId::new_v7(),
            conversation_id: jt_inbox::ConversationId::new_v7(),
            direction,
            author,
            body: body.into(),
            external_id: None,
            status: if direction == Direction::Inbound {
                jt_inbox::MsgStatus::Received
            } else {
                jt_inbox::MsgStatus::Sent
            },
            cost_minor: None,
            at: OffsetDateTime::UNIX_EPOCH + Duration::seconds(secs),
        }
    }

    /// Who wrote each of `messages` on `channel`, `sends` Jeeta's own (`true` automatic), the
    /// echoes in `marked` an automation's.
    fn writers(
        channel: Channel,
        messages: &[Message],
        sends: &[(MessageId, bool)],
        marked: &[MessageId],
    ) -> Vec<Option<Writer>> {
        let around = Around::of_parts(
            Some(channel),
            messages.to_vec(),
            sends.iter().copied().collect(),
            marked.iter().copied().collect(),
        );
        messages.iter().map(|m| around.writer(m)).collect()
    }

    /// On Instagram and TikTok an echo is a person's only by the rule: an instant one (within
    /// five seconds of the customer's message) is an automation's, so is a marked one; a late echo
    /// of Jeeta's own send is the business's, no one's in particular; one written after a while,
    /// unmarked, with no send of Jeeta's of the same words lately, is a person's.
    #[test]
    fn an_echo_on_instagram_or_tiktok_is_a_persons_only_by_the_rule() {
        for channel in [Channel::InstagramDm, Channel::TiktokDm] {
            let customer = at(Direction::Inbound, Author::Customer, "Fiyat?", 0);
            let instant = at(Direction::Outbound, Author::System, "Hoş geldiniz!", 2);
            let edge = at(Direction::Outbound, Author::System, "Merhaba!", 5);
            let marked = at(Direction::Outbound, Author::System, "Kataloğumuz", 120);
            let person = at(Direction::Outbound, Author::System, "Ben bakıyorum", 180);
            let messages = [customer, instant, edge, marked.clone(), person];
            assert_eq!(
                writers(channel, &messages, &[], &[marked.id]),
                [
                    None,
                    Some(Writer::Automation),
                    Some(Writer::Automation),
                    Some(Writer::Automation),
                    Some(Writer::Person)
                ],
                "{channel:?}"
            );
            // Jeeta sent "Gerçekçi figür 6.000 TL" (an automatic reply) and its echo came back
            // late, unlinked: no person's.
            let customer = at(Direction::Inbound, Author::Customer, "Fiyat?", 0);
            let sent = at(
                Direction::Outbound,
                Author::Agent,
                "Gerçekçi figür 6.000 TL",
                30,
            );
            let echo = at(
                Direction::Outbound,
                Author::System,
                "Gerçekçi  figür 6.000 TL",
                400,
            );
            let messages = [customer, sent.clone(), echo];
            assert_eq!(
                writers(channel, &messages, &[(sent.id, true)], &[]),
                [None, Some(Writer::Assistant), Some(Writer::Business)],
                "{channel:?}"
            );
            // The same words past the window are a person's own again.
            let customer = at(Direction::Inbound, Author::Customer, "Fiyat?", 0);
            let sent = at(Direction::Outbound, Author::Agent, "Tamam", 30);
            let echo = at(Direction::Outbound, Author::System, "Tamam", 30 + 11 * 60);
            let messages = [customer, sent.clone(), echo];
            assert_eq!(
                writers(channel, &messages, &[(sent.id, true)], &[])[2],
                Some(Writer::Person),
                "{channel:?}"
            );
        }
    }

    /// A Messenger echo is no person's, whenever it came; on WhatsApp an echo of the WhatsApp
    /// Business app's is a person's by the same rule, and a message the system stored is the
    /// business's.
    #[test]
    fn a_messenger_echo_is_no_persons_and_whatsapp_keeps_its_authors() {
        let customer = at(Direction::Inbound, Author::Customer, "Merhaba", 0);
        let late = at(Direction::Outbound, Author::System, "Ben bakıyorum", 600);
        assert_eq!(
            writers(
                Channel::Messenger,
                &[customer.clone(), late.clone()],
                &[],
                &[]
            )[1],
            Some(Writer::Business)
        );
        let system = at(Direction::Outbound, Author::System, "Hoş geldiniz", 600);
        let app = at(
            Direction::Outbound,
            Author::BusinessApp,
            "Ben bakıyorum",
            700,
        );
        let instant = at(
            Direction::Outbound,
            Author::BusinessApp,
            "Hemen dönüyoruz",
            1,
        );
        assert_eq!(
            writers(
                Channel::WhatsApp,
                &[customer, instant, system, app],
                &[],
                &[]
            ),
            [
                None,
                Some(Writer::Automation),
                Some(Writer::Business),
                Some(Writer::Person)
            ]
        );
    }

    /// A reply a person approved among the automatic replies is the assistant's; a reply a
    /// person wrote in the panel is theirs; an agent's is the assistant's. Only what a person
    /// wrote after a hand-back counts as their presence.
    #[test]
    fn an_approved_automatic_reply_is_the_assistants_and_a_hand_back_ends_a_persons_presence() {
        let user = jt_tenancy::UserId::new_v7();
        let customer = at(Direction::Inbound, Author::Customer, "Fiyat?", 0);
        let approved = at(Direction::Outbound, Author::Human(user), "6.000 TL", 60);
        let own = at(
            Direction::Outbound,
            Author::Human(user),
            "Ben yazıyorum",
            120,
        );
        let agent = at(Direction::Outbound, Author::Agent, "Merhaba", 180);
        let messages = [customer, approved.clone(), own.clone(), agent];
        let around = Around::of_parts(
            Some(Channel::InstagramDm),
            messages.to_vec(),
            [(approved.id, true), (own.id, false)].into_iter().collect(),
            HashSet::new(),
        );
        let who: Vec<_> = messages.iter().map(|m| around.writer(m)).collect();
        assert_eq!(
            who,
            [
                None,
                Some(Writer::Assistant),
                Some(Writer::Person),
                Some(Writer::Assistant)
            ]
        );
        assert_eq!(around.person_last_at(None), Some(own.at));
        assert_eq!(
            around.person_last_at(Some(own.at)),
            None,
            "handed back after it"
        );
    }

    /// Meta's `app_id`, TikTok's automatic messages and a TikTok message sent through the API mark
    /// an automation; a plain echo is unmarked.
    #[test]
    fn an_automations_marker_is_read_from_its_event() {
        let instagram = |message: Value| serde_json::json!({ "messaging": { "message": message } });
        assert!(automation_marker(&instagram(
            serde_json::json!({"mid": "m", "is_echo": true, "app_id": 1})
        )));
        assert!(!automation_marker(&instagram(
            serde_json::json!({"mid": "m", "is_echo": true, "text": "Merhaba"})
        )));
        let tiktok = |extra: Value| {
            let mut p = serde_json::json!({"surface": "tiktok_dm", "origin": "APP"});
            for (k, v) in extra.as_object().unwrap() {
                p[k] = v.clone();
            }
            p
        };
        assert!(!automation_marker(&tiktok(serde_json::json!({}))));
        assert!(automation_marker(&tiktok(
            serde_json::json!({"auto_message_type": "WELCOME_MESSAGE"})
        )));
        assert!(automation_marker(&tiktok(
            serde_json::json!({"origin": "API"})
        )));
        assert!(same_text("Merhaba,  nasılsın?", " Merhaba, nasılsın? "));
        assert!(
            !same_text("[image]", "[image]"),
            "no words, nothing to match"
        );
    }
}
