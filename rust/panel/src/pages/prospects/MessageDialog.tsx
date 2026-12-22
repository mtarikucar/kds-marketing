import { useEffect, useState, type FormEvent } from 'react';
import { useMutation, useQuery } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import { Link } from 'react-router-dom';
import { Instagram, Mail, MessageCircle, MessageSquareText, type LucideIcon } from 'lucide-react';
import { listCapabilities } from '@/api/capabilities';
import { chatSend, listPhones, type Phone } from '@/api/devices';
import { isApiError } from '@/api/client';
import { addNote, sendCommercial } from '@/api/inbox';
import { decideProspect, draftFirstMessage, promoteProspects } from '@/api/prospects';
import type { ContactChannel, ProspectGetOut } from '@/api/types';
import { ErrorCallout } from '@/components/ErrorCallout';
import {
  Button,
  Callout,
  cn,
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  Input,
  Textarea,
  toast,
} from '@/components/ui';
import { connectForModule } from '@/lib/requirements';
import { useDraftKey, useInFlight } from '@/lib/leads';
import { BasisStep, SenderForm, useEmailSettings, useMayOpenBasis } from '../email/EmailFacts';
import { useLeadsRefresh } from '../LeadsShared';
import { usePoolCopy, type PoolCopyKey } from './copy';
import { HANDOFF_MARK } from './timeline';
import { promoteOutcomeText } from './words';

// "Mesaj gönder" (spec 2026-11-10-prospects-pool-redesign-design.md): the first message to a
// prospect, or to a person with no conversation yet. Email and SMS go out through the
// workspace's connected account (`inbox.send`). WhatsApp and Instagram, where Meta lets no
// program start a conversation, go from the workspace's own phone when one is online
// (`devices.chat_send`, owner 2026-12-15: the press here is the approval, nobody presses send on
// the phone); without one, or when the phone fails, they are handed off: the text is prepared,
// the chat opens, the person presses send. A prospect moves into the inbox first (qualified if it
// was new, then promoted), so the reply lands on its journey.
//
// Whatever an email needs and lacks (the sender details under it, the first-message permission
// for businesses) is filled in here, in place (owner report 2026-11-21): it is email's, never
// the campaigns', and the dialog never sends anyone away to enter it.

export type Way = 'email' | 'sms' | 'whatsapp' | 'instagram';
const WAYS: readonly Way[] = ['email', 'sms', 'whatsapp', 'instagram'];
const WAY_LABEL: Record<Way, PoolCopyKey> = { email: 'wayEmail', sms: 'waySms', whatsapp: 'wayWhatsapp', instagram: 'wayInstagram' };
const WAY_ICON: Record<Way, LucideIcon> = { email: Mail, sms: MessageSquareText, whatsapp: MessageCircle, instagram: Instagram };
/** The contact channel a direct way sends on, as the server and the basis name it. */
const DIRECT: Partial<Record<Way, ContactChannel & ('email' | 'sms')>> = { email: 'email', sms: 'sms' };
/** The longest part of the message kept in a hand-off's journey note. */
const NOTE_TEXT = 1000;
/** A hand-off's journey note: the mark the timeline reads it by, whatever the panel's language. */
export const handoffNote = (way: 'whatsapp' | 'instagram', text: string) =>
  `${HANDOFF_MARK}${way === 'whatsapp' ? 'WhatsApp' : 'Instagram'}: ${[...text].slice(0, NOTE_TEXT).join('')}`;

/** A step filled in place: the missing sender details, or the business basis on a channel. */
type Step = { kind: 'identity' } | { kind: 'basis'; channel: ContactChannel };
/** What puts a closed way right: a page (connecting a channel), or a step in this dialog. */
type Fix = { label: string; to: string } | { label: string; step: Step };

interface Option {
  way: Way;
  /** Whom it reaches: the address, number or handle; `null` when the target has none. */
  to: string | null;
  /** The connected account a direct way sends through. */
  via: string | null;
  /** Why it cannot be chosen, and how that is put right. */
  blocked: { text: string; fix?: Fix } | null;
}

/** Whom the dialog writes to, and how it is brought into contact. */
export interface ComposeTarget {
  title: string;
  description: string;
  email: string | null;
  phone: string | null;
  handle: string | null;
  /** WhatsApp and Instagram are offered (a hand-off notes on the journey). */
  handoffs: boolean;
  /**
   * A business reached without consent (a prospect): its ways wait for the business basis. For
   * anyone else the server judges consent at send, and a refusal opens the same step here.
   */
  business: boolean;
  /**
   * The business first-message permission can apply to this target (a business); for anyone
   * else a refusal means no consent, and the dialog offers no permission it cannot use.
   */
  basisApplies: boolean;
  /** The person and journey written to, once the target is in contact. */
  contact: () => Promise<{ person_id: string; journey_id: string }>;
  /** The draft's identity for the send's request key. */
  draftId: string;
  afterSend: string | null;
  noWay: string;
  refresh: () => Promise<unknown>;
  /** A draft written for this target and way, put in the message field; none leaves it empty. */
  draft?: (way: Way) => Promise<{ subject: string | null; body: string } | null>;
}

const sameStep = (a: Step, b: Step) => a.kind === b.kind && (a.kind !== 'basis' || (b.kind === 'basis' && a.channel === b.channel));

/** A phone number's digits as WhatsApp's link takes them (a Turkish number written the local way gets its country code). */
export function whatsappDigits(raw: string): string {
  let digits = raw.replace(/\D/g, '');
  if (digits.startsWith('00')) digits = digits.slice(2);
  if (digits.length === 11 && digits.startsWith('0')) digits = `90${digits.slice(1)}`;
  else if (digits.length === 10 && digits.startsWith('5')) digits = `90${digits}`;
  return digits;
}

/** A Turkish landline (area codes 2xx–4xx): such a number rarely has WhatsApp. */
export function isTurkishLandline(raw: string): boolean {
  const digits = whatsappDigits(raw);
  return digits.length === 12 && digits.startsWith('90') && /^[234]/.test(digits.slice(2));
}

/** The chat address a hand-off opens. */
export function handoffUrl(way: 'whatsapp' | 'instagram', to: string, text: string): string {
  if (way === 'whatsapp') return `https://wa.me/${whatsappDigits(to)}?text=${encodeURIComponent(text)}`;
  const handle = to.trim().replace(/^https?:\/\/(www\.)?instagram\.com\//i, '').replace(/^@/, '').replace(/[/?#].*$/, '');
  return `https://ig.me/m/${encodeURIComponent(handle)}`;
}

/** A send's refusal by the commercial fence, whatever shape the error carries it in. */
function isNoPermission(error: unknown): boolean {
  return isApiError(error) && (error.message === 'IZIN_YOK' || error.details.reason === 'IZIN_YOK');
}

/** "Mesaj gönder" on a prospect: it is qualified (if new) and promoted before the message goes. */
export function MessageDialog({ data, onClose }: { data: ProspectGetOut; onClose: () => void }) {
  const { t } = useTranslation();
  const copy = usePoolCopy();
  const refresh = useLeadsRefresh();
  const promoteKey = useDraftKey();
  const p = data.prospect;
  const target: ComposeTarget = {
    title: copy('msgTitle', { name: p.business_name }),
    description: [p.sector, [p.district, p.city].filter(Boolean).join(', ')].filter(Boolean).join(' · ') || ' ',
    email: p.contact.email?.deliverable ? p.contact.email.value : null,
    phone: p.contact.phone?.deliverable ? p.contact.phone.value : null,
    handle: p.contact.instagram?.value ?? null,
    handoffs: true,
    business: true,
    basisApplies: true,
    draftId: p.id,
    afterSend: copy('afterSend'),
    noWay: copy('noWay'),
    refresh,
    // The first message comes ready in the field (owner request 2026-11-21): a draft only, sent
    // when the person presses send, through the same path and checks as a written one.
    draft: async (way) => (await draftFirstMessage(p.id, way)).draft,
    contact: async () => {
      if (p.promoted) return { person_id: p.promoted.person_id, journey_id: p.promoted.journey_id };
      // A person who writes to a new prospect has judged it worth contacting.
      if (p.status === 'new') await decideProspect(p.id, { decision: 'qualify', expected_revision: p.revision });
      const out = await promoteProspects({ prospect_ids: [p.id], request_key: promoteKey.keyFor({ id: p.id }) });
      const outcome = out.items[0];
      if (!outcome || outcome.outcome === 'refused') throw new Error(outcome ? promoteOutcomeText(t, outcome) : t('leads.promoteRefused.other'));
      return { person_id: outcome.person_id, journey_id: outcome.journey_id };
    },
  };
  return <ComposeDialog target={target} onClose={onClose} onSent={() => promoteKey.reset()} />;
}

/** The message dialog for any target: its ways, the steps an email lacks, the send. */
export function ComposeDialog({ target, onClose, onSent }: { target: ComposeTarget; onClose: () => void; onSent?: () => void }) {
  const { t } = useTranslation();
  const copy = usePoolCopy();
  const guard = useInFlight();
  const sendKey = useDraftKey();
  const capabilities = useQuery({ queryKey: ['compose', 'capabilities'], queryFn: () => listCapabilities() });
  // The email facts (`inbox.work`); someone who may not read them lets the server decide.
  const settings = useEmailSettings();
  const mayOpenBasis = useMayOpenBasis();
  const [step, setStep] = useState<Step | null>(null);

  const live = (kind: string) =>
    capabilities.data?.find((c) => c.capability.kind_key === kind && c.effective_status === 'verified' && c.capability.has_sealed_config)?.capability.name ?? null;
  const basisFix = (channel: ContactChannel): Fix | undefined =>
    mayOpenBasis ? { label: copy('openBasis'), step: { kind: 'basis', channel } } : undefined;
  const basisBlock = (channel: 'email' | 'sms'): Option['blocked'] => {
    if (!settings.data) return null;
    // A commercial email ends with the sender's identity: without it the server refuses it.
    if (channel === 'email' && !settings.data.sender_identity_complete)
      return { text: copy('identityMissing'), fix: { label: copy('fillIdentity'), step: { kind: 'identity' } } };
    if (!target.business || settings.data.b2b_channels_in_force.includes(channel)) return null;
    if (settings.data.b2b_basis.includes(channel) && !settings.data.platform_enabled) return { text: copy('platformOff') };
    return { text: mayOpenBasis ? copy('basisOff') : `${copy('basisOff')} · ${copy('ownerOnly')}`, fix: basisFix(channel) };
  };
  const { email, phone, handle } = target;
  const direct = (way: 'email' | 'sms', to: string | null, kind: string, none: PoolCopyKey, unconnected: PoolCopyKey): Option => {
    const via = live(kind);
    return {
      way,
      to,
      via,
      blocked: !to
        ? { text: copy(none) }
        : capabilities.data && !via
          ? { text: copy(unconnected), fix: { label: copy('connectChannel'), to: connectForModule('inbox') } }
          : basisBlock(way),
    };
  };
  const handoffs: Option[] = [
    { way: 'whatsapp', to: phone, via: null, blocked: phone ? null : { text: copy('noPhone') } },
    { way: 'instagram', to: handle, via: null, blocked: handle ? null : { text: copy('noHandle') } },
  ];
  // The workspace's own phone, when one is online: WhatsApp and Instagram then go from it. A
  // person who may not use the phones gets the hand-off.
  const phones = useQuery({ queryKey: ['compose', 'phones'], queryFn: listPhones, retry: false, enabled: target.handoffs });
  const sender: Phone | null = phones.data?.find((p) => p.online) ?? null;
  // A paired phone that is not reachable now: the hand-off says so, so a missing phone is seen.
  const asleep: Phone | null = sender ? null : (phones.data?.[0] ?? null);
  const options: Option[] = [
    direct('email', email, 'mailbox', 'noEmail', 'noMailbox'),
    direct('sms', phone, 'sms_line', 'noPhone', 'noSmsLine'),
    ...(target.handoffs ? handoffs : []),
  ];
  const firstOpen = options.find((o) => !o.blocked)?.way ?? null;
  const [picked, setPicked] = useState<Way | null>(null);
  const way = picked && !options.find((o) => o.way === picked)?.blocked ? picked : firstOpen;
  const chosen = options.find((o) => o.way === way) ?? null;
  const [subject, setSubject] = useState('');
  const [text, setText] = useState('');
  // Once the person writes in a field, no draft replaces what they wrote.
  const [touched, setTouched] = useState(false);
  const drafted = useQuery({
    queryKey: ['message-draft', target.draftId, way],
    queryFn: () => target.draft!(way!),
    enabled: !!target.draft && !!way && !touched,
    staleTime: Infinity,
    gcTime: 10 * 60_000,
    retry: false,
  });
  useEffect(() => {
    if (touched || !drafted.isSuccess) return;
    setText(drafted.data?.body ?? '');
    setSubject(way === 'email' ? drafted.data?.subject ?? '' : '');
  }, [drafted.isSuccess, drafted.data, touched, way]);
  const drafting = !touched && drafted.isFetching;
  // The chat a hand-off could not open itself (a blocked pop-up): offered as a link.
  const [fallback, setFallback] = useState<{ way: Way; url: string } | null>(null);

  /** Whether `way` goes from the phone: an online phone, and text it can type on Instagram. */
  const fromPhone = (w: Way | null): boolean =>
    !!sender && (w === 'whatsapp' || (w === 'instagram' && (sender.unicode || /^[\x00-\x7F]*$/.test(text))));
  // Why the phone did not send: its failure (the chat is offered instead), or a number with no WhatsApp.
  const [phoneFailed, setPhoneFailed] = useState<false | 'failed' | 'no_whatsapp'>(false);

  const send = useMutation({
    mutationFn: async ({ tab }: { tab: Window | null }): Promise<{ kind: 'sent'; state: string } | { kind: 'handoff'; opened: boolean; url: string }> => {
      if (!chosen?.to || !way) throw new Error('no way chosen');
      try {
        const promoted = await target.contact();
        const body = text.trim();
        const channel = DIRECT[way];
        if (channel) {
          const out = await sendCommercial(promoted.person_id, {
            channel,
            text: body,
            intent: 'commercial',
            request_key: sendKey.keyFor({ id: target.draftId, way, subject, body }),
            ...(way === 'email' ? { subject: subject.trim() } : {}),
          });
          return { kind: 'sent', state: out.state };
        }
        const handoff = way as 'whatsapp' | 'instagram';
        const url = handoffUrl(handoff, chosen.to, body);
        if (fromPhone(way) && sender) {
          try {
            await chatSend({ app: handoff, to: chosen.to, text: body, phone: sender.capability_id });
          } catch (error) {
            // The phone could not send it: the chat is offered to send by hand, unless the number
            // has no WhatsApp at all.
            setPhoneFailed(isApiError(error) && error.details.reason === 'not_on_whatsapp' ? 'no_whatsapp' : 'failed');
            return { kind: 'handoff', opened: false, url };
          }
          await addNote(promoted.journey_id, handoffNote(handoff, body));
          return { kind: 'sent', state: 'sent' };
        }
        await addNote(promoted.journey_id, handoffNote(handoff, body));
        if (handoff === 'instagram') await navigator.clipboard?.writeText(body).catch(() => undefined);
        if (tab) {
          tab.opener = null;
          tab.location.href = url;
        }
        return { kind: 'handoff', opened: !!tab, url };
      } catch (error) {
        tab?.close();
        throw error;
      }
    },
    onSuccess: async (result) => {
      onSent?.();
      sendKey.reset();
      await target.refresh();
      if (result.kind === 'sent') {
        toast.success(result.state === 'sent' ? copy('sent') : result.state === 'queued' ? copy('queued') : result.state === 'held' ? copy('held') : copy('sendState', { state: result.state }));
        onClose();
      } else if (result.opened) {
        toast.success(copy('handedOff', { way: copy(WAY_LABEL[way!]) }));
        onClose();
      } else {
        setFallback({ way: way!, url: result.url });
      }
    },
    // A refused qualification or promotion may still have changed the prospect: read it again.
    onError: () => void target.refresh(),
  });

  const isHandoff = (way === 'whatsapp' || way === 'instagram') && !fromPhone(way);
  const valid = !!chosen && !chosen.blocked && text.trim() !== '' && (way !== 'email' || subject.trim() !== '');
  const submit = (e: FormEvent) => {
    e.preventDefault();
    if (!valid) return;
    // The new tab must open inside the click itself, or the browser blocks it; it is pointed at
    // the chat once the prospect is in contact, and closed again if that fails.
    const tab = isHandoff ? window.open('about:blank', '_blank') : null;
    guard((release) => send.mutate({ tab }, { onSettled: release }));
  };

  return (
    <Dialog open onOpenChange={(open) => !open && !send.isPending && onClose()}>
      <DialogContent className="max-w-lg">
        <DialogHeader>
          <DialogTitle>{target.title}</DialogTitle>
          <DialogDescription>{target.description}</DialogDescription>
        </DialogHeader>
        {fallback ? (
          <div className="flex flex-col gap-3">
            <Callout tone={phoneFailed ? 'warning' : 'info'}>
              {copy(phoneFailed === 'no_whatsapp' ? 'noWhatsapp' : phoneFailed ? 'phoneFailed' : 'popupBlocked')}
            </Callout>
            {phoneFailed !== 'no_whatsapp' && (
              <Button asChild className="self-start">
                <a href={fallback.url} target="_blank" rel="noopener noreferrer" onClick={onClose}>
                  {copy('openLink', { way: copy(WAY_LABEL[fallback.way]) })}
                </a>
              </Button>
            )}
          </div>
        ) : (
          <form className="flex flex-col gap-3" onSubmit={submit} aria-label={copy('sendMessage')}>
            <fieldset className="flex flex-col gap-1.5">
              <legend className="mb-1 text-sm font-medium">{copy('msgChannel')}</legend>
              {options.map((option) => {
                const Icon = WAY_ICON[option.way];
                const label = copy(WAY_LABEL[option.way]);
                return (
                  <label
                    key={option.way}
                    className={cn(
                      'flex items-start gap-3 rounded-lg border px-3 py-2 text-sm',
                      option.blocked ? 'border-border bg-surface-muted/50 text-muted-foreground' : 'cursor-pointer border-border hover:border-border-strong',
                      way === option.way && !option.blocked && 'border-primary ring-1 ring-primary',
                    )}
                  >
                    <input
                      type="radio"
                      name="way"
                      className="mt-1"
                      aria-label={label}
                      checked={way === option.way}
                      disabled={!!option.blocked}
                      onChange={() => setPicked(option.way)}
                    />
                    <Icon className="mt-0.5 h-4 w-4 shrink-0" aria-hidden="true" />
                    <span className="flex min-w-0 flex-1 flex-col">
                      <span className="font-medium text-foreground">
                        {label}
                        {option.to && <span className="ms-2 break-all font-normal text-muted-foreground">{option.to}</span>}
                        {option.way === 'whatsapp' && option.to && isTurkishLandline(option.to) && (
                          <span className="ms-2 rounded bg-amber-100 px-1.5 py-0.5 text-xs font-normal text-amber-900 dark:bg-amber-950 dark:text-amber-200">
                            {copy('landline')}
                          </span>
                        )}
                      </span>
                      <span className="text-xs text-muted-foreground">
                        {option.blocked ? (
                          <>
                            {option.blocked.text}
                            {option.blocked.fix && (
                              <>
                                {' · '}
                                <FixAction fix={option.blocked.fix} open={step} onStep={setStep} />
                              </>
                            )}
                          </>
                        ) : (option.way === 'whatsapp' || option.way === 'instagram') && sender && fromPhone(option.way) ? (
                          copy('viaPhone', { name: sender.name })
                        ) : (option.way === 'whatsapp' || option.way === 'instagram') && asleep ? (
                          copy('phoneOffline', { name: asleep.name })
                        ) : option.way === 'whatsapp' ? (
                          copy('handoffWhatsapp')
                        ) : option.way === 'instagram' ? (
                          copy('handoffInstagram')
                        ) : option.via ? (
                          copy('viaAccount', { name: option.via })
                        ) : null}
                      </span>
                    </span>
                  </label>
                );
              })}
            </fieldset>
            {step && settings.data && (
              <div className="rounded-lg border border-border bg-surface-muted/40 p-3">
                {step.kind === 'identity' ? (
                  <>
                    <p className="mb-2 text-sm text-muted-foreground">{copy('identityStep')}</p>
                    <SenderForm
                      missingOnly
                      settings={settings.data}
                      onSaved={() => {
                        setStep(null);
                        setPicked('email');
                      }}
                    />
                  </>
                ) : (
                  <BasisStep
                    settings={settings.data}
                    channel={step.channel}
                    onSaved={() => {
                      setStep(null);
                      send.reset();
                    }}
                  />
                )}
              </div>
            )}
            {!firstOpen && capabilities.data && !step && <Callout tone="warning">{target.noWay}</Callout>}
            {way === 'email' && (
              <label className="flex flex-col gap-1 text-sm font-medium">
                {copy('subject')}
                <Input
                  value={subject}
                  maxLength={200}
                  autoComplete="off"
                  placeholder={drafting ? copy('drafting') : undefined}
                  onChange={(e) => {
                    setTouched(true);
                    setSubject(e.target.value);
                  }}
                />
              </label>
            )}
            <div className="flex flex-col gap-1">
              <label className="flex flex-col gap-1 text-sm font-medium">
                {copy('message')}
                <Textarea
                  rows={5}
                  value={text}
                  aria-busy={drafting}
                  placeholder={drafting ? copy('drafting') : undefined}
                  onChange={(e) => {
                    setTouched(true);
                    setText(e.target.value);
                  }}
                />
              </label>
              <span className="self-end text-xs text-muted-foreground">{copy('chars', { n: [...text].length })}</span>
            </div>
            {target.afterSend && <p className="text-xs text-muted-foreground">{target.afterSend}</p>}
            {isNoPermission(send.error) ? (
              <Callout tone="warning">
                {target.basisApplies ? copy('noPermission') : copy('noConsent')}
                {target.basisApplies && !step && way && DIRECT[way] && (
                  <>
                    {' · '}
                    {basisFix(DIRECT[way]!) ? <FixAction fix={basisFix(DIRECT[way]!)!} open={step} onStep={setStep} /> : copy('ownerOnly')}
                  </>
                )}
              </Callout>
            ) : isApiError(send.error) ? (
              <ErrorCallout error={send.error} />
            ) : send.error ? (
              <Callout tone="danger">{(send.error as Error).message}</Callout>
            ) : null}
            <DialogFooter>
              <Button type="button" variant="outline" disabled={send.isPending} onClick={onClose}>
                {t('common.cancel')}
              </Button>
              <Button type="submit" disabled={!valid} loading={send.isPending}>
                {isHandoff && way === 'whatsapp' ? copy('openWhatsapp') : isHandoff && way === 'instagram' ? copy('openInstagram') : copy('send')}
              </Button>
            </DialogFooter>
          </form>
        )}
      </DialogContent>
    </Dialog>
  );
}

/** A closed way's remedy: a link to a page, or a button opening its step in the dialog. */
function FixAction({ fix, open, onStep }: { fix: Fix; open: Step | null; onStep: (step: Step | null) => void }) {
  if ('to' in fix)
    return (
      <Link to={fix.to} className="font-medium text-primary hover:underline">
        {fix.label}
      </Link>
    );
  const shown = !!open && sameStep(open, fix.step);
  return (
    <button type="button" className="font-medium text-primary hover:underline" aria-expanded={shown} onClick={() => onStep(shown ? null : fix.step)}>
      {fix.label}
    </button>
  );
}
