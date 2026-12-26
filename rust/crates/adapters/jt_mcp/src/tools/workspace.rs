//! `jeeta_workspace_info`, `jeeta_workspace_setup` and `jeeta_workspace_request_open`.

use jt_app::ctx::Ctx;
use jt_app::usecases::setup::{self, RequestOpenInput};
use jt_app::usecases::{Deps, workspace};
use jt_tenancy::Permission;
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::Value;
use uuid::Uuid;

use super::{NoArgs, ToolDef, args, to_json};
use crate::registry::{ToolFuture, schema_for};

pub(super) fn definitions() -> Vec<ToolDef> {
    vec![
        ToolDef {
            use_case: "workspace.info",
            description: "The workspace this API key belongs to: id, name, slug and status (only an \
                      active workspace runs gated tools), the issuer's role and the key's \
                      effective permissions. [risk: READ]",
            permissions: &[Permission::WorkspaceRead],
            schema: schema_for::<NoArgs>,
            run: info,
        },
        ToolDef {
            use_case: "workspace.setup",
            description: "How this business was started and where its first thirty days stand: \
                          intake (what it told in the welcome form: answers by question) and call \
                          (the first conversation: at, notes), steps (key, due, done, late; each \
                          proven by the records, none is ticked by hand), who can reach its \
                          accounts (two_admins, two_step, owner), agent_keys (idle: nobody came \
                          with it for a month), access_due, modules (who answers for each) and \
                          requests about personal data with the day they are due. Read it before \
                          writing the first_month review. [risk: READ]",
            permissions: &[Permission::WorkspaceRead],
            schema: schema_for::<NoArgs>,
            run: get_setup,
        },
        ToolDef {
            use_case: "workspace.request_open",
            description: "Write down that somebody asked what the business keeps of them (kind \
                          copy), or to correct (correct) or delete it (delete), as soon as a \
                          message, comment or call says so. person_id when the inbox knows them; \
                          note says who asked and where, in a line. A person answers it within \
                          thirty days, as the law asks; nothing is deleted by this and nothing is \
                          answered to them. The same open request is answered again, not doubled. \
                          [risk: WRITE]",
            permissions: &[Permission::InboxWork],
            schema: schema_for::<RequestArgs>,
            run: request_open,
        },
    ]
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct RequestArgs {
    /// `delete`, `copy` or `correct`.
    kind: String,
    /// The person it is about, from the inbox.
    #[serde(default)]
    person_id: Option<Uuid>,
    /// Who asked, where and for what, in a line (at most 1000 characters).
    note: String,
}

fn info<'a>(deps: &'a Deps, ctx: &'a Ctx, raw: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let NoArgs {} = args(raw)?;
        to_json(&workspace::info(deps, ctx).await?)
    })
}

fn get_setup<'a>(deps: &'a Deps, ctx: &'a Ctx, raw: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let NoArgs {} = args(raw)?;
        to_json(&setup::get(deps, ctx).await?)
    })
}

fn request_open<'a>(deps: &'a Deps, ctx: &'a Ctx, raw: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let a: RequestArgs = args(raw)?;
        let input = RequestOpenInput {
            kind: a.kind,
            person_id: a.person_id,
            note: a.note,
        };
        to_json(&setup::request_open(deps, ctx, input).await?)
    })
}
