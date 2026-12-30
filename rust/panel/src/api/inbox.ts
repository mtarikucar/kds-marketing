import { request, requestBlob, seg } from './client';
import type {
  InboxConversationRow,
  InboxContext,
  InboxJourney,
  InboxJourneyOut,
  InboxLostReason,
  InboxMerge,
  InboxMessage,
  InboxNote,
  InboxPageOut,
  InboxPendingOut,
  InboxPerson,
  InboxPersonOut,
  InboxOrder,
  InboxPlatform,
  InboxQueue,
  InboxReplyOut,
  InboxReportOut,
  InboxTask,
  ReportInput,
  TemplateAccount,
  TemplateCategory,
} from './types';

const root = '/api/inbox';
const conv = (id: string) => `${root}/conversations/${seg(id)}`;
const journey = (id: string) => `${root}/journeys/${seg(id)}`;
/** A page of conversations: a queue, optionally one platform, in an order (the server's default: oldest first). */
export const listConversations = (
  params: { queue: InboxQueue; platform?: string; order?: InboxOrder },
  cursor?: string,
) => request<InboxPageOut<InboxConversationRow>>('GET', `${root}/conversations`, { query: { ...params, cursor } });
/** The platforms the workspace has, connected or with a conversation, in the inbox's order, and every platform key the server takes. */
export const listPlatforms = () => request<{ items: InboxPlatform[]; keys?: string[] }>('GET', `${root}/platforms`);
export const getConversation = (id: string) => request<InboxConversationRow>('GET', conv(id));
export const getContext = (id: string) => request<InboxContext>('GET', `${conv(id)}/context`);
/** A page of conversation `id`'s messages, newest first: the first page is the latest, each next one goes back in time. */
export const listMessages = (id: string, cursor?: string) =>
  request<InboxPageOut<InboxMessage>>('GET', `${conv(id)}/messages`, { query: { order: 'latest', cursor } });
/** A file of message `id` (`index`, from 0), with an address that lives a few minutes. */
export const messageMedia = (id: string, index: number) =>
  request<import('./types').InboxMediaOut>('GET', `${root}/messages/${seg(id)}/media`, { query: { index } });
/** The story message `id` is about, read now for one look (never kept): an image or a video. */
export const messageStory = (id: string, signal?: AbortSignal) =>
  requestBlob(`${root}/messages/${seg(id)}/story`, { signal });
export const conversationAction = (
  id: string,
  action: 'take-over' | 'hand-to-agent' | 'unsnooze' | 'close',
) => request<InboxConversationRow>('POST', `${conv(id)}/${action}`);
export const snooze = (id: string, until: string) =>
  request<InboxConversationRow>('POST', `${conv(id)}/snooze`, { body: { until } });
/** Answers comment `item_id` of public conversation `id`, in public or privately (a DM). */
export const replyToItem = (
  id: string,
  input: { item_id: string; visibility: import('./types').Visibility; text: string; request_key: string },
) => request<InboxReplyOut>('POST', `${conv(id)}/reply`, { body: { ...input, intent: 'reply' } });
const item = (id: string) => `${root}/items/${seg(id)}`;
export const hideItem = (id: string, hidden: boolean) =>
  request<import('./types').ModerationOut>('POST', `${item(id)}/hide`, { body: { hidden } });
export const deleteItem = (id: string) =>
  request<import('./types').ModerationOut>('POST', `${item(id)}/delete`, { body: { confirm: true } });
export const markHandled = (item_ids: string[], reason: import('./types').HandledReason) =>
  request<{ items: import('./types').PublicItem[] }>('POST', `${root}/items/handled`, { body: { item_ids, reason } });
const held = (id: string) => `${root}/replies/${seg(id)}`;
/** Approves a held reply, as drafted or with `text` in its place. */
export const approveReply = (id: string, text?: string) =>
  request<InboxReplyOut>('POST', `${held(id)}/approve`, { body: text === undefined ? {} : { text } });
export const discardReply = (id: string) => request<InboxReplyOut>('POST', `${held(id)}/discard`);
/** A file a reply carries: a file stored by `studio.file_upload`, or a library material. */
export type ReplyFileRef = { file_id: string } | { material_id: string };
/** Who else an email reply goes to: `cc` named to everyone on it, `bcc` to nobody. */
export type MailCopies = { cc: string[]; bcc: string[] };
/** Sends `text` with `files` (none: a text alone; the text may then be empty). */
export const reply = (
  id: string,
  text: string,
  request_key?: string,
  subject?: string,
  files: ReplyFileRef[] = [],
  copies: MailCopies = { cc: [], bcc: [] },
) =>
  request<InboxReplyOut>('POST', `${conv(id)}/reply`, {
    body: {
      text,
      intent: 'reply',
      request_key,
      ...(subject === undefined ? {} : { subject }),
      ...(copies.cc.length ? { cc: copies.cc } : {}),
      ...(copies.bcc.length ? { bcc: copies.bcc } : {}),
      ...(files.length ? { files } : {}),
    },
  });
/** Sends approved WhatsApp template `template` in conversation `id`, its variables filled with `values`. */
export const replyTemplate = (
  id: string,
  template: { name: string; language: string; values: Record<string, string> },
  intent: 'reply' | 'commercial',
  request_key: string,
) => request<InboxReplyOut>('POST', `${conv(id)}/reply`, { body: { template, intent, request_key } });
const templates = `${root}/whatsapp-templates`;
/** The message templates of every connected WhatsApp number, read from Meta now. */
export const listTemplates = () => request<{ accounts: TemplateAccount[] }>('GET', templates);
export interface TemplateDraft {
  capability_id: string;
  name: string;
  language: string;
  category: TemplateCategory;
  body: string;
  footer?: string;
  examples: Record<string, string>;
}
/** Sends a new template to Meta for approval. */
export const createTemplate = (body: TemplateDraft) => request<{ id: string; status: string }>('POST', templates, { body });
export const deleteTemplate = (query: { capability_id: string; name: string; language: string }) =>
  request<{ deleted: boolean }>('DELETE', templates, { query });
/** People by name/company; an empty query pages through everyone (`limit`/`offset`, oldest first). */
export const searchPeople = (q: string, limit?: number, offset?: number) =>
  request<InboxPerson[]>('GET', `${root}/people`, { query: { q, limit, offset } });
/** A person written by hand; one known by the same phone or email answers instead (`created: false`). */
export const createPerson = (body: { display_name: string; identities: { channel: string; value: string }[]; source: 'import' }) =>
  request<{ person: InboxPerson; created: boolean }>('POST', `${root}/people`, { body });
export const getPerson = (id: string) => request<InboxPersonOut>('GET', `${root}/people/${seg(id)}`);
export const getJourney = (id: string) => request<InboxJourneyOut>('GET', journey(id));
export const reportEvent = (id: string, input: ReportInput) =>
  request<InboxReportOut>('POST', `${journey(id)}/events`, { body: input });
export const assignOwner = (id: string, user_id: string | null) =>
  request<InboxJourney>('POST', `${journey(id)}/owner`, { body: { user_id } });
export const listLostReasons = () => request<InboxLostReason[]>('GET', `${root}/lost-reasons`);
export const listMerges = () => request<InboxMerge[]>('GET', `${root}/merges`);
export const applyMerge = (id: string, keep: string) =>
  request<InboxMerge>('POST', `${root}/merges/${seg(id)}/apply`, { body: { keep } });
export const refuseMerge = (id: string) => request<InboxMerge>('POST', `${root}/merges/${seg(id)}/refuse`);
export const undoMerge = (id: string) =>
  request<InboxMerge>('POST', `${root}/merges/${seg(id)}/undo`, { body: { confirm: true } });
export const listTasks = (queue: 'due_24h' | 'overdue' | 'all' = 'all') =>
  request<InboxTask[]>('GET', `${root}/tasks`, { query: { queue } });
export const createTask = (id: string, input: { title: string; due_at: string; assignee: string | null }) =>
  request<InboxTask>('POST', `${journey(id)}/tasks`, { body: input });
export const completeTask = (id: string) => request<InboxTask>('POST', `${root}/tasks/${seg(id)}/complete`);
export const addNote = (id: string, text: string) =>
  request<InboxNote>('POST', `${journey(id)}/notes`, { body: { text } });
export const getInboxPending = () => request<InboxPendingOut>('GET', `${root}/pending`);

export const erasePerson = (id: string) => request<{ person_id: string; erased: boolean }>('POST', `${root}/people/${seg(id)}/erase`, { body: { confirm: true } });

export const listConsents = (id: string) => request<import('./types').ConsentList>('GET', `${root}/people/${seg(id)}/consents`);
export const recordConsent = (id: string, input: import('./types').ConsentInput) =>
  request('POST', `${root}/people/${seg(id)}/consents`, { body: input });
export const addSuppression = (id: string, channel: import('./types').ContactChannel) =>
  request('POST', `${root}/people/${seg(id)}/suppressions`, { body: { channel, reason: 'manual' } });
export const removeSuppression = (id: string, channel: import('./types').ContactChannel, reason: import('./types').SuppressionReason) =>
  request('DELETE', `${root}/people/${seg(id)}/suppressions/${seg(channel)}/${seg(reason)}`);
/** `GET /api/inbox/email-settings`: the sender identity and the business basis (`inbox.work`). */
export const getEmailSettings = () => request<import('./types').EmailSettingsOut>('GET', `${root}/email-settings`);
/** `PUT /api/inbox/email-settings`: only the keys given change; the basis is a human owner's. */
export const setEmailSettings = (input: import('./types').EmailSettingsInput) =>
  request<import('./types').EmailSettingsOut>('PUT', `${root}/email-settings`, { body: input });
export const sendCommercial = (id: string, input: { channel: import('./types').SendChannel; text: string; intent: 'commercial'; request_key: string; subject?: string }) =>
  request<InboxReplyOut>('POST', `${root}/people/${seg(id)}/send`, { body: input });
export const bookAppointment = (id: string, input: import('./types').AppointmentInput) =>
  request<{ appointment: import('./types').InboxAppointment; notification: { state: string; message_id: string | null } }>('POST', `${journey(id)}/appointments`, { body: input });
export const appointmentAction = (id: string, action: 'cancel' | 'held') =>
  request('POST', `${root}/appointments/${seg(id)}/${action}`);
