-- Every kind of chat content (`usecases::inbox::consumer`): a message its sender deleted after it
-- was sent (a customer who unsent it on Instagram or Messenger, the business deleting it from the
-- WhatsApp Business app) keeps nothing of what it said or carried.
-- - `message_media`: a file whose message was deleted so ends `deleted` with the reason `unsent`
--   (its bytes gone, its name and media id cleared, as a person's erasure leaves one).
-- - `inbound_events_guard` (as 0008 wrote it, one path added): the event of such a message may be
--   masked as an erasure masks one (`inbox_mask_personal`) and marked `unsent: true`, its raw body
--   removed, for exactly the event the transaction's setting `jeeta.unsent_event_id` names
--   (`InboundEventRepo::mask_unsent`).
-- - `inbox_mask_personal` (as 0060 wrote it, two keys added): a WhatsApp form's answers
--   (`interactive.nfm_reply.response_json`) and an order's items (`order.product_items`), which
--   the inbox now reads, are masked too; `jt_app::usecases::inbox::erasure::mask_personal` holds
--   the same keys. It masks from now on: an event of a person erased before this migration keeps
--   those two keys as they were (this migration changes no row). A deployment that holds such
--   events (an erased person's event naming `response_json` or `product_items`) erases each such
--   person again (the panel's or MCP's erase of an erased person scrubs their events once more,
--   through the guard's erasure path, with this mask).
-- Additive: no row changes. Repeatable: every statement is guarded or replaces a function.
alter table message_media drop constraint if exists message_media_reason_check;
alter table message_media add constraint message_media_reason_check check (reason is null or reason in (
    'expired', 'too_large', 'not_allowed', 'too_many_pixels', 'unavailable', 'daily_limit',
    'erased', 'retention', 'unsent'));
alter table message_media drop constraint if exists message_media_reason_rule;
alter table message_media add constraint message_media_reason_rule check (
    (state in ('pending', 'stored') and reason is null)
    or (state = 'failed' and reason in ('expired', 'too_large', 'not_allowed', 'too_many_pixels', 'unavailable', 'daily_limit'))
    or (state = 'deleted' and reason in ('erased', 'retention', 'unsent')));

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
    -- A Meta message its sender deleted after it was sent (0062): exactly the event the setting
    -- names is masked as an erasure masks one and marked `unsent`, its raw body removed; nothing
    -- else of it changes.
    if nullif(current_setting('jeeta.unsent_event_id', true), '') = old.id::text
       and new.raw is null
       and new.payload = inbox_mask_personal(old.payload) || '{"unsent": true}'::jsonb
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
