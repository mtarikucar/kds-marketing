//! `jeeta_api_keys_create`, `jeeta_api_keys_list`, `jeeta_api_keys_set_scopes` and
//! `jeeta_api_keys_revoke`.

use jt_app::ctx::Ctx;
use jt_app::usecases::Deps;
use jt_app::usecases::api_keys::{self, CreateKey};
use jt_tenancy::{ApiKeyId, Permission};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use super::{NoArgs, ToolDef, args, listed, to_json};
use crate::registry::{ToolFuture, schema_for};

pub(super) fn definitions() -> Vec<ToolDef> {
    vec![
        ToolDef {
            use_case: "api_keys.create",
            description: "Issue a new API key for this workspace with a name and scopes the \
                          caller holds itself (none: all of them). Returns the key with its \
                          plaintext, which is shown only this once. [risk: WRITE]",
            permissions: &[Permission::ApiKeysManage],
            schema: schema_for::<CreateArgs>,
            run: create,
        },
        ToolDef {
            use_case: "api_keys.list",
            description: "List the workspace's API keys, active and revoked, with their names, \
                          display prefixes, scopes and last use; never their secrets. Returns \
                          {keys: [...]}. [risk: READ]",
            permissions: &[Permission::ApiKeysManage],
            schema: schema_for::<NoArgs>,
            run: list,
        },
        ToolDef {
            use_case: "api_keys.set_scopes",
            description: "Change what an API key may do, by id: scopes is the whole new list \
                          (read the present one with jeeta_api_keys_list), and what it adds must \
                          be the caller's own. The key stays the same and acts with the new list \
                          from its next call. A connection a person approved (oauth) is connected \
                          again instead. Returns the key. [risk: WRITE]",
            permissions: &[Permission::ApiKeysManage],
            schema: schema_for::<ScopesArgs>,
            run: set_scopes,
        },
        ToolDef {
            use_case: "api_keys.revoke",
            description: "Revoke an API key by id; it stops authenticating at once, including \
                          the key making this call. [risk: DESTRUCTIVE]",
            permissions: &[Permission::ApiKeysManage],
            schema: schema_for::<KeyArgs>,
            run: revoke,
        },
    ]
}

/// A new key.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct CreateArgs {
    /// A name of at most 64 characters, e.g. "CI".
    name: String,
    /// Permission keys the key may use; omitted or empty: every permission the caller holds.
    #[serde(default)]
    #[schemars(schema_with = "super::permission_keys_schema")]
    scopes: Vec<String>,
}

/// Which key.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct KeyArgs {
    /// The key id, from jeeta_api_keys_list.
    key_id: Uuid,
}

/// What a key may do from now on.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ScopesArgs {
    /// The key id, from jeeta_api_keys_list.
    key_id: Uuid,
    /// Every permission key it may use; at least one.
    #[schemars(schema_with = "super::permission_keys_schema")]
    scopes: Vec<String>,
}

fn create<'a>(deps: &'a Deps, ctx: &'a Ctx, raw: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let CreateArgs { name, scopes } = args(raw)?;
        to_json(&api_keys::create(deps, ctx, CreateKey { name, scopes }).await?)
    })
}

fn list<'a>(deps: &'a Deps, ctx: &'a Ctx, raw: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let NoArgs {} = args(raw)?;
        listed("keys", &api_keys::list(deps, ctx).await?)
    })
}

fn set_scopes<'a>(deps: &'a Deps, ctx: &'a Ctx, raw: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let ScopesArgs { key_id, scopes } = args(raw)?;
        to_json(&api_keys::set_scopes(deps, ctx, ApiKeyId(key_id), &scopes).await?)
    })
}

fn revoke<'a>(deps: &'a Deps, ctx: &'a Ctx, raw: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let KeyArgs { key_id } = args(raw)?;
        api_keys::revoke(deps, ctx, ApiKeyId(key_id)).await?;
        Ok(json!({ "key_id": key_id, "revoked": true }))
    })
}
