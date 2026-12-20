-- Going back from `0084_call_inbound`: the record of the calls that came in goes. The inbound
-- rules stay in the call policy, where the release before keeps them unread.
drop table if exists call_inbound;
