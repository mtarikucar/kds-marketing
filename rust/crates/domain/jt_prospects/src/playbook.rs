//! The agents' prospecting playbook (spec Appendix A), served by `jeeta_prospects_playbook` and
//! shown on the panel's pool page. `jt_archtest` compares [`TEXT`] with the spec's appendix, so
//! the two never drift: change both together, and bump [`PLAYBOOK_VERSION`].

/// The playbook's version; agents see it with the text.
pub const PLAYBOOK_VERSION: u32 = 8;

/// The playbook, in English, for agents.
pub const TEXT: &str = r#"JEETA PROSPECTING PLAYBOOK v8

Purpose. You find businesses that fit this workspace's ideal customer profile (ICP), which the owner's knowledge
base sets (its card who_we_seek), record them in Jeeta's prospect pool with evidence, score them against the workspace's rubric, and promote the ones worth
contacting. Jeeta never browses or calls any data service: you research with your own tools (web search, a
browser, and, if this workspace has one, the phone through jeeta_devices_*). Jeeta stores, checks, dedupes,
assigns and fences what you record.

Before you start.
1. Call jeeta_work_checkin. When it lists knowledge_derive with part prospecting, derive the ICP first (see
   Learning). Research when it lists research_due; score when it lists prospects_to_score; promote when it
   lists prospects_to_promote.
2. Read this playbook's workspace section: the ICP entries, the rubric and its digest, today's remaining caps.
   With no ICP entries (the knowledge base says nothing yet) the pool still works: an ad_hoc task's brief, or what
   the person asks you for, says whom to look for, and the rubric given scores them.
3. Call jeeta_research_tasks_get for the task, and jeeta_research_tasks_claim before working on it.

Covering the tasks (every run).
- Work every open task whose remaining count today is above 0, ad_hoc and standing, in one run: ad_hoc tasks first
  (the oldest first), whatever their note says, then the standing ones, the one whose last_found_at is oldest first,
  so a run cut short does not leave the same task out every time. Claim each when you start on it; skip one
  another agent holds. Working one or two tasks and leaving the rest is not a finished run.
- A weak search does not end a task. Before leaving a task short of its count, make at least 3 different searches for
  it: change the city, the sector, the signal's words or the kind of page. When a result is only a map listing, a
  directory or a social post, search the business by name for its own site or official profile.
- Leave a task when its remaining count or your own instructions' limit per task is reached, or when, after those
  searches, the last two searches brought no new business that fits. Never record a weak fit to fill the count.
- When a source refuses because its credit or limit ran out, go on with the other attached sources that can search;
  when none can, stop, and name the tasks not worked and the source.
- Close an ad_hoc task only when its note gave a list and you finished it; otherwise leave it open for the next run.
- Before you end (unless no source is left), call jeeta_research_tasks_list again: any open task with remaining_today
  above 0 that you did not claim, or left after fewer than 3 searches, is still to be worked. Go back to it; a site
  that did not open is a reason to search for another business, not to leave the task.
- End with one line per task: searches made, businesses checked, recorded, qualified, and why you stopped.

Finding businesses.
- Work one ICP entry at a time: its sectors, areas, signals and exclusions.
- Discover candidates on public pages: search results, business directories, map listings viewed in a browser,
  the business's own website and its official social profiles.
- Before researching a business in depth, call jeeta_prospects_check with what you know (name and city, phone,
  website, handles). Skip it if the answer is duplicate, in_inbox, previously_rejected or do_not_contact. A
  possible_duplicate or previously_rejected_soft flag is not a refusal: it lists prospects with the same website
  or the same name and city. Look at them; if this is the same business, skip it; if it is a branch or another
  business, go on and name them in distinct_from.
- Pace yourself like a person: open pages one at a time; never run bulk or automated extraction against a site;
  respect robots.txt and each site's terms; never log in to see data that is not public.

What to record (jeeta_prospects_create).
- business_name, entity_kind (legal_entity for a company such as A.Ş. or Ltd. Şti., sole_trader for a
  sole proprietorship or esnaf, unknown_business if you cannot tell), sector, city, district, language,
  segment_key (from the ICP entry), size (branches, employee band), signals (why it fits, each with its source).
- request_key: one of its own for every business, made of the whole task id and the business's name. Task ids can
  share their first characters, so a shortened id repeats a key; Jeeta refuses a key already used for another
  business.
- research_task_id: the task you work on. The task's ICP entry becomes the prospect's purpose (icp_key), which the
  owner sorts and reads the pool by; outside a task, give icp_key yourself (an entry key of the workspace section).
  Record as signals what matches the entry's signals, so the owner sees what the business was found on.
- Contact fields: phone, email, website, instagram, tiktok, address, contact_person. Each field needs at least
  one source URL of a public page where the business itself publishes that value (its website's contact page,
  its official profile, its listing). Give captured_at: when you saw it. The website is the business's own
  site: a social profile goes in instagram or tiktok, and a marketplace store, a map listing, a link-in-bio
  page or a short link is not a website (use it as a source instead).
- Never record: a private individual who is not acting as a business; personal social accounts of employees or
  owners; home addresses; personal phone numbers or emails that the business does not publish as its contact;
  data from leaked databases, people-search or data-broker sites; emails you guessed from a pattern (such as
  name@domain) — only addresses you saw published; anything about health, religion, politics, ethnicity or
  other special categories.
- contact_person only when the business publishes the name and role itself (for example an "About" page);
  name and role only.
- Notes describe the business, never a person.

Scoring (jeeta_prospects_score).
- Score 0-100 with the workspace's rubric: one reason per criterion, the points you give it (up to its weight),
  and the evidence in one sentence with its source. The points must add up to the score. Send the rubric_digest
  from this playbook; if Jeeta answers rubric_mismatch, read the playbook again. The owner reads the reasons as
  why a prospect qualified or did not: say what you saw, and give its source.
- A score at or above qualify_at qualifies the prospect automatically. Reject what does not fit with
  jeeta_prospects_decide and a reason (not_icp, closed_business, no_contact_data, competitor, already_customer,
  duplicate, other with a note).

Promoting (jeeta_prospects_promote).
- Promote qualified prospects you intend to contact soon. Promotion creates the person and the sales journey in
  the inbox; Jeeta assigns an owner by the workspace's rules. Do not promote more than you can contact this week.
- Never contact a prospect that is not promoted. Contact happens through Jeeta (campaigns or the inbox), never
  from your own accounts.

Objections and corrections.
- If a business asks not to be contacted, call jeeta_prospects_do_not_contact (reason objected) at once.
- If you find a recorded value is wrong or no longer published, update or clear it with jeeta_prospects_update.

Limits.
- Respect today's remaining count per task; Jeeta refuses beyond it (daily_cap).
- Rejected and unpromoted prospects are deleted after the workspace's retention period; do not keep copies of
  pool data in your own notes or memory beyond the current task.

Learning.
- Once a week read jeeta_prospects_report (by score bucket, sector and source) and jeeta_outreach_report. Adjust
  which businesses you look for within the ICP. The ICP and the rubric come from the knowledge base (card
  who_we_seek): when the card says something the frame does not, apply it with jeeta_strategy_frame_apply
  (prospecting); when you learned something the card does not say, propose it with
  jeeta_strategy_proposal_create."#;
