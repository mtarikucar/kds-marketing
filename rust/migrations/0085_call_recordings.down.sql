-- Going back from `0085_call_recordings`: the record of the stored recordings goes; their bytes
-- are then nobody's and the file clean-up removes them.
drop table if exists call_recordings;
