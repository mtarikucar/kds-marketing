-- Reverts 0062_chat_content_every_kind: `message_media`'s reasons as 0055 made them,
-- `inbound_events_guard` as 0008 wrote it and `inbox_mask_personal` as 0060 wrote it. The release
-- before does not read the reason `unsent`: those rows go first (as the platform, under the
-- table's lock); their messages keep the body `[deleted]`, which the release before shows as
-- text, and their files were already deleted. The events masked `unsent` stay masked (the release
-- before reads nothing from a masked payload). Repeatable: a no-op once reverted.
do $$ declare previous text; begin
    if to_regclass('message_media') is null then
        return;
    end if;
    previous := current_setting('app.platform', true);
    perform set_config('app.platform', 'on', true);
    lock table message_media in share row exclusive mode;
    delete from message_media where reason = 'unsent';
    alter table message_media drop constraint if exists message_media_reason_check;
    alter table message_media add constraint message_media_reason_check check (reason is null or reason in (
        'expired', 'too_large', 'not_allowed', 'too_many_pixels', 'unavailable', 'daily_limit',
        'erased', 'retention'));
    alter table message_media drop constraint if exists message_media_reason_rule;
    alter table message_media add constraint message_media_reason_rule check (
        (state in ('pending', 'stored') and reason is null)
        or (state = 'failed' and reason in ('expired', 'too_large', 'not_allowed', 'too_many_pixels', 'unavailable', 'daily_limit'))
        or (state = 'deleted' and reason in ('erased', 'retention')));
    perform set_config('app.platform', coalesce(previous, ''), true);
end $$;

create or replace function inbound_events_guard() returns trigger language plpgsql as $$
begin
    if tg_op = 'DELETE' then
        raise exception 'inbound_events rows are never deleted';
    end if;
    if inbox_erasure_matches(old.workspace_id, nullif(current_setting('jeeta.erasure_person_id', true), ''))
       and inbox_event_person(old.workspace_id, old.capability_id, old.payload,
            nullif(current_setting('jeeta.erasure_person_id', true), '')::uuid)
       and new.raw is null
       and (new.payload = inbox_mask_personal(old.payload) || jsonb_build_object('person_id', current_setting('jeeta.erasure_person_id', true))
            or (old.payload->>'person_id' = current_setting('jeeta.erasure_person_id', true)
                and new.payload - array['name','display_name','phone','email','body','text','from','to','recipient','subject','attachments','file_ref']::text[]
                    = old.payload - array['name','display_name','phone','email','body','text','from','to','recipient','subject','attachments','file_ref']::text[]))
       and (to_jsonb(new) - 'payload' - 'raw' - 'call_unique_id') is not distinct from
           (to_jsonb(old) - 'payload' - 'raw' - 'call_unique_id') then
        return new;
    end if;
    if (to_jsonb(new) - 'raw' - 'processed_at' - 'call_unique_id') is distinct from
       (to_jsonb(old) - 'raw' - 'processed_at' - 'call_unique_id') then
        raise exception 'inbound_events is append-only: only raw and processed_at may change';
    end if;
    if new.raw is not null and new.raw is distinct from old.raw then
        raise exception 'inbound_events.raw may only be removed';
    end if;
    return new;
end;
$$;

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
                'previous_parent_user_id','recipient_participant_user_id'])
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
