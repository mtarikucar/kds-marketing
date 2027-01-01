//! The showcase (`ports::showcase`, migration `0099_showcase`). Another workspace's rows are read
//! here on purpose: a listed offer by everybody, a quote by its two sides. Row-level security says
//! the same.
use async_trait::async_trait;
use jt_app::error::AppError;
use jt_app::ports::showcase::{
    Inspection, Offer, OfferVersion, Order, PayoutAccount, Quote, Seller, SellerCheck, SellerOwner,
    ShowcaseRepo, Stop, Taking, Use, VersionState,
};
use jt_tenancy::{SystemRole, WorkspaceId};
use serde::de::DeserializeOwned;
use sqlx::PgConnection;
use uuid::Uuid;

use super::map_sqlx;
use crate::tx::PlatformTx;
use crate::uow::PgTenantRepos;

fn row<T: DeserializeOwned>(value: serde_json::Value) -> Result<T, AppError> {
    serde_json::from_value(value).map_err(|_| AppError::internal("invalid stored showcase row"))
}

fn rows<T: DeserializeOwned>(values: Vec<serde_json::Value>) -> Result<Vec<T>, AppError> {
    values.into_iter().map(row).collect()
}

fn json(value: &impl serde::Serialize) -> Result<serde_json::Value, AppError> {
    serde_json::to_value(value).map_err(|_| AppError::internal("cannot encode a showcase row"))
}

/// Whether workspace `$1` may see offer `o`: it is on the showcase, or its seller opened it to this
/// workspace before taking it off, or it paid for it.
macro_rules! seen {
    () => {
        "o.listed_version is not null and (not o.withdrawn or exists (select 1 from module_quotes q \
         where q.offer_id=o.id and q.workspace_id=$1 and q.state='open') \
         or exists (select 1 from module_orders b \
         where b.offer_id=o.id and b.workspace_id=$1 and b.state='paid'))"
    };
}

type Pair = (serde_json::Value, serde_json::Value);

fn pair((offer, version): Pair) -> Result<(Offer, OfferVersion), AppError> {
    Ok((row(offer)?, row(version)?))
}

#[async_trait]
impl ShowcaseRepo for PgTenantRepos {
    async fn listed(&mut self) -> Result<Vec<(Offer, OfferVersion)>, AppError> {
        let found: Vec<Pair> = sqlx::query_as(concat!(
            "select to_jsonb(o), to_jsonb(v) from module_offers o \
                 join module_offer_versions v on v.offer_id=o.id and v.version=o.listed_version \
                 where o.workspace_id<>$1 and ",
            seen!(),
            " order by o.updated_at desc,o.id limit 500"
        ))
        .bind(self.workspace_id().as_uuid())
        .fetch_all(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "list showcase"))?;
        found.into_iter().map(pair).collect()
    }
    async fn offer(&mut self, id: Uuid) -> Result<Option<Offer>, AppError> {
        let found: Option<serde_json::Value> = sqlx::query_scalar(concat!(
            "select to_jsonb(o) from module_offers o where o.id=$2 and (o.workspace_id=$1 or (",
            seen!(),
            "))"
        ))
        .bind(self.workspace_id().as_uuid())
        .bind(id)
        .fetch_optional(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "read offer"))?;
        found.map(row).transpose()
    }
    async fn own(&mut self) -> Result<Vec<Offer>, AppError> {
        rows(
            sqlx::query_scalar(
                "select to_jsonb(o) from module_offers o where o.workspace_id=$1 \
                 order by o.created_at desc,o.id",
            )
            .bind(self.workspace_id().as_uuid())
            .fetch_all(self.tx.conn())
            .await
            .map_err(|e| map_sqlx(e, "own offers"))?,
        )
    }
    async fn lock_own(&mut self, id: Uuid) -> Result<Option<Offer>, AppError> {
        let found: Option<serde_json::Value> = sqlx::query_scalar(
            "select to_jsonb(o) from module_offers o where o.workspace_id=$1 and o.id=$2 \
             for update",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(id)
        .fetch_optional(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "lock offer"))?;
        found.map(row).transpose()
    }
    async fn save_offer(&mut self, o: &Offer) -> Result<(), AppError> {
        sqlx::query(
            "insert into module_offers (workspace_id,id,module_id,latest_version,listed_version,\
             withdrawn,created_at,updated_at) values ($1,$2,$3,$4,$5,$6,$7,$8) \
             on conflict (id) do update set module_id=$3,latest_version=$4,\
             listed_version=$5,withdrawn=$6,updated_at=$8",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(o.id)
        .bind(&o.module_id)
        .bind(o.latest_version)
        .bind(o.listed_version)
        .bind(o.withdrawn)
        .bind(o.created_at)
        .bind(o.updated_at)
        .execute(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "save offer"))?;
        Ok(())
    }
    async fn add_version(&mut self, v: &OfferVersion) -> Result<(), AppError> {
        sqlx::query(
            "insert into module_offer_versions (workspace_id,offer_id,version,seller_name,title,\
             summary,pricing,note,package,digest,state,reason,decided_by,decided_at,created_at,\
             inspection) \
             values ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16)",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(v.offer_id)
        .bind(v.version)
        .bind(&v.seller_name)
        .bind(&v.title)
        .bind(&v.summary)
        .bind(json(&v.pricing)?)
        .bind(&v.note)
        .bind(json(&v.package)?)
        .bind(&v.digest)
        .bind(v.state.key())
        .bind(&v.reason)
        .bind(v.decided_by.map(|u| u.0))
        .bind(v.decided_at)
        .bind(v.created_at)
        .bind(v.inspection.as_ref().map(json).transpose()?)
        .execute(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "add offer version"))?;
        Ok(())
    }
    async fn version(
        &mut self,
        offer: Uuid,
        version: i32,
    ) -> Result<Option<OfferVersion>, AppError> {
        let found: Option<serde_json::Value> = sqlx::query_scalar(concat!(
            "select to_jsonb(v) from module_offer_versions v \
                 join module_offers o on o.id=v.offer_id where v.offer_id=$2 and v.version=$3 \
                 and (o.workspace_id=$1 or (o.listed_version=v.version and ",
            seen!(),
            "))"
        ))
        .bind(self.workspace_id().as_uuid())
        .bind(offer)
        .bind(version)
        .fetch_optional(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "read offer version"))?;
        found.map(row).transpose()
    }
    async fn takers(&mut self, offer: Uuid) -> Result<i64, AppError> {
        sqlx::query_scalar(
            "select count(*) from module_takings where seller_workspace_id=$1 and offer_id=$2 \
             and workspace_id<>$1 and trial_until is null and not ended",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(offer)
        .fetch_one(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "count takers"))
    }
    async fn takings(&mut self) -> Result<Vec<Taking>, AppError> {
        rows(
            sqlx::query_scalar(
                "select to_jsonb(t) from module_takings t where t.workspace_id=$1 \
                 order by t.taken_at desc,t.offer_id",
            )
            .bind(self.workspace_id().as_uuid())
            .fetch_all(self.tx.conn())
            .await
            .map_err(|e| map_sqlx(e, "list takings"))?,
        )
    }
    async fn stops(&mut self) -> Result<Vec<Stop>, AppError> {
        rows(
            sqlx::query_scalar(
                "select to_jsonb(s) from module_stops s where s.seller_workspace_id=$1 or exists \
                 (select 1 from module_takings t where t.offer_id=s.offer_id and t.workspace_id=$1) \
                 order by s.at desc,s.offer_id",
            )
            .bind(self.workspace_id().as_uuid())
            .fetch_all(self.tx.conn())
            .await
            .map_err(|e| map_sqlx(e, "stopped versions"))?,
        )
    }
    async fn save_taking(&mut self, t: &Taking) -> Result<(), AppError> {
        sqlx::query(
            "insert into module_takings (workspace_id,offer_id,seller_workspace_id,version,\
             module_id,taken_at,updated_at,trial_until,ended,keeps_version,gone_at) \
             values ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11) \
             on conflict (workspace_id,offer_id) do update set version=$4,module_id=$5,taken_at=$6,updated_at=$7,\
             trial_until=$8,ended=$9,keeps_version=$10,gone_at=$11",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(t.offer_id)
        .bind(t.seller_workspace_id.as_uuid())
        .bind(t.version)
        .bind(&t.module_id)
        .bind(t.taken_at)
        .bind(t.updated_at)
        .bind(t.trial_until)
        .bind(t.ended)
        .bind(t.keeps_version)
        .bind(t.gone_at)
        .execute(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "save taking"))?;
        Ok(())
    }
    async fn quotes(&mut self) -> Result<Vec<Quote>, AppError> {
        rows(
            sqlx::query_scalar(
                "select to_jsonb(q) from module_quotes q \
                 where q.workspace_id=$1 or q.seller_workspace_id=$1 \
                 order by q.state='closed',q.workspace_id<>$1,q.created_at desc,q.id limit 500",
            )
            .bind(self.workspace_id().as_uuid())
            .fetch_all(self.tx.conn())
            .await
            .map_err(|e| map_sqlx(e, "list quotes"))?,
        )
    }
    async fn lock_quote(&mut self, id: Uuid) -> Result<Option<Quote>, AppError> {
        let found: Option<serde_json::Value> = sqlx::query_scalar(
            "select to_jsonb(q) from module_quotes q \
             where q.id=$2 and (q.workspace_id=$1 or q.seller_workspace_id=$1) for update",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(id)
        .fetch_optional(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "lock quote"))?;
        found.map(row).transpose()
    }
    async fn add_quote(&mut self, q: &Quote) -> Result<bool, AppError> {
        let done = sqlx::query(
            "insert into module_quotes (workspace_id,id,seller_workspace_id,offer_id,title,\
             buyer_name,message,state,price_minor,answer,created_at,updated_at) \
             values ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12) \
             on conflict (workspace_id,offer_id) where state<>'closed' do nothing",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(q.id)
        .bind(q.seller_workspace_id.as_uuid())
        .bind(q.offer_id)
        .bind(&q.title)
        .bind(&q.buyer_name)
        .bind(&q.message)
        .bind(q.state.key())
        .bind(q.price_minor)
        .bind(&q.answer)
        .bind(q.created_at)
        .bind(q.updated_at)
        .execute(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "add quote"))?;
        Ok(done.rows_affected() == 1)
    }
    async fn save_quote(&mut self, q: &Quote) -> Result<(), AppError> {
        let done = sqlx::query(
            "update module_quotes set state=$3,price_minor=$4,answer=$5,updated_at=$6 \
             where id=$2 and (workspace_id=$1 or seller_workspace_id=$1)",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(q.id)
        .bind(q.state.key())
        .bind(q.price_minor)
        .bind(&q.answer)
        .bind(q.updated_at)
        .execute(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "save quote"))?;
        if done.rows_affected() == 0 {
            return Err(AppError::not_found("no such quote"));
        }
        Ok(())
    }
    async fn payout(&mut self) -> Result<Option<PayoutAccount>, AppError> {
        let ws = self.workspace_id();
        payout(self.tx.conn(), ws).await
    }
    async fn save_payout(&mut self, a: &PayoutAccount) -> Result<(), AppError> {
        sqlx::query(
            "insert into module_payout_accounts (workspace_id,name,iban,address,contact,\
             updated_at) values ($1,$2,$3,$4,$5,$6) on conflict (workspace_id) do update \
             set name=$2,iban=$3,address=$4,contact=$5,updated_at=$6",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(&a.name)
        .bind(&a.iban)
        .bind(&a.address)
        .bind(&a.contact)
        .bind(a.updated_at)
        .execute(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "save payout account"))?;
        Ok(())
    }
    async fn add_order(&mut self, order: &Order) -> Result<(), AppError> {
        sqlx::query(
            "insert into module_orders select * from jsonb_populate_record(null::module_orders, \
             $2::jsonb || jsonb_build_object('workspace_id', $1))",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(json(order)?)
        .execute(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "add module order"))?;
        Ok(())
    }
    async fn orders(&mut self) -> Result<Vec<Order>, AppError> {
        rows(
            sqlx::query_scalar(
                "select to_jsonb(b) from module_orders b \
                 where b.workspace_id=$1 or (b.seller_workspace_id=$1 and b.state<>'waiting') \
                 order by b.created_at desc,b.id limit 500",
            )
            .bind(self.workspace_id().as_uuid())
            .fetch_all(self.tx.conn())
            .await
            .map_err(|e| map_sqlx(e, "list module orders"))?,
        )
    }
}

/// Who is paid for what `ws` sells.
pub(crate) async fn payout(
    conn: &mut PgConnection,
    ws: WorkspaceId,
) -> Result<Option<PayoutAccount>, AppError> {
    let found: Option<serde_json::Value> = sqlx::query_scalar(
        "select to_jsonb(a) from module_payout_accounts a where a.workspace_id=$1",
    )
    .bind(ws.as_uuid())
    .fetch_optional(conn)
    .await
    .map_err(|e| map_sqlx(e, "read payout account"))?;
    found.map(row).transpose()
}

/// An order of any workspace, locked.
pub(crate) async fn order(conn: &mut PgConnection, id: Uuid) -> Result<Option<Order>, AppError> {
    let found: Option<serde_json::Value> = sqlx::query_scalar(
        // archtest: platform-wide
        "select to_jsonb(b) from module_orders b where b.id=$1 for update",
    )
    .bind(id)
    .fetch_optional(conn)
    .await
    .map_err(|e| map_sqlx(e, "lock module order"))?;
    found.map(row).transpose()
}

/// Writes what may change of an order ([`jt_app::ports::PlatformRepos::showcase_save_order`]).
pub(crate) async fn save_order(conn: &mut PgConnection, order: &Order) -> Result<(), AppError> {
    let done = sqlx::query(
        "update module_orders b set state=n.state,attempts=n.attempts,paid_no=n.paid_no,\
         paid_at=n.paid_at,installed_at=n.installed_at,transfer=n.transfer,\
         transfer_reason=n.transfer_reason,updated_at=n.updated_at \
         from jsonb_populate_record(null::module_orders, $3) n \
         where b.workspace_id=$1 and b.id=$2",
    )
    .bind(order.workspace_id.as_uuid())
    .bind(order.id)
    .bind(json(order)?)
    .execute(conn)
    .await
    .map_err(|e| map_sqlx(e, "save module order"))?;
    if done.rows_affected() == 0 {
        return Err(AppError::not_found("no such order"));
    }
    Ok(())
}

/// Every order that was ever paid, the newest payment first.
pub(crate) async fn paid_orders(tx: &mut PlatformTx<'_>) -> Result<Vec<Order>, AppError> {
    // archtest: platform-wide
    rows(sqlx::query_scalar("select to_jsonb(b) from module_orders b where b.state<>'waiting' order by b.paid_at desc,b.id")
        .fetch_all(tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "paid module orders"))?)
}

/// The trials that ended by `now` with the module still standing.
pub(crate) async fn trials_over(
    tx: &mut PlatformTx<'_>,
    now: time::OffsetDateTime,
) -> Result<Vec<Taking>, AppError> {
    // archtest: platform-wide
    rows(sqlx::query_scalar("select to_jsonb(t) from module_takings t where t.trial_until<=$1 and not t.ended order by t.trial_until limit 200")
        .bind(now)
        .fetch_all(tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "ended trials"))?)
}

/// What the active businesses have of the showcase.
pub(crate) async fn in_use(tx: &mut PlatformTx<'_>) -> Result<Use, AppError> {
    // archtest: platform-wide
    let registries: Vec<(Uuid, Option<serde_json::Value>)> = sqlx::query_as("select w.id, m.data from workspaces w left join workspace_modules m on m.workspace_id=w.id where w.status='active' and w.parent_id is null")
        .fetch_all(tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "registries in use"))?;
    // archtest: platform-wide
    let takings = rows(sqlx::query_scalar("select to_jsonb(t) from module_takings t join workspaces w on w.id=t.workspace_id where w.status='active' and t.workspace_id<>t.seller_workspace_id and not t.ended")
        .fetch_all(tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "takings in use"))?)?;
    // archtest: platform-wide
    let first: Vec<(Uuid, time::OffsetDateTime)> = sqlx::query_as("select offer_id, min(decided_at) from module_offer_versions where state='listed' and decided_at is not null group by offer_id")
        .fetch_all(tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "first listings"))?;
    Ok(Use {
        registries: (registries.into_iter())
            .map(|(id, data)| (WorkspaceId(id), data))
            .collect(),
        takings,
        first_listed: first.into_iter().collect(),
    })
}

/// The versions that wait for the showcase's reviewer, the oldest first.
pub(crate) async fn pending(
    tx: &mut PlatformTx<'_>,
) -> Result<Vec<(Offer, OfferVersion)>, AppError> {
    // archtest: platform-wide
    let found: Vec<Pair> = sqlx::query_as("select to_jsonb(o), to_jsonb(v) from module_offers o join module_offer_versions v on v.offer_id=o.id and v.version=o.latest_version where v.state='pending' and not o.withdrawn order by v.created_at,o.id limit 200")
        .fetch_all(tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "pending offers"))?;
    found.into_iter().map(pair).collect()
}

/// The offers on the showcase, the newest first.
pub(crate) async fn on_show(
    tx: &mut PlatformTx<'_>,
) -> Result<Vec<(Offer, OfferVersion)>, AppError> {
    // archtest: platform-wide
    let found: Vec<Pair> = sqlx::query_as("select to_jsonb(o), to_jsonb(v) from module_offers o join module_offer_versions v on v.offer_id=o.id and v.version=o.listed_version where not o.withdrawn order by o.updated_at desc,o.id limit 500")
        .fetch_all(tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "listed offers"))?;
    found.into_iter().map(pair).collect()
}

/// A version that waits for the reviewer or is listed, locked.
pub(crate) async fn lock_version(
    conn: &mut PgConnection,
    offer: Uuid,
    version: i32,
) -> Result<Option<(Offer, OfferVersion)>, AppError> {
    // archtest: platform-wide
    let found: Option<Pair> = sqlx::query_as("select to_jsonb(o), to_jsonb(v) from module_offers o join module_offer_versions v on v.offer_id=o.id where o.id=$1 and v.version=$2 and ((v.version=o.latest_version and v.state='pending') or v.version=o.listed_version) and not o.withdrawn for update")
        .bind(offer)
        .bind(version)
        .fetch_optional(conn)
        .await
        .map_err(|e| map_sqlx(e, "lock offer version"))?;
    found.map(pair).transpose()
}

/// A version, whatever became of it.
pub(crate) async fn any_version(
    conn: &mut PgConnection,
    offer: Uuid,
    version: i32,
) -> Result<Option<OfferVersion>, AppError> {
    let found: Option<serde_json::Value> = sqlx::query_scalar(
        // archtest: platform-wide
        "select to_jsonb(v) from module_offer_versions v where v.offer_id=$1 and v.version=$2",
    )
    .bind(offer)
    .bind(version)
    .fetch_optional(conn)
    .await
    .map_err(|e| map_sqlx(e, "read any version"))?;
    found.map(row).transpose()
}

pub(crate) async fn all_stops(conn: &mut PgConnection) -> Result<Vec<Stop>, AppError> {
    // archtest: platform-wide
    let found =
        sqlx::query_scalar("select to_jsonb(s) from module_stops s order by s.at desc,s.offer_id")
            .fetch_all(conn)
            .await
            .map_err(|e| map_sqlx(e, "all stopped versions"))?;
    rows(found)
}

pub(crate) async fn stop(conn: &mut PgConnection, s: &Stop) -> Result<(), AppError> {
    sqlx::query(
        "insert into module_stops (seller_workspace_id,offer_id,version,why,at) values ($1,$2,$3,$4,$5) \
         on conflict (offer_id,version) do update set why=$4",
    )
    .bind(s.seller_workspace_id.as_uuid())
    .bind(s.offer_id)
    .bind(s.version)
    .bind(&s.why)
    .bind(s.at)
    .execute(conn)
    .await
    .map_err(|e| map_sqlx(e, "stop a version"))?;
    Ok(())
}

pub(crate) async fn unstop(
    conn: &mut PgConnection,
    offer: Uuid,
    version: i32,
) -> Result<(), AppError> {
    // archtest: platform-wide
    sqlx::query("delete from module_stops where offer_id=$1 and version=$2")
        .bind(offer)
        .bind(version)
        .execute(conn)
        .await
        .map_err(|e| map_sqlx(e, "let a version run again"))?;
    Ok(())
}

/// Who owns `ws` now, and the reviewer's check of it.
pub(crate) async fn seller(conn: &mut PgConnection, ws: WorkspaceId) -> Result<Seller, AppError> {
    let owners = sqlx::query_as::<_, (Uuid, String)>(
        "select u.id, u.email from memberships m \
         join roles r on r.id=m.role_id and r.workspace_id=m.workspace_id \
         join users u on u.id=m.user_id \
         where m.workspace_id=$1 and m.status='active' and r.is_system and r.key=$2 \
         order by m.created_at,m.id",
    )
    .bind(ws.as_uuid())
    .bind(SystemRole::Owner.key())
    .fetch_all(&mut *conn)
    .await
    .map_err(|e| map_sqlx(e, "a seller's owners"))?;
    let check: Option<serde_json::Value> = sqlx::query_scalar(
        "select to_jsonb(c) from seller_checks c where c.seller_workspace_id=$1",
    )
    .bind(ws.as_uuid())
    .fetch_optional(conn)
    .await
    .map_err(|e| map_sqlx(e, "a seller's check"))?;
    let owner = |(id, email): (Uuid, String)| SellerOwner {
        user_id: id.into(),
        email,
    };
    Ok(Seller {
        owners: owners.into_iter().map(owner).collect(),
        check: check.map(row).transpose()?,
    })
}

pub(crate) async fn check_seller(
    conn: &mut PgConnection,
    ws: WorkspaceId,
    check: Option<&SellerCheck>,
) -> Result<(), AppError> {
    let Some(c) = check else {
        return sqlx::query("delete from seller_checks where seller_workspace_id=$1")
            .bind(ws.as_uuid())
            .execute(conn)
            .await
            .map(drop)
            .map_err(|e| map_sqlx(e, "take a seller's check back"));
    };
    sqlx::query(
        "insert into seller_checks (seller_workspace_id,who,owners,by_user,at) values ($1,$2,$3,$4,$5) \
         on conflict (seller_workspace_id) do update set who=$2,owners=$3,by_user=$4,at=$5",
    )
    .bind(ws.as_uuid())
    .bind(&c.who)
    .bind(json(&c.owners)?)
    .bind(c.by_user.as_uuid())
    .bind(c.at)
    .execute(conn)
    .await
    .map(drop)
    .map_err(|e| map_sqlx(e, "check a seller"))
}

/// Keeps what the inspection found ([`jt_app::ports::PlatformRepos::showcase_inspected`]).
pub(crate) async fn inspected(
    conn: &mut PgConnection,
    offer: Uuid,
    version: i32,
    found: &Inspection,
) -> Result<(), AppError> {
    // archtest: platform-wide
    sqlx::query("update module_offer_versions set inspection=$3 where offer_id=$1 and version=$2")
        .bind(offer)
        .bind(version)
        .bind(json(found)?)
        .execute(conn)
        .await
        .map_err(|e| map_sqlx(e, "keep an inspection"))?;
    Ok(())
}

/// Writes the reviewer's answer ([`jt_app::ports::PlatformRepos::showcase_decide`]).
pub(crate) async fn decide(conn: &mut PgConnection, v: &OfferVersion) -> Result<(), AppError> {
    let ws = v.workspace_id.as_uuid();
    sqlx::query(
        "update module_offer_versions set state=$4,reason=$5,decided_by=$6,decided_at=$7 \
         where workspace_id=$1 and offer_id=$2 and version=$3",
    )
    .bind(ws)
    .bind(v.offer_id)
    .bind(v.version)
    .bind(v.state.key())
    .bind(&v.reason)
    .bind(v.decided_by.map(|u| u.0))
    .bind(v.decided_at)
    .execute(&mut *conn)
    .await
    .map_err(|e| map_sqlx(e, "decide offer version"))?;
    if v.state == VersionState::Listed {
        sqlx::query(
            "update module_offers set listed_version=$3,updated_at=$4 \
             where workspace_id=$1 and id=$2",
        )
        .bind(ws)
        .bind(v.offer_id)
        .bind(v.version)
        .bind(v.decided_at)
        .execute(&mut *conn)
        .await
        .map_err(|e| map_sqlx(e, "list offer"))?;
    } else {
        sqlx::query(
            "update module_offers set listed_version=null \
             where workspace_id=$1 and id=$2 and listed_version=$3",
        )
        .bind(ws)
        .bind(v.offer_id)
        .bind(v.version)
        .execute(&mut *conn)
        .await
        .map_err(|e| map_sqlx(e, "take offer off"))?;
    }
    Ok(())
}
