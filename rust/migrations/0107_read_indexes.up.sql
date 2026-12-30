-- Indexes for reads that walked a whole table: a conversation's messages, a person's identities
-- and journeys, a journey's tasks, notes and events, a post's numbers and the file library's
-- newest files. No row changes. Repeatable.
create index if not exists messages_conversation_at on messages (workspace_id, conversation_id, at, id);
create index if not exists identities_person on identities (workspace_id, person_id);
create index if not exists journeys_person on journeys (workspace_id, person_id, opened_at desc, id desc);
create index if not exists people_merged_into on people (merged_into) where merged_into is not null;
create index if not exists journey_events_journey on journey_events (workspace_id, journey_id, at desc, id desc);
create index if not exists tasks_journey on tasks (workspace_id, journey_id, due_at, id);
create index if not exists tasks_open on tasks (workspace_id, due_at, id) where status = 'open';
create index if not exists notes_journey on notes (workspace_id, journey_id, at, id);
create index if not exists merges_at on merges (workspace_id, at, id);
create index if not exists studio_measurements_publication on studio_measurements (workspace_id, publication_id)
    where publication_id is not null;
create index if not exists studio_measurements_binding on studio_measurements (workspace_id, binding_id)
    where binding_id is not null;
create index if not exists studio_materials_newest on studio_materials (workspace_id, created_at desc, id desc);
