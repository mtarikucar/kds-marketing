// The research tasks page's own words (the pool's sibling; its words live beside the pool's in
// `../prospects/copy.ts`, the same way). Errors the server names keep their `leads.errors.*` copy.

const WORDS = {
  navLabel: 'Prospects sections', navProspects: 'Prospects', navTasks: 'Research tasks', navMessages: 'Messages',
  newTask: 'New task',
  listLabel: 'Research tasks', filterLabel: 'Tasks', open: 'Open', closed: 'Closed',
  oneOff: 'One-off', fromKnowledge: 'From the knowledge base', moreItems: '+{n}',
  cities: '{n} cities', districts: '{city} · {n} districts',
  foundWord: 'found', qualified: '{n} qualified',
  today: 'today {n}/{cap}', lastFound: 'last {when}', noneYet: 'none found yet',
  heldByAgent: '{name} is on it · until {until}', heldByYou: 'You are on it · until {until}',
  heldByMember: '{name} is on it · until {until}', waiting: 'Waiting for an agent to take it',
  doneToday: 'Done for today', pausedToday: 'No new prospects expected today',
  closedDone: 'Done · {when}', closedCanceled: 'Canceled · {when}',
  closedSuperseded: 'Closed when the knowledge base changed · {when}',
  sought: 'Looking for', where: 'Where', signals: 'Signals to look for', exclusions: 'Excluded',
  size: 'Size', language: 'Language', segment: 'Audience', note: 'Note to the agent',
  paceStanding: 'At most {cap} prospects a day.', paceOneOff: 'At most {cap} prospects a day; closes once {target} are found.',
  showAll: 'Show all ({n})', showLess: 'Show less',
  standing: 'This task comes from the knowledge base: the “Who we look for” card says what to look for and where.',
  editKnowledge: 'Change it in the knowledge base',
  newest: 'Latest found', noProspects: 'This task has found no prospects yet.', poolLink: 'See this task’s {n} prospects in the pool',
  claimHelp: 'You run this task for two hours: agents are told it is yours and turn to other tasks meanwhile. Adding prospects is not blocked.',
  claim: 'I’ll take it for two hours', renew: 'Two more hours',
  heldOther: '{name} is on it (until {until}); nobody else can take it before then.',
  claimed: 'The task is yours for two hours.', claimTaken: 'Someone else took the task meanwhile.',
  close: 'Close task', closeHelp: 'Agents stop looking for a closed task.', closeNote: 'Closing note (optional)',
  closeDone: 'Mark done', closeCancel: 'Cancel it', back: 'Back', closedToast: 'Task closed.',
  closeNoteShown: 'Closing note: {note}', autoClosed: 'Closed by itself once its target was reached.',
  idleNoAgent: '{n} tasks wait for prospects today; no connected agent can work on them.',
  idleOverdue: '{n} tasks wait for prospects today; an agent last checked in {time}.',
  emptyTitle: 'No research tasks yet',
  emptyBody: 'The agent opens tasks from the “Who we look for” card of the knowledge base. You can open a one-off task too.',
  noOpen: 'No open tasks.', noClosed: 'No closed tasks.', moreClosed: 'Show older ones',
  composer: 'New research task', soughtField: 'What to look for?', soughtHint: 'café, bakery',
  whereField: 'Where?', whereHint: 'İzmir / Alsancak, Manisa', commaHelp: 'Separate with commas.',
  whereHelp: 'A city or city / district; separate with commas.',
  paceBefore: 'Closes once', paceMiddle: 'prospects are found; at most', paceAfter: 'a day.',
  targetField: 'Prospects to find', capField: 'Daily cap',
  startFrom: 'Start from a task’s brief', startEmpty: 'Start empty',
  more: 'More details', lineHelp: 'One per line.', segmentNone: 'None chosen',
  sizeHint: 'e.g. 1–3 branches', languageAny: 'Any', languageOther: 'Another language', languageCode: 'Language code',
  languageCodeHint: 'e.g. fr',
  submit: 'Open task', created: 'Task opened.',
  eSectorsCount: 'Write 1 to 10 things to look for.', eItemLength: 'An item is too long.',
  eAreasCount: 'A task takes 1 to 20 places.', ePlaceLength: 'A city or district name is at most 80 characters.',
  eListCount: 'At most 10 items.', eSize: 'Size is at most 200 characters.',
  eLanguage: 'A language code is letters only (e.g. tr, en).', eNote: 'The note is at most 1000 characters.',
  eSegment: 'The knowledge base has no such audience.', eRange: 'Numbers are 1 to 500.',
};

export type TaskCopyKey = keyof typeof WORDS;
export type TaskCopy = (key: TaskCopyKey, vars?: Record<string, string | number>) => string;

export function useTaskCopy(): TaskCopy {
  return (key: TaskCopyKey, vars: Record<string, string | number> = {}) =>
    WORDS[key].replace(/\{(\w+)\}/g, (_, name: string) => String(vars[name] ?? ''));
}

/** The whole table, for tests. */
export const TASK_COPY = WORDS;
