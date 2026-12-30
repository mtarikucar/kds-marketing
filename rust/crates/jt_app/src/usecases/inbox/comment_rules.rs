//! Comment rules (`inbox.comment_rules.*`): what a comment that carries a keyword is answered
//! with, privately. The classic use is "comment WORD and the link comes to your messages".
//!
//! A rule is a record of the inbox ([`CommentRule`], in the workspace's inbox policy): its
//! keywords, the post and the account it is for (or any), the private text, and a public line
//! under the comment when it has one. Jeeta matches; whoever sits in the inbox sends:
//! [`due`] lists the comments a rule answers that have no private reply yet and whose private
//! window is still open, each with the text to send, and the send itself is `inbox.reply` with
//! the item and `visibility: private`, under every fence a reply has (once per comment, inside
//! the platform's window, the text's own rules). A rule marked `auto` is sent by the community
//! job as the comment arrives (`super::community::tick`), under the same fences.
//!
//! [`list`] reads the rules with what each brought over the last days: comments matched, private
//! replies sent, still waiting.
//!
//! Matching folds both sides (case, Turkish letters, punctuation) and looks for a keyword as
//! whole words. The first active rule in the list that matches a comment is its rule.

use std::collections::BTreeMap;

use jt_inbox::{ConversationId, Moderation, PublicItem, PublicItemId, PublicSubjectId};
use jt_tenancy::Permission;
use serde::{Deserialize, Serialize};
use serde_json::json;
use time::{Duration, OffsetDateTime};

use super::record;
use crate::ctx::Ctx;
use crate::error::AppError;
use crate::ports::inbox::MAX_INBOX_PAGE;
use crate::ports::{CommentRule, TenantRepos};
use crate::usecases::{Deps, invalid};

/// The most rules a workspace keeps.
pub const MAX_COMMENT_RULES: usize = 50;
/// The most keywords of one rule.
pub const MAX_RULE_KEYWORDS: usize = 20;
const MAX_KEY: usize = 60;
const MAX_PRIVATE_TEXT: usize = 1_000;
const MAX_PUBLIC_TEXT: usize = 300;
/// How far back the funnel and the due list look: a private reply's longest window.
pub const RULE_WINDOW: Duration = Duration::days(7);

/// Whether folded `text` carries folded `keyword` as whole words.
pub fn carries(text: &str, keyword: &str) -> bool {
    !keyword.is_empty() && format!(" {text} ").contains(&format!(" {keyword} "))
}

/// The first active rule of `rules` that answers a comment with `text` on post `subject` of
/// account `capability`.
pub fn rule_for<'a>(
    rules: &'a [CommentRule],
    capability: jt_capability::CapabilityId,
    subject: Option<&str>,
    text: &str,
) -> Option<&'a CommentRule> {
    let text = jt_studio::fold(text);
    rules.iter().find(|r| {
        r.active
            && r.capability_id.is_none_or(|c| c == capability)
            && r.subject_external_id
                .as_deref()
                .is_none_or(|s| subject == Some(s))
            && r.keywords.iter().any(|k| carries(&text, k))
    })
}

fn cleaned(rules: Vec<CommentRule>) -> Result<Vec<CommentRule>, AppError> {
    if rules.len() > MAX_COMMENT_RULES {
        return Err(invalid("rules", "at most 50 rules"));
    }
    let mut out: Vec<CommentRule> = Vec::with_capacity(rules.len());
    for mut r in rules {
        r.key = r.key.trim().to_owned();
        if r.key.is_empty() || r.key.chars().count() > MAX_KEY {
            return Err(invalid("key", "1 to 60 characters"));
        }
        if out.iter().any(|o| o.key == r.key) {
            return Err(invalid("key", "used twice"));
        }
        let mut keywords: Vec<String> = r
            .keywords
            .iter()
            .map(|k| jt_studio::fold(k))
            .filter(|k| !k.is_empty())
            .collect();
        keywords.sort();
        keywords.dedup();
        if keywords.is_empty()
            || keywords.len() > MAX_RULE_KEYWORDS
            || keywords.iter().any(|k| k.chars().count() > MAX_KEY)
        {
            return Err(invalid("keywords", "1 to 20 words or phrases"));
        }
        r.keywords = keywords;
        r.private_text = r.private_text.trim().to_owned();
        if r.private_text.is_empty() || r.private_text.chars().count() > MAX_PRIVATE_TEXT {
            return Err(invalid("private_text", "1 to 1000 characters"));
        }
        r.public_text = r
            .public_text
            .map(|t| t.trim().to_owned())
            .filter(|t| !t.is_empty());
        if r.public_text
            .as_deref()
            .is_some_and(|t| t.chars().count() > MAX_PUBLIC_TEXT)
        {
            return Err(invalid("public_text", "at most 300 characters"));
        }
        r.subject_external_id = r
            .subject_external_id
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty());
        if r.subject_external_id
            .as_deref()
            .is_some_and(|s| s.chars().count() > jt_inbox::public::MAX_EXTERNAL_ID_CHARS)
        {
            return Err(invalid("subject_external_id", "too_long"));
        }
        out.push(r);
    }
    Ok(out)
}

/// What a rule brought over [`RULE_WINDOW`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct RuleFunnel {
    /// Comments the rule answers.
    pub matched: usize,
    /// Of those, the ones sent their private reply.
    pub private_sent: usize,
    /// Of those, the ones still owed it and still inside the private window.
    pub waiting: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct RuleOut {
    #[serde(flatten)]
    pub rule: CommentRule,
    pub funnel: RuleFunnel,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct RulesOut {
    pub rules: Vec<RuleOut>,
    /// The days the funnels look back.
    pub window_days: i64,
}

/// A comment a rule answers and that is still owed its private reply.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct DueOut {
    pub item_id: PublicItemId,
    pub conversation_id: ConversationId,
    pub rule: String,
    pub comment: String,
    pub private_text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub public_text: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    pub private_reply_until: OffsetDateTime,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct DueList {
    pub due: Vec<DueOut>,
}

struct Matched {
    item: PublicItem,
    rule: usize,
    text: String,
}

/// The window's comments with the rule each one answers.
async fn matched(
    r: &mut dyn TenantRepos,
    rules: &[CommentRule],
    now: OffsetDateTime,
) -> Result<Vec<Matched>, AppError> {
    if !rules.iter().any(|rule| rule.active) {
        return Ok(Vec::new());
    }
    let items = r
        .public_items()
        .since(now - RULE_WINDOW, MAX_INBOX_PAGE)
        .await?;
    let mut subjects: BTreeMap<PublicSubjectId, String> = BTreeMap::new();
    let mut out = Vec::new();
    for item in items {
        let subject = match item.subject_id {
            Some(id) => {
                if !subjects.contains_key(&id)
                    && let Some(s) = r.public_subjects().get(id).await?
                {
                    subjects.insert(id, s.external_id);
                }
                subjects.get(&id).cloned()
            }
            None => None,
        };
        let Some(message) = r.messages().get(item.message_id).await? else {
            continue;
        };
        let Some(rule) = rule_for(rules, item.capability_id, subject.as_deref(), &message.body)
        else {
            continue;
        };
        let rule = rules
            .iter()
            .position(|x| x.key == rule.key)
            .expect("the rule is of the list");
        out.push(Matched {
            item,
            rule,
            text: message.body,
        });
    }
    Ok(out)
}

fn owed(item: &PublicItem, now: OffsetDateTime) -> bool {
    item.private_reply_message_id.is_none()
        && item.moderation == Moderation::Visible
        && item.private_reply_until.is_some_and(|until| now <= until)
}

/// `inbox.comment_rules.list`: the rules, each with its funnel.
pub async fn list(deps: &Deps, ctx: &Ctx) -> Result<RulesOut, AppError> {
    ctx.require_any(&[Permission::InboxWork, Permission::InboxManage])?;
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    let rules = r.workspace_policy().read().await?.inbox.comment_rules;
    let mut funnels = vec![RuleFunnel::default(); rules.len()];
    for m in matched(r.as_mut(), &rules, ctx.now).await? {
        let f = &mut funnels[m.rule];
        f.matched += 1;
        if m.item.private_reply_message_id.is_some() {
            f.private_sent += 1;
        } else if owed(&m.item, ctx.now) {
            f.waiting += 1;
        }
    }
    Ok(RulesOut {
        rules: rules
            .into_iter()
            .zip(funnels)
            .map(|(rule, funnel)| RuleOut { rule, funnel })
            .collect(),
        window_days: RULE_WINDOW.whole_days(),
    })
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetInput {
    /// The whole list: it replaces the one that stands.
    pub rules: Vec<CommentRule>,
}

/// `inbox.comment_rules.set`: replaces the workspace's rules.
pub async fn set(deps: &Deps, ctx: &Ctx, input: SetInput) -> Result<RulesOut, AppError> {
    ctx.require(Permission::InboxManage)?;
    let rules = cleaned(input.rules)?;
    {
        let mut r = deps.uow.tenant(ctx.workspace_id).await?;
        for id in rules.iter().filter_map(|rule| rule.capability_id) {
            if r.capabilities().find(id).await?.is_none() {
                return Err(AppError::not_found_with(
                    "no such account",
                    json!({"field": "capability_id"}),
                ));
            }
        }
        let mut policy = r.workspace_policy().get().await?;
        policy.inbox.comment_rules = rules.clone();
        r.workspace_policy().set(policy, ctx.now).await?;
        record(
            r.as_mut(),
            ctx,
            "inbox.comment_rules.set",
            "workspace",
            ctx.workspace_id,
            json!({"keys": rules.iter().map(|rule| &rule.key).collect::<Vec<_>>()}),
        )
        .await?;
        r.commit().await?;
    }
    list(deps, ctx).await
}

/// The comments a rule that sends by itself answers: owed, no older than `within`, and not
/// unwanted ones. One the platform reported late stays with the agents ([`due`]).
pub(crate) async fn sent_by_itself(
    r: &mut dyn TenantRepos,
    rules: &[CommentRule],
    now: OffsetDateTime,
    within: Duration,
) -> Result<Vec<DueOut>, AppError> {
    Ok(matched(r, rules, now)
        .await?
        .into_iter()
        .filter(|m| {
            rules[m.rule].auto
                && owed(&m.item, now)
                && now - m.item.created_at <= within
                && !m.item.label.is_some_and(|l| l.unwanted() || l.negative())
        })
        .filter_map(|m| due_out(&rules[m.rule], m))
        .collect())
}

fn due_out(rule: &CommentRule, m: Matched) -> Option<DueOut> {
    Some(DueOut {
        item_id: m.item.id,
        conversation_id: m.item.conversation_id,
        rule: rule.key.clone(),
        comment: m.text,
        private_text: rule.private_text.clone(),
        public_text: rule.public_text.clone(),
        private_reply_until: m.item.private_reply_until?,
    })
}

/// `inbox.comment_rules.due`: the comments owed a rule's private reply, the ones whose window
/// closes first first.
pub async fn due(deps: &Deps, ctx: &Ctx) -> Result<DueList, AppError> {
    ctx.require(Permission::InboxWork)?;
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    let rules = r.workspace_policy().read().await?.inbox.comment_rules;
    let mut due: Vec<DueOut> = matched(r.as_mut(), &rules, ctx.now)
        .await?
        .into_iter()
        .filter(|m| owed(&m.item, ctx.now))
        .filter_map(|m| due_out(&rules[m.rule], m))
        .collect();
    due.sort_by_key(|d| (d.private_reply_until, d.item_id));
    Ok(DueList { due })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(key: &str, keywords: &[&str]) -> CommentRule {
        CommentRule {
            key: key.into(),
            keywords: keywords.iter().map(|k| jt_studio::fold(k)).collect(),
            capability_id: None,
            subject_external_id: None,
            private_text: "Link".into(),
            public_text: None,
            active: true,
            auto: false,
        }
    }

    #[test]
    fn a_keyword_matches_as_whole_words_whatever_the_case_and_letters() {
        let cap = jt_capability::CapabilityId::new_v7();
        let mut post = rule("katalog", &["KATALOG", "fiyat listesi"]);
        post.subject_external_id = Some("p1".into());
        let rules = vec![post, rule("fiyat", &["Fiyat"])];
        let of = |subject, text| rule_for(&rules, cap, subject, text).map(|r| r.key.as_str());
        assert_eq!(of(Some("p1"), "Katalog!! lütfen"), Some("katalog"));
        assert_eq!(
            of(Some("p1"), "FİYAT   listesi alabilir miyim"),
            Some("katalog")
        );
        // Another post: the first rule is not for it, the second is for any.
        assert_eq!(of(Some("p2"), "katalog"), None);
        assert_eq!(of(Some("p2"), "Fiyat?"), Some("fiyat"));
        // Part of a word is not the word.
        assert_eq!(of(None, "fiyatlar"), None);
        let mut off = rules.clone();
        off[1].active = false;
        assert_eq!(rule_for(&off, cap, None, "fiyat"), None);
    }

    #[test]
    fn a_rule_list_is_cleaned_or_refused() {
        let mut twice = vec![rule("a", &["x"]), rule("a", &["y"])];
        assert!(cleaned(twice.clone()).is_err());
        twice[1].key = "b".into();
        twice[1].keywords = vec!["  İndirim ".into(), "indirim".into()];
        let ok = cleaned(twice).unwrap();
        assert_eq!(ok[1].keywords, vec!["indirim".to_owned()]);
        assert!(cleaned(vec![rule("c", &["!!"])]).is_err());
    }
}
