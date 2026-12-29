-- 0098_person_relay: every role gains person.relay, the permission by which an agent carries out a
-- step only a person may take, with that person's own yes (docs/adr/0003): it reaches no further
-- than the person's role does. Custom roles gain it too, or one that manages reps would hold less
-- than a rep and could no longer invite or change one. No table and no other row changes. Repeatable.
do $$ declare previous text; begin
    previous := current_setting('app.platform', true);
    perform set_config('app.platform', 'on', true);
    update roles set permissions = array_append(permissions, 'person.relay')
        where not ('person.relay' = any (permissions));
    perform set_config('app.platform', coalesce(previous, ''), true);
end $$;
