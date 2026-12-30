import type { Permission } from '@/api/types';

// The consent page's own words (the agents page's way): one table. Every permission is said as
// a sentence about what the connection could do: a permission a person cannot read is one they
// cannot meaningfully refuse.

const WORDS = {
  title: '{client} wants to connect to Jeeta',
  loading: 'Reading the connection request…',
  verifiedHost: 'Verified address',
  unverifiedClient: 'Unverified application',
  unverifiedHelp: 'This application registered itself: it names itself, and no domain vouches for it. All that is certain is where it goes back to: {host}. Do not approve it unless you started it yourself.',
  identity: 'Identity document',
  returnTo: 'After you decide you will go back to {host}.',
  signedInAs: 'You are signed in as {name}.',
  workspaceLegend: 'Which workspace will it work in?',
  workspaceHelp: 'A connection works in one workspace. For another one, add the connection again with that workspace’s own address.',
  workspaceLocked: 'This connection address is for the {name} workspace only.',
  roleLine: 'Your role: {role}',
  notMember: 'This connection address belongs to none of the workspaces where you may connect agents. You can refuse the request.',
  noWorkspace: 'You have no active workspace where you may connect agents. For that, ask an owner for the “Manage API keys” permission.',
  permissionsLegend: 'What will it be able to do?',
  permissionsHelp: 'Only the permissions your role holds in this workspace are listed; remove any you like. Managing the team and issuing keys are never granted to a connection by themselves; an agent does them only when you ask in the chat, with your words on record. If your role narrows, so does the connection, at once.',
  nothingOffered: 'Nothing this connection could be granted in this workspace.',
  startedHere: 'Go on only if you started this connection request yourself just now. If you came here through a link someone sent you, do not approve it.',
  approve: 'Allow',
  refuse: 'Refuse',
  noneChosen: 'Choose at least one permission.',
  revokeLater: 'You can cut this connection off at any time on the Agents page.',
  redirecting: 'Going back to {host}…',
  missing: 'There is no connection request at this address. Go back to the application you want to connect and try again.',
  gone: 'This connection request has expired or was already answered. Go back to the application you want to connect and try again.',
  taken: 'Another account opened this connection request. Start again from the application you want to connect.',
  stale: 'This page is out of date. Reload it and try again.',
};

/** What a connection with each permission could do, as a sentence. */
const PERMISSIONS: Record<Permission, string> = {
  'workspace.read': 'See the workspace’s name, status and settings.',
  'team.manage': 'Manage the team.',
  'api_keys.manage': 'Issue and revoke API keys.',
  'ledger.read': 'Read the workspace’s ledger (who did what).',
  'capabilities.manage': 'Add and change channels and connected accounts.',
  'budget.manage': 'Open and change budget items.',
  'inbox.work': 'Read and answer conversations in the inbox, and add tasks and notes.',
  'inbox.manage': 'Change the inbox’s settings and dictionary.',
  'materials.work': 'Review and tag the files of the materials library.',
  'content.work': 'Prepare content.',
  'content.manage': 'Manage the content production settings.',
  'social.work': 'Plan social media posts.',
  'social.manage': 'Manage social media accounts and posting rules.',
  'ads.work': 'Prepare and run ads.',
  'ads.manage': 'Manage ad budgets and rules.',
  'calls.work': 'Place phone calls and see the call log.',
  'calls.manage': 'Change the call rules and see the numbers called.',
  'calls.bridge': 'Work as the phone system bridge.',
  'devices.work': 'See the workspace’s phones and send them commands.',
  'devices.bridge': 'Work as the phone bridge.',
  'prospects.work': 'Research the prospect pool, and record and score prospects.',
  'prospects.manage': 'Manage the prospect pool: reopen and erase prospects, change how long they are kept.',
  'outreach.work': 'Write and launch email campaigns.',
  'outreach.manage': 'Approve and cancel email campaigns and change the sending settings.',
  'design.work': 'Record designs, upload their files and send them to the workshop.',
  'flow.work': 'Put down the records that flow between modules and mark them handled.',
  'person.relay': 'Once you tell it yes, also take the steps only you could take: approvals, budgets, ads, permission to share. What you said is written in the ledger.',
};

export type ConsentCopyKey = keyof typeof WORDS;
export type ConsentCopy = ((key: ConsentCopyKey, vars?: Record<string, string | number>) => string) & {
  permission: (p: Permission) => string;
};

export function useConsentCopy(): ConsentCopy {
  const copy = ((key: ConsentCopyKey, vars: Record<string, string | number> = {}) =>
    WORDS[key].replace(/\{(\w+)\}/g, (_, name: string) => String(vars[name] ?? ''))) as ConsentCopy;
  copy.permission = (p) => PERMISSIONS[p] ?? p;
  return copy;
}

/** The words and every permission's sentence, for the tests. */
export const CONSENT_COPY = { ...WORDS, PERMISSIONS };
