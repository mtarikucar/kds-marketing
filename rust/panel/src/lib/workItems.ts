import type { TFunction } from 'i18next';
import { INBOUND_EVENTS_COUNT_CAP, type WorkItem } from '@/api/types';

/** What a pending work item asks, in the panel's own words (the `hint` is for the agent). */
export function workItemText(t: TFunction, item: WorkItem, tiktokWaiting = false): string {
  if (tiktokWaiting) return t('socialAccounts.finishTiktok');
  switch (item.kind) {
    case 'content_area':
      return item.redo_note ? t('contentAreas.redoStatus', { note: item.redo_note }) : t('home.pending.content_area');
    // The studio's two person items (design 2026-11-29 §10.5).
    case 'content_step_approval':
      return t('home.pending.content_step_approval');
    case 'content_edit_conflict':
      return t('home.pending.content_edit_conflict');
    case 'verify_capability':
      return item.stale
        ? t('home.pending.verify_capability_stale', { name: item.name })
        : t('home.pending.verify_capability', { name: item.name });
    case 'connect_connector':
      return t('home.pending.connect_connector', { name: item.name });
    case 'reconnect_connector':
      return t('home.pending.reconnect_connector', { name: item.name });
    case 'voice_bridge_offline':
      return t('home.pending.voice_bridge_offline', { name: item.name });
    case 'phone_offline':
      return t('home.pending.phone_offline', { name: item.name });
    case 'inbound_events':
      // `count` picks the plural form; `n` is what is shown, a count of the cap as at least that many.
      return t('home.pending.inbound_events', {
        count: item.count,
        n: item.count >= INBOUND_EVENTS_COUNT_CAP ? `${INBOUND_EVENTS_COUNT_CAP}+` : String(item.count),
      });
    case 'unprocessed_messages':
      return t('home.pending.unprocessed_messages', { count: item.count, n: item.count });
    case 'community':
      return t(`home.pending.community.${item.task}`, { count: item.count, n: item.count });
    default:
      return t(`home.pending.${item.kind}`);
  }
}

/**
 * Where an item is acted on: a capability to reconnect goes straight to its reconnection; the
 * inbound events are the agent's to read and acknowledge, so nothing opens for them.
 */
export function workItemLink(item: WorkItem, tiktokWaiting = false): string | null {
  if (tiktokWaiting) {
    const id = socialSlotId(item);
    if (id) return `/social?slot=${encodeURIComponent(id)}&tiktok=${encodeURIComponent(id)}`;
  }
  switch (item.kind) {
    case 'ads_campaign_proposal':
    case 'ads_campaign_held':
      return `/ads?campaign=${encodeURIComponent(item.campaign_id)}`;
    case 'ideas_offer':
      return '/ideas?tab=campaigns';
    case 'showcase_quotes':
      return '/showcase?tab=quotes';
    case 'showcase_reviews':
      return '/showcase?tab=reviews';
    case 'studio_slot':
      return `/social?slot=${encodeURIComponent(item.slot_id)}`;
    case 'studio_approval':
      return 'slot' in item.target ? `/social?slot=${encodeURIComponent(item.target.slot)}` : '/ads?tab=external';
    case 'studio_budget_move':
      return '/ads?tab=external';
    case 'studio_shoot_request':
      return `/content?need=${encodeURIComponent(item.shoot_request_id)}`;
    case 'studio_post_request':
      return '/content';
    case 'content_area':
    case 'content_material_request':
    case 'content_area_held':
      return `/content?content=${encodeURIComponent(item.project_id)}`;
    // The studio's items open it at their node (design 2026-11-29 §10.5); a lost change is on the canvas.
    case 'content_step_approval':
      return `/content?studio=${encodeURIComponent(item.project_id)}&node=${encodeURIComponent(item.node)}`;
    case 'content_edit_conflict':
      return `/content?studio=${encodeURIComponent(item.project_id)}`;
    case 'studio_material_analysis':
      return `/materials?files=1&queue=1&file=${encodeURIComponent(item.material_id)}`;
    case 'studio_material_production':
      return '/materials?files=1';
    case 'reply_due':
    case 'reopen_question':
      return `/inbox/${encodeURIComponent(item.conversation_id)}`;
    case 'community':
      return communityLink(item);
    case 'merge_suggested':
      return `/inbox/merges?merge=${encodeURIComponent(item.merge_id)}`;
    case 'task_due':
      return `/inbox?task=${encodeURIComponent(item.task_id)}`;
    case 'consult_strategy':
    case 'approve_strategy':
    case 'knowledge_empty':
      return '/knowledge';
    case 'knowledge_proposal':
      return '/knowledge#oneriler';
    case 'knowledge_derive':
    case 'knowledge_note':
      return null;
    case 'reconnect_connector':
      return `/connect?capability=${encodeURIComponent(item.capability_id)}`;
    case 'research_due':
      return '/prospects/tasks';
    case 'prospects_to_score':
    case 'prospects_to_promote':
      return '/prospects';
    case 'ownerless_journeys':
    case 'assignment_stalled':
      return '/team/distribution';
    case 'promoted_not_contacted':
      return '/inbox';
    case 'campaign_approval':
    case 'campaign_blocked':
    case 'personalization_due':
      return `/outreach/${encodeURIComponent(item.campaign_id)}`;
    case 'inbound_events':
    // Nothing to open: the messages are read by an agent (`events.list`, unprocessed).
    case 'unprocessed_messages':
      return null;
    default:
      return '/capabilities';
  }
}

/** The part of Yorum yanıtlayıcı where a public-side item is acted on. */
function communityLink(item: Extract<WorkItem, { kind: 'community' }>): string {
  switch (item.task) {
    case 'case':
    case 'case_reply':
    case 'reviews':
    case 'outside_reply':
      return '/replies?tab=cases';
    case 'crisis':
    case 'crisis_watch':
    case 'crisis_review':
      return '/replies?tab=crisis';
    case 'hands':
    case 'engage':
      return '/replies?tab=hands';
    case 'statements':
    case 'prepare':
      return '/replies?tab=answers';
    case 'loyal':
      return '/replies?tab=numbers';
    case 'follow_up':
      return item.conversation_id ? `/inbox/${encodeURIComponent(item.conversation_id)}` : '/inbox';
    case 'label':
    case 'first_hour':
    case 'comments_round':
      return '/replies';
  }
}

/** Only slot work can lead to the TikTok posting screen. */
export function socialSlotId(item: WorkItem): string | null {
  return item.kind === 'studio_slot' ? item.slot_id : item.kind === 'studio_approval' && 'slot' in item.target ? item.target.slot : null;
}
