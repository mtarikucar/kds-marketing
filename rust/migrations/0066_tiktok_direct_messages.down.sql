-- Reverts 0066_tiktok_direct_messages: `oauth_pending.app` as 0042 made it, `inbox_mask_personal`
-- as 0062 wrote it and `inbox_event_person` as 0060 wrote it. The release before does not know
-- the `tiktok_dm` identity kind and cannot read such a row: while one is stored the rollback is
-- refused, before anything changes, and this migration stays (docs/operations/deployment.md
-- gives the data step that comes first). Pending TikTok Business Messaging flows keep the widened
-- constraint while any remain (they expire within 30 minutes and the purge job deletes them; run
-- this again then). Connected `tiktok_dm` capabilities, their conversations and messages are not
-- touched: no constraint names their kind, and the release before reads them as a kind it does
-- not serve. Functions and a constraint only: no row changes. Repeatable.
do $$ declare previous text; has_rows boolean; begin
    previous := current_setting('app.platform', true);
    perform set_config('app.platform', 'on', true);
    lock table identities in share row exclusive mode;
    select exists(select 1 from identities where channel = 'tiktok_dm') into has_rows;
    if has_rows then
        raise exception 'tiktok direct messages rollback refused: identities holds tiktok_dm rows that the release before cannot read';
    end if;
    select exists(select 1 from oauth_pending where app = 'tiktok_dm') into has_rows;
    if not has_rows then
        alter table oauth_pending drop constraint if exists oauth_pending_app_check;
        alter table oauth_pending add constraint oauth_pending_app_check
            check (app in ('meta', 'instagram', 'x', 'tiktok', 'linkedin', 'google', 'tiktok_ads'));
    end if;
    perform set_config('app.platform', coalesce(previous, ''), true);
end $$;

create or replace function inbox_mask_personal(v jsonb) returns jsonb language plpgsql immutable as $$
declare result jsonb; k text; item jsonb;
begin
    if jsonb_typeof(v) = 'object' then
        result := '{}'::jsonb;
        for k, item in select key, value from jsonb_each(v) loop
            if (k = 'source' and v->>'scenario' = 'cdr') or k = any(array['name','display_name','company','phone','email','body','text','product',
                'from','to','recipient','sender','contact','subject','attachments','file_ref','location',
                'customer_num','customer_name','recipient_id','wa_id','note','title','address','field_data',
                'image','audio','video','document','sticker','contacts','url','link',
                'raw','row','recording','crm_id','internal_num','destination',
                'author','provider_item','username','userName','customerName',
                'thread','phone_number','full_name','first_name',
                'from_user_id','recipient_user_id','previous_user_id','to_user_id','parent_user_id',
                'from_parent_user_id','to_parent_user_id','recipient_parent_user_id',
                'previous_parent_user_id','recipient_participant_user_id',
                'response_json','product_items'])
                or (k = 'message' and jsonb_typeof(item) = 'string') then
                result := result || jsonb_build_object(k, '');
            elsif k in ('system', 'context') and jsonb_typeof(item) = 'object' then
                -- A WhatsApp system message (a number or a user id changed) and a shared history
                -- message's context name the customer by bare keys.
                result := result || jsonb_build_object(k, inbox_mask_personal(item) || coalesce(
                    (select jsonb_object_agg(inner_key, '""'::jsonb) from jsonb_object_keys(item) inner_key
                     where inner_key = any(array['user_id','new_wa_id','customer','identity'])),
                    '{}'::jsonb));
            else result := result || jsonb_build_object(k, inbox_mask_personal(item)); end if;
        end loop;
        return result;
    elsif jsonb_typeof(v) = 'array' then
        select coalesce(jsonb_agg(inbox_mask_personal(value)), '[]'::jsonb) into result from jsonb_array_elements(v);
        return result;
    end if;
    return v;
end;
$$;

create or replace function inbox_event_person(ws uuid, cap uuid, p jsonb, person uuid)
returns boolean language sql stable as $$
    select p->>'person_id' = person::text or exists (
        select 1 from messages m
        join conversations c on c.workspace_id=m.workspace_id and c.id=m.conversation_id
        join capabilities k on k.workspace_id=c.workspace_id and k.id=c.capability_id
        where m.workspace_id=ws and c.person_id=person and c.capability_id=cap
          and k.kind_key='mailbox' and m.direction='outbound' and m.external_id=p->>'message_id'
    ) or exists (
        select 1 from outbox o
        join conversations c on c.workspace_id=o.workspace_id and c.id=o.conversation_id
        join capabilities k on k.workspace_id=o.workspace_id and k.id=o.capability_id
        where o.workspace_id=ws and c.person_id=person and o.capability_id=cap
          and k.kind_key='mailbox' and o.intent#>>'{mail,message_id}'=p->>'message_id'
    ) or exists (
        select 1 from identities i
        left join capabilities c on c.workspace_id = i.workspace_id and c.id = cap
        cross join lateral (select case c.kind_key
            when 'mailbox' then 'email' when 'sms_line' then 'phone' when 'netgsm_pbx' then 'phone'
            when 'whatsapp_cloud' then 'phone' when 'messenger' then 'messenger'
            when 'facebook_page' then 'messenger' when 'instagram' then 'instagram_dm'
            when 'instagram_dm' then 'instagram_dm' end channel) namespace
        cross join lateral (select case
            when p#>>'{public,kind}' = 'comment' and c.kind_key in ('instagram','instagram_dm')
                then 'instagram_commenter'
            when p#>>'{public,kind}' = 'comment' and c.kind_key in ('facebook_page','messenger')
                then 'facebook_commenter'
            end channel) public_namespace
        cross join lateral (values
            (p->>'from', namespace.channel), (p->>'to', namespace.channel),
            (p->>'recipient', case p->>'channel' when 'EPOSTA' then 'email'
                when 'MESAJ' then 'phone' when 'ARAMA' then 'phone' else namespace.channel end),
            (p->>'customer_num', 'phone'),
            (case when p->>'scenario'='cdr' then p->>'source' end, 'phone'),
            (case when p->>'scenario'='cdr' then p->>'destination' end, 'phone'),
            (p->>'email', 'email'), (p->>'phone', 'phone'), (p#>>'{message,from}', 'phone'),
            (p#>>'{messaging,sender,id}', namespace.channel),
            (p#>>'{messaging,recipient,id}', namespace.channel),
            (p#>>'{sender,id}', namespace.channel), (p#>>'{recipient,id}', namespace.channel),
            (p#>>'{status,recipient_id}', 'phone'),
            -- A WhatsApp customer's business-scoped user id (0060): the sender of a message
            -- written with or without the number, its contact, a status's recipient.
            (p#>>'{message,from_user_id}', 'whatsapp_user'),
            (p#>>'{contact,user_id}', 'whatsapp_user'),
            -- Beside the WhatsApp Business app: what the business wrote them, their history, the
            -- app's contact.
            (p#>>'{echo,to_user_id}', 'whatsapp_user'),
            (p#>>'{history_message,from_user_id}', 'whatsapp_user'),
            (p#>>'{history_message,to_user_id}', 'whatsapp_user'),
            (p#>>'{state_sync,contact,user_id}', 'whatsapp_user'),
            (p#>>'{status,recipient_user_id}', 'whatsapp_user'),
            -- A number onboarded beside the WhatsApp Business app (0024): its shared history (the
            -- thread is the customer's number), what the business wrote from the app, and the
            -- app's contacts.
            (p->>'thread', 'phone'), (p#>>'{history_message,from}', 'phone'),
            (p#>>'{history_message,to}', 'phone'), (p#>>'{echo,to}', 'phone'),
            (p#>>'{state_sync,contact,phone_number}', 'phone'),
            -- A public item's author (0019).
            (coalesce(nullif(p#>>'{public,author,id}', ''),
                case p#>>'{public,kind}' when 'comment' then 'c:' end
                    || (p#>>'{public,external_id}')), public_namespace.channel)
        ) candidates(candidate, channel)
        cross join lateral (select regexp_replace(candidate, '[^0-9]', '', 'g') digits) d
        where i.workspace_id = ws and i.person_id = person and candidate is not null
        and i.channel = candidates.channel
        and case when i.channel = 'email' then exists (
            -- To/From may be an RFC mailbox list, including display names and angle addresses.
            select 1 from regexp_matches(candidate, '[^[:space:]<>,;:"]+@[^[:space:]<>,;:"]+', 'g') address
            where i.value_normalized = lower(address[1])
        ) else i.value_normalized = case i.channel
            when 'phone' then '+' || case when btrim(candidate) not like '+%' and length(digits)=11
                and digits like '0%' then '90' || substr(digits,2) else digits end
            -- A business-scoped user id is kept as Meta gives it, never scoped to an account.
            when 'whatsapp_user' then btrim(candidate)
            else c.external_id || ':' || btrim(candidate) end end
    )
$$;
