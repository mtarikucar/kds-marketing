-- A private device command (`usecases::devices::agent::act`, `private: true`): a `text` command a
-- person types through the panel's phone screen that must not be kept, such as a password. Its
-- value is shown nowhere (not in the ledger, the phone's log or a command's answer) and is wiped
-- from `payload` when the command ends (done, failed or expired). Additive: one column with a
-- default, safe on a live database. Repeatable.
alter table device_commands add column if not exists private boolean not null default false;
