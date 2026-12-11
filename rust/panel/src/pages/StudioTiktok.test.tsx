import { describe, expect, it } from 'vitest';
import { fireEvent, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { mockFetch, renderAt, withStatus } from '@/test/render';
import { inboxAnswers, inboxMe } from '@/test/inbox';
import i18n from '@/i18n/config';

// TikTok's Content Sharing Guidelines (https://developers.tiktok.com/doc/content-sharing-guidelines):
// a TikTok piece waiting in Today is its posting screen, not a plain Approve button.

const h = {
  id: 'h1',
  title: 'Kısa hikâyeler',
  metric: 'engagement',
  prior_confidence: 0.4,
  derived_confidence: 0.7,
  channel: 'any',
  cadence: {},
  state: 'kept',
};
const chain = { workspace_id: 'w', born_version_id: 'v1', hypothesis_id: 'h1', arm_id: 'a1' };
const slot = {
  id: 's1',
  chain,
  capability_id: 'c1',
  scheduled_at: '2026-10-28T09:30:00Z',
  state: 'ready',
  revision: 3,
};
const overview = (awaiting: boolean) => ({
  strategy: { id: 'v1', number: 3 },
  goals: { objective: 'Daha çok yanıt', kpis: [] },
  hypotheses: [h],
  control: { revision: 2, brake_engaged: false, lanes: {} },
  lane_support: {
    organic: { visible: true, supported: true },
    paid: { visible: false, supported: false },
  },
  slots: [slot],
  today: {
    slots: [{ slot, overdue: false }],
    approvals: awaiting ? [{ slot: 's1' }] : [],
    budget_moves: [],
    blockers: awaiting
      ? [
          {
            target: { slot: 's1' },
            reason: 'human_approval_required',
            next_action: 'tiktok_posting_screen',
          },
        ]
      : [],
    paid_alerts: [],
  },
  learned: {
    hypotheses: [],
    arms: [
      {
        arm: {
          id: 'a1',
          key: { hypothesis_id: 'h1', lane: 'organic', channel: 'tiktok', content_type: 'video' },
          alpha: 2,
          beta: 3,
          weight: 0.4,
        },
        evidence: [],
      },
    ],
    lane_performance: [],
    spend_vs_cap: [],
    trends: [],
    judgments: [],
  },
  bindings: [],
});
const creator = {
  nickname: 'Jeeta Test',
  username: 'jeeta_test',
  avatar_url: 'https://p16.tiktokcdn.test/avatar.jpeg',
  privacy_level_options: ['PUBLIC_TO_EVERYONE', 'MUTUAL_FOLLOW_FRIENDS', 'SELF_ONLY'],
  comment_disabled: false,
  duet_disabled: true,
  stitch_disabled: false,
  max_video_post_duration_sec: 600,
  cannot_post: null,
};
const recentPosts = [
  {
    id: '7300000000000000002',
    title: 'Dünkü menü',
    cover_image_url: 'https://p16.tiktokcdn.test/cover-2.image',
    share_url: 'https://www.tiktok.com/@jeeta_test/video/7300000000000000002',
    created_at: '2026-10-27T09:00:00Z',
    metrics: { view_count: 1520, like_count: 98, comment_count: 4, share_count: 2 },
  },
  {
    id: '7300000000000000001',
    title: null,
    cover_image_url: null,
    share_url: 'https://www.tiktok.com/@jeeta_test/video/7300000000000000001',
    created_at: '2026-10-26T09:00:00Z',
    metrics: { view_count: 9400, like_count: 250, comment_count: 12, share_count: 7 },
  },
];
const screenAnswer = (overrides: Record<string, unknown> = {}) => ({
  slot,
  creator,
  title: 'Bugünün menüsü #yemek',
  media: { kind: 'video', duration_ms: null },
  max_title_units: 2200,
  previews: [{ url: 'https://files.example.com/files/f1', mime: 'video/mp4' }],
  approval: null,
  account_metrics: { follower_count: 1200, following_count: 45, likes_count: 8700, video_count: 31 },
  recent_posts: recentPosts,
  drafts_available: true,
  ...overrides,
});
const detail = (attempts: unknown[] = []) => ({
  slot,
  piece: { text: 'Bugünün menüsü #yemek', media: [{ kind: 'file', id: 'f1' }], adaptations: {} },
  hypothesis: h,
  brand_rules: { identity: { voice: 'Sade' }, prohibitions: [] },
  learned: overview(true).learned.arms[0].arm,
  attempts,
  measurements: [],
});
const answers = (awaiting = true, extra: Record<string, unknown> = {}) => ({
  ...inboxAnswers,
  'GET /api/auth/me': {
    ...inboxMe,
    memberships: [
      {
        ...inboxMe.memberships[0],
        permissions: [...inboxMe.memberships[0].permissions, 'materials.work', 'content.work', 'content.manage', 'social.work', 'social.manage', 'ads.work', 'ads.manage'],
      },
    ],
  },
  'GET /api/studio/overview': overview(awaiting),
  'GET /api/studio/pending': overview(awaiting).today,
  'GET /api/social/accounts': [],
  'GET /api/studio/ledger': { entries: [], next_before: null },
  'GET /api/work/pending': {
    items: [],
    agent: { overdue: false, interval_minutes: 60, last_seen_at: null },
    strategy: { approved: { number: 3 } },
  },
  'GET /api/capabilities': [
    {
      capability: { id: 'c1', name: 'Jeeta TikTok', kind_key: 'tiktok' },
      effective_status: 'verified',
    },
  ],
  'GET /api/studio/slots/s1': detail(),
  'GET /api/studio/slots/s1/tiktok': screenAnswer(),
  ...extra,
});

/** Answers for the slot passed on its screen (no attempt yet), scheduled `offset` ms from now. */
const approvedIn = (offset: number, extra: Record<string, unknown> = {}) => {
  const approved = { ...slot, scheduled_at: new Date(Date.now() + offset).toISOString() };
  const base = overview(false);
  return answers(false, {
    'GET /api/studio/overview': {
      ...base,
      slots: [approved],
      today: { ...base.today, slots: [{ slot: approved, overdue: offset < 0 }] },
    },
    'GET /api/studio/slots/s1': { ...detail(), slot: approved },
    ...extra,
  });
};

async function postingScreen() {
  const card = await screen.findByRole('region', { name: i18n.t('socialAccounts.finishTiktok') });
  return within(card).findByRole('form', { name: "TikTok'ta paylaş" });
}

describe('TikTok posting screen', () => {
  it('reads_the_account_and_presets_nothing', async () => {
    const calls = mockFetch(answers());
    renderAt('/social?slot=s1&tiktok=s1');
    const form = await postingScreen();
    // The account the post goes to, read fresh for the screen.
    expect(await within(form).findByText('Jeeta Test (@jeeta_test) hesabında paylaşılacak')).toBeInTheDocument();
    expect(calls.filter((c) => c.path === '/api/studio/slots/s1/tiktok')).toHaveLength(1);
    // A preview of the video, with nothing laid over it.
    const video = within(form).getByLabelText('Paylaşılacak video');
    expect(video).toHaveAttribute('src', 'https://files.example.com/files/f1');
    // The caption is the draft, editable.
    expect(within(form).getByLabelText('Açıklama')).toHaveValue('Bugünün menüsü #yemek');
    // Privacy: exactly the account's options, none chosen.
    const privacy = within(form).getByLabelText('Bu paylaşımı kimler görebilir');
    expect(privacy).toHaveValue('');
    expect(
      within(privacy)
        .getAllByRole('option')
        .filter((o) => o.getAttribute('value') !== '')
        .map((o) => o.textContent),
    ).toEqual(['Herkes', 'Arkadaşlar', 'Yalnızca ben']);
    // Interactions off; one the creator turned off is greyed out.
    for (const name of ['Yorum', 'Düet', 'Birleştirme (Stitch)']) {
      expect(within(form).getByRole('checkbox', { name })).not.toBeChecked();
    }
    expect(within(form).getByRole('checkbox', { name: 'Düet' })).toBeDisabled();
    expect(within(form).getByRole('checkbox', { name: 'Yorum' })).toBeEnabled();
    // The commercial content disclosure is off, its choices hidden.
    expect(within(form).getByRole('switch', { name: 'Ticari içeriği belirt' })).not.toBeChecked();
    expect(within(form).queryByRole('checkbox', { name: /Kendi markanız/ })).not.toBeInTheDocument();
    // The declaration above the button, with TikTok's link.
    expect(within(form).getByRole('link', { name: 'Müzik Kullanım Onayı' })).toHaveAttribute(
      'href',
      'https://www.tiktok.com/legal/page/global/music-usage-confirmation/en',
    );
    expect(within(form).queryByRole('link', { name: 'Markalı İçerik Politikası' })).not.toBeInTheDocument();
    // No privacy chosen: nothing can be posted; no plain approve button either.
    expect(within(form).getByRole('button', { name: "TikTok'ta paylaş" })).toBeDisabled();
    expect(within(screen.getByRole('region', { name: i18n.t('socialAccounts.finishTiktok') })).queryByRole('button', { name: 'Onayla' })).not.toBeInTheDocument();
    expect(calls.some((c) => c.method === 'POST')).toBe(false);
  });

  it('posts_exactly_what_was_chosen_and_says_it_is_sent_now_its_time_passed', async () => {
    const calls = mockFetch(answers(true, { 'POST /api/studio/slots/s1/tiktok': { revision: 3 } }));
    renderAt('/social?slot=s1&tiktok=s1');
    const user = userEvent.setup();
    const form = await postingScreen();
    const caption = await within(form).findByLabelText('Açıklama');
    await user.clear(caption);
    await user.type(caption, 'Yeni menü #lezzet');
    await user.selectOptions(within(form).getByLabelText('Bu paylaşımı kimler görebilir'), 'MUTUAL_FOLLOW_FRIENDS');
    await user.click(within(form).getByRole('checkbox', { name: 'Yorum' }));
    await user.click(within(form).getByRole('button', { name: "TikTok'ta paylaş" }));
    await waitFor(() =>
      expect(calls.find((c) => c.method === 'POST' && c.path === '/api/studio/slots/s1/tiktok')?.body).toEqual({
        expected_revision: 3,
        post: {
          mode: 'direct_post',
          title: 'Yeni menü #lezzet',
          privacy_level: 'MUTUAL_FOLLOW_FRIENDS',
          allow_comment: true,
          allow_duet: false,
          allow_stitch: false,
          disclose_commercial: false,
          your_brand: false,
          branded_content: false,
        },
      }),
    );
    // Approving sends nothing; this slot's time has passed, so the publisher sends it now.
    expect(await screen.findByText("Onaylandı. Saati geçtiği için şimdi TikTok'a gönderiliyor… İçeriğin işlenip profilinde görünmesi birkaç dakika sürebilir.")).toBeInTheDocument();
    expect(screen.queryByText(/Paylaşım durumu/)).not.toBeInTheDocument();
  });

  it('approving_a_post_planned_for_later_says_it_goes_out_by_itself_then', async () => {
    const later = { ...slot, scheduled_at: new Date(Date.now() + 2 * 24 * 60 * 60_000).toISOString() };
    mockFetch(answers(true, {
      'GET /api/studio/slots/s1': { ...detail(), slot: later },
      'GET /api/studio/slots/s1/tiktok': screenAnswer({ slot: later }),
      'POST /api/studio/slots/s1/tiktok': { revision: 3 },
    }));
    renderAt('/social?slot=s1&tiktok=s1');
    const user = userEvent.setup();
    const form = await postingScreen();
    await user.selectOptions(await within(form).findByLabelText('Bu paylaşımı kimler görebilir'), 'SELF_ONLY');
    await user.click(within(form).getByRole('button', { name: "TikTok'ta paylaş" }));
    expect(
      await screen.findByText(/^Onaylandı: .+ olunca TikTok'ta kendiliğinden paylaşılır\. Senden başka bir şey gerekmiyor\. Gönderildikten sonra içeriğin işlenip profilinde görünmesi birkaç dakika sürebilir\.$/),
    ).toBeInTheDocument();
    expect(screen.queryByText(/gönderiliyor|işleniyor|işliyor/)).not.toBeInTheDocument();
  });

  it('commercial_content_needs_a_choice_and_branded_content_is_never_private', async () => {
    mockFetch(answers());
    renderAt('/social?slot=s1&tiktok=s1');
    const user = userEvent.setup();
    const form = await postingScreen();
    const privacy = await within(form).findByLabelText('Bu paylaşımı kimler görebilir');
    await user.selectOptions(privacy, 'PUBLIC_TO_EVERYONE');
    const publish = within(form).getByRole('button', { name: "TikTok'ta paylaş" });
    expect(publish).toBeEnabled();
    await user.click(within(form).getByRole('switch', { name: 'Ticari içeriği belirt' }));
    // Turned on, it must say whom it promotes before anything is posted.
    expect(publish).toBeDisabled();
    const why =
      'İçeriğinizin sizi mi, üçüncü bir tarafı mı yoksa ikisini birden mi tanıttığını belirtmeniz gerekir.';
    expect(publish.closest('[title]')).toHaveAttribute('title', why);
    expect(within(form).getByText(why)).toBeInTheDocument();
    await user.click(within(form).getByRole('checkbox', { name: /Kendi markanız/ }));
    expect(publish).toBeEnabled();
    expect(within(form).getByText("Fotoğrafınız/videonuz 'Tanıtım içeriği' olarak etiketlenecek")).toBeInTheDocument();
    await user.click(within(form).getByRole('checkbox', { name: /Markalı içerik/ }));
    expect(within(form).getByText("Fotoğrafınız/videonuz 'Ücretli ortaklık' olarak etiketlenecek")).toBeInTheDocument();
    // Branded content: the declaration names its policy, and "Only me" cannot be chosen.
    expect(within(form).getByRole('link', { name: 'Markalı İçerik Politikası' })).toHaveAttribute(
      'href',
      'https://www.tiktok.com/legal/page/global/bc-policy/en',
    );
    const onlyMe = within(privacy).getByRole('option', { name: 'Yalnızca ben' });
    expect(onlyMe).toBeDisabled();
    expect(onlyMe).toHaveAttribute('title', "Markalı içeriğin görünürlüğü 'Yalnızca ben' olamaz.");
  });

  it('a_private_post_cannot_be_branded_content', async () => {
    mockFetch(answers());
    renderAt('/social?slot=s1&tiktok=s1');
    const user = userEvent.setup();
    const form = await postingScreen();
    await user.selectOptions(await within(form).findByLabelText('Bu paylaşımı kimler görebilir'), 'SELF_ONLY');
    await user.click(within(form).getByRole('switch', { name: 'Ticari içeriği belirt' }));
    expect(within(form).getByRole('checkbox', { name: /Markalı içerik/ })).toBeDisabled();
    expect(within(form).getByText("Markalı içeriğin görünürlüğü 'Yalnızca ben' olamaz.")).toBeInTheDocument();
    expect(within(form).getByRole('checkbox', { name: /Kendi markanız/ })).toBeEnabled();
  });

  it('an_account_that_cannot_post_now_stops_the_attempt', async () => {
    mockFetch(
      answers(true, {
        'GET /api/studio/slots/s1/tiktok': screenAnswer({
          creator: { ...creator, cannot_post: 'spam_risk_too_many_posts' },
        }),
      }),
    );
    renderAt('/social?slot=s1&tiktok=s1');
    const card = await screen.findByRole('region', { name: i18n.t('socialAccounts.finishTiktok') });
    expect(
      await within(card).findByText('Bu TikTok hesabı şu anda paylaşım yapamıyor. Daha sonra yeniden deneyin.'),
    ).toBeInTheDocument();
    expect(within(card).queryByRole('button', { name: "TikTok'ta paylaş" })).not.toBeInTheDocument();
  });

  it('a_video_longer_than_the_account_may_post_cannot_be_posted', async () => {
    mockFetch(answers());
    renderAt('/social?slot=s1&tiktok=s1');
    const user = userEvent.setup();
    const form = await postingScreen();
    await user.selectOptions(await within(form).findByLabelText('Bu paylaşımı kimler görebilir'), 'SELF_ONLY');
    const video = within(form).getByLabelText('Paylaşılacak video');
    Object.defineProperty(video, 'duration', { configurable: true, value: 601.2 });
    fireEvent(video, new Event('loadedmetadata'));
    expect(
      await within(form).findByText('Bu video 602 sn; bu hesap en fazla 600 sn\'lik video paylaşabilir.'),
    ).toBeInTheDocument();
    expect(within(form).getByRole('button', { name: "TikTok'ta paylaş" })).toBeDisabled();
  });

  it('photo_posts_offer_comments_only', async () => {
    mockFetch(
      answers(true, {
        'GET /api/studio/slots/s1/tiktok': screenAnswer({
          media: { kind: 'photos' },
          max_title_units: 4000,
          previews: [
            { url: 'https://files.example.com/files/p1', mime: 'image/png' },
            { url: 'https://files.example.com/files/p2', mime: 'image/png' },
          ],
        }),
      }),
    );
    renderAt('/social?slot=s1&tiktok=s1');
    const form = await postingScreen();
    expect(await within(form).findByRole('img', { name: 'Paylaşılacak fotoğraf 2' })).toHaveAttribute(
      'src',
      'https://files.example.com/files/p2',
    );
    expect(within(form).getByRole('checkbox', { name: 'Yorum' })).toBeInTheDocument();
    expect(within(form).queryByRole('checkbox', { name: 'Düet' })).not.toBeInTheDocument();
    expect(within(form).queryByRole('checkbox', { name: 'Birleştirme (Stitch)' })).not.toBeInTheDocument();
  });

  it('a_refused_choice_is_explained', async () => {
    mockFetch(
      answers(true, {
        'POST /api/studio/slots/s1/tiktok': withStatus(422, {
          code: 'VALIDATION',
          message: 'refused',
          details: { field: 'post', reason: 'tiktok_privacy_not_offered' },
        }),
      }),
    );
    renderAt('/social?slot=s1&tiktok=s1');
    const user = userEvent.setup();
    const form = await postingScreen();
    await user.selectOptions(await within(form).findByLabelText('Bu paylaşımı kimler görebilir'), 'PUBLIC_TO_EVERYONE');
    await user.click(within(form).getByRole('button', { name: "TikTok'ta paylaş" }));
    expect(
      await within(form).findByText('Bu hesap artık bu gizlilik seçeneğini sunmuyor. Yeniden seçin.'),
    ).toBeInTheDocument();
  });

  it('a_posted_piece_shows_its_status_while_tiktok_processes_it', async () => {
    mockFetch(
      answers(false, {
        'GET /api/studio/overview': {
          ...overview(false),
          today: {
            ...overview(false).today,
            blockers: [{ target: { slot: 's1' }, reason: 'publish_processing' }],
          },
        },
        'GET /api/studio/slots/s1': detail([
          {
            state: 'unknown',
            outcome: { status: 'observed', evidence: { external_id: 'v_pub_1', url: null } },
          },
        ]),
      }),
    );
    renderAt('/social?slot=s1&tiktok=s1');
    const card = await screen.findByRole('region', { name: i18n.t('socialAccounts.finishTiktok') });
    // One line: TikTok is working on it, which takes minutes; not an uncertain outcome to review.
    expect(
      await within(card).findByText('TikTok paylaşımı işliyor; profilde görünmesi birkaç dakika sürebilir.'),
    ).toBeInTheDocument();
    expect(within(card).queryByText('Yayın sonucu belirsiz')).not.toBeInTheDocument();
    expect(within(card).queryByText(/Onaylandı/)).not.toBeInTheDocument();
    expect(within(card).queryByRole('form', { name: "TikTok'ta paylaş" })).not.toBeInTheDocument();
  });

  it('a_passed_post_waits_for_its_time_until_the_time_has_passed', async () => {
    mockFetch(approvedIn(60 * 60_000));
    renderAt('/social?slot=s1&tiktok=s1');
    const card = await screen.findByRole('region', { name: i18n.t('socialAccounts.finishTiktok') });
    expect(
      await within(card).findByText(/^Onaylandı: .+ olunca TikTok'ta kendiliğinden paylaşılır\. Senden başka bir şey gerekmiyor\. Gönderildikten sonra içeriğin işlenip profilinde görünmesi birkaç dakika sürebilir\.$/),
    ).toBeInTheDocument();
    // One confirmation, not an internal status line.
    expect(within(card).queryByText(/Paylaşım durumu|Yayınlandıktan sonra/)).not.toBeInTheDocument();
  });

  it('a_passed_post_whose_time_has_passed_is_being_sent_not_waiting', async () => {
    mockFetch(approvedIn(-60 * 60_000));
    renderAt('/social?slot=s1&tiktok=s1');
    const card = await screen.findByRole('region', { name: i18n.t('socialAccounts.finishTiktok') });
    expect(
      await within(card).findByText("Onaylandı. Saati geçtiği için şimdi TikTok'a gönderiliyor… İçeriğin işlenip profilinde görünmesi birkaç dakika sürebilir."),
    ).toBeInTheDocument();
    expect(within(card).queryByText(/kendiliğinden paylaşılır/)).not.toBeInTheDocument();
  });

  it('a_passed_draft_whose_time_has_passed_is_being_sent_to_the_drafts', async () => {
    mockFetch(
      approvedIn(-60 * 60_000, {
        'GET /api/studio/slots/s1/tiktok/metrics': {
          post: null,
          metrics: null,
          source: null,
          read_at: null,
          draft: true,
        },
      }),
    );
    renderAt('/social?slot=s1&tiktok=s1');
    const card = await screen.findByRole('region', { name: i18n.t('socialAccounts.finishTiktok') });
    expect(
      await within(card).findByText(
        "Onaylandı. Saati geçtiği için şimdi TikTok'taki taslaklarına gönderiliyor…",
      ),
    ).toBeInTheDocument();
  });

  it('a_failed_post_says_why_and_not_that_it_is_being_processed', async () => {
    mockFetch(
      answers(false, {
        'GET /api/studio/overview': {
          ...overview(false),
          today: {
            ...overview(false).today,
            blockers: [
              {
                target: { slot: 's1' },
                reason: 'publish_permanent',
                next_action: 'review_publication_duplicate_risk',
              },
            ],
          },
        },
        'GET /api/studio/slots/s1': detail([
          {
            state: 'failed',
            failure_reason:
              'permanent: tiktok: HTTP 403 unaudited_client_can_only_post_to_private_accounts',
          },
        ]),
      }),
    );
    renderAt('/social?slot=s1&tiktok=s1');
    const card = await screen.findByRole('region', { name: i18n.t('socialAccounts.finishTiktok') });
    expect(await within(card).findByText(/^Yayınlanamadı/)).toBeInTheDocument();
    expect(within(card).queryByText(/işliyor/)).not.toBeInTheDocument();
    // Never sent again: Today says so and offers its way out.
    expect(within(card).getByText(/Jeeta bu paylaşımı yeniden göndermez/)).toBeInTheDocument();
    expect(within(card).getByRole('button', { name: 'İçeriği iptal et' })).toBeInTheDocument();
  });

  it('shows_the_accounts_counters_and_recent_videos_under_its_name', async () => {
    mockFetch(answers());
    renderAt('/social?slot=s1&tiktok=s1');
    const form = await postingScreen();
    const counters = await within(form).findByRole('list', { name: 'TikTok hesabının sayaçları' });
    for (const text of ['Takipçi: 1.200', 'Takip edilen: 45', 'Beğeni: 8.700', 'Video: 31']) {
      expect(within(counters).getByText(text)).toBeInTheDocument();
    }
    const videos = within(form).getByRole('list', { name: 'Son videolar' });
    // The list's own items (each holds its counters as a list of its own).
    const items = Array.from(videos.children) as HTMLElement[];
    expect(items).toHaveLength(2);
    // Newest first, each linking to its TikTok page, with its cover, date and counters.
    const first = within(items[0]).getByRole('link', { name: /Dünkü menü/ });
    expect(first).toHaveAttribute('href', 'https://www.tiktok.com/@jeeta_test/video/7300000000000000002');
    // The cover is decorative beside the title.
    expect(items[0].querySelector('img')).toHaveAttribute('src', 'https://p16.tiktokcdn.test/cover-2.image');
    expect(items[0]).toHaveTextContent('İzlenme: 1.520');
    expect(items[0]).toHaveTextContent('Beğeni: 98');
    expect(items[0]).toHaveTextContent('Yorum: 4');
    expect(items[0]).toHaveTextContent('Paylaşım: 2');
    expect(items[0].querySelector('time')).toHaveAttribute('dateTime', '2026-10-27T09:00:00Z');
    // An untitled video without a cover still lists.
    expect(within(items[1]).getByRole('link', { name: /Başlıksız video/ })).toBeInTheDocument();
    expect(items[1]).toHaveTextContent('İzlenme: 9.400');
  });

  it('a_cover_that_does_not_load_gives_way_to_a_placeholder', async () => {
    mockFetch(answers());
    renderAt('/social?slot=s1&tiktok=s1');
    const form = await postingScreen();
    const videos = await within(form).findByRole('list', { name: 'Son videolar' });
    const first = videos.children[0] as HTMLElement;
    const cover = first.querySelector('img');
    expect(cover).not.toBeNull();
    // A cover the browser cannot load (TikTok's photo covers, for one) leaves no broken image.
    fireEvent.error(cover!);
    expect(first.querySelector('img')).toBeNull();
    expect(within(first).getByText('Önizleme yok')).toBeInTheDocument();
    // An item without a cover shows the same placeholder.
    expect(within(videos.children[1] as HTMLElement).getByText('Önizleme yok')).toBeInTheDocument();
  });

  it('an_avatar_that_does_not_load_is_left_out', async () => {
    mockFetch(answers());
    renderAt('/social?slot=s1&tiktok=s1');
    const form = await postingScreen();
    const avatar = form.querySelector('img[src="https://p16.tiktokcdn.test/avatar.jpeg"]');
    expect(avatar).not.toBeNull();
    // TikTok's avatar URLs are signed and expire: no broken image is shown.
    fireEvent.error(avatar!);
    expect(form.querySelector('img[src="https://p16.tiktokcdn.test/avatar.jpeg"]')).toBeNull();
  });

  it('works_without_the_counters_when_tiktok_did_not_give_them', async () => {
    mockFetch(
      answers(true, {
        'GET /api/studio/slots/s1/tiktok': screenAnswer({ account_metrics: null, recent_posts: null }),
      }),
    );
    renderAt('/social?slot=s1&tiktok=s1');
    const form = await postingScreen();
    expect(await within(form).findByText('Jeeta Test (@jeeta_test) hesabında paylaşılacak')).toBeInTheDocument();
    expect(within(form).queryByRole('list', { name: 'TikTok hesabının sayaçları' })).not.toBeInTheDocument();
    expect(within(form).queryByRole('list', { name: 'Son videolar' })).not.toBeInTheDocument();
    expect(within(form).getByLabelText('Bu paylaşımı kimler görebilir')).toBeInTheDocument();
  });

  it('says_when_the_account_has_no_public_video_yet', async () => {
    mockFetch(
      answers(true, { 'GET /api/studio/slots/s1/tiktok': screenAnswer({ recent_posts: [] }) }),
    );
    renderAt('/social?slot=s1&tiktok=s1');
    const form = await postingScreen();
    expect(await within(form).findByText('Henüz herkese açık video yok.')).toBeInTheDocument();
  });

  it('a_published_post_shows_its_counters_in_the_slot_detail', async () => {
    // In the plan's seven days, whenever the test runs.
    const published = { ...slot, scheduled_at: new Date().toISOString(), state: 'published', revision: 4 };
    mockFetch(
      answers(false, {
        'GET /api/studio/overview': {
          ...overview(false),
          slots: [published],
          today: { ...overview(false).today, slots: [] },
        },
        'GET /api/studio/slots/s1': {
          ...detail([
            {
              state: 'succeeded',
              outcome: {
                status: 'succeeded',
                evidence: {
                  external_id: '7300000000000000003',
                  url: 'https://www.tiktok.com/@jeeta_test/video/7300000000000000003',
                },
              },
            },
          ]),
          slot: published,
        },
        'GET /api/studio/slots/s1/tiktok/metrics': {
          post: {
            external_id: '7300000000000000003',
            url: 'https://www.tiktok.com/@jeeta_test/video/7300000000000000003',
          },
          metrics: { view_count: 42, like_count: 3, comment_count: 1, share_count: 0 },
          source: 'live',
          read_at: '2026-10-28T10:00:00Z',
        },
      }),
    );
    renderAt('/social?slot=s1&tiktok=s1');
    const editor = await screen.findByRole('region', { name: i18n.t('socialAccounts.finishTiktok') });
    const counters = await within(editor).findByRole('list', { name: 'Paylaşımın TikTok sayaçları' });
    for (const text of ['İzlenme: 42', 'Beğeni: 3', 'Yorum: 1', 'Paylaşım: 0']) {
      expect(within(counters).getByText(text)).toBeInTheDocument();
    }
    expect(within(editor).getByText("TikTok'tan canlı okundu")).toBeInTheDocument();
  });

  it('a_published_post_tiktok_gives_no_counters_for_says_so', async () => {
    // In the plan's seven days, whenever the test runs.
    const published = { ...slot, scheduled_at: new Date().toISOString(), state: 'published', revision: 4 };
    mockFetch(
      answers(false, {
        'GET /api/studio/overview': {
          ...overview(false),
          slots: [published],
          today: { ...overview(false).today, slots: [] },
        },
        'GET /api/studio/slots/s1': { ...detail(), slot: published },
        'GET /api/studio/slots/s1/tiktok/metrics': {
          post: { external_id: 'v_pub_file~v2-1.7', url: null },
          metrics: null,
          source: null,
          read_at: null,
        },
      }),
    );
    renderAt('/social?slot=s1&tiktok=s1');
    const editor = await screen.findByRole('region', { name: i18n.t('socialAccounts.finishTiktok') });
    expect(
      await within(editor).findByText(
        "TikTok bu paylaşım için henüz sayaç vermiyor; yalnızca paylaşanın görebildiği bir paylaşımın sayacı olmaz.",
      ),
    ).toBeInTheDocument();
  });

  it('suggests_the_draft_after_tiktok_refused_an_unaudited_app_and_still_lets_the_human_choose', async () => {
    const calls = mockFetch(answers(true, {
      'GET /api/studio/slots/s1/tiktok': screenAnswer({ suggest_draft: true }),
      'POST /api/studio/slots/s1/tiktok': { revision: 3 },
    }));
    renderAt('/social?slot=s1&tiktok=s1');
    const user = userEvent.setup();
    const form = await postingScreen();
    const how = await within(form).findByRole('radiogroup', { name: 'Nasıl gönderilsin' });
    const draftRadio = within(how).getByRole('radio', { name: "TikTok'a taslak olarak gönder (TikTok uygulamasında tamamla)" });
    expect(draftRadio).toBeChecked();
    expect(within(how).getByText(i18n.t('studio.tiktok.draftSuggested'))).toBeInTheDocument();
    // Nothing is sent until the human presses the button; they may still post directly.
    expect(calls.some((c) => c.method === 'POST')).toBe(false);
    await user.click(within(how).getByRole('radio', { name: 'Doğrudan paylaş' }));
    expect(within(form).getByLabelText('Bu paylaşımı kimler görebilir')).toBeInTheDocument();
  });

  it('suggests_nothing_when_drafts_are_not_granted', async () => {
    mockFetch(answers(true, { 'GET /api/studio/slots/s1/tiktok': screenAnswer({ suggest_draft: true, drafts_available: false }) }));
    renderAt('/social?slot=s1&tiktok=s1');
    const form = await postingScreen();
    const how = await within(form).findByRole('radiogroup', { name: 'Nasıl gönderilsin' });
    expect(within(how).getByRole('radio', { name: 'Doğrudan paylaş' })).toBeChecked();
    expect(within(how).queryByText(i18n.t('studio.tiktok.draftSuggested'))).not.toBeInTheDocument();
  });

  it('posts_directly_unless_the_draft_is_chosen', async () => {
    mockFetch(answers());
    renderAt('/social?slot=s1&tiktok=s1');
    const form = await postingScreen();
    const how = await within(form).findByRole('radiogroup', { name: 'Nasıl gönderilsin' });
    expect(within(how).getByRole('radio', { name: 'Doğrudan paylaş' })).toBeChecked();
    expect(
      within(how).getByRole('radio', { name: "TikTok'a taslak olarak gönder (TikTok uygulamasında tamamla)" }),
    ).not.toBeChecked();
  });

  it('a_video_draft_sends_the_file_alone_and_says_where_to_finish_it', async () => {
    const calls = mockFetch(answers(true, { 'POST /api/studio/slots/s1/tiktok': { revision: 3 } }));
    renderAt('/social?slot=s1&tiktok=s1');
    const user = userEvent.setup();
    const form = await postingScreen();
    await user.click(
      await within(form).findByRole('radio', {
        name: "TikTok'a taslak olarak gönder (TikTok uygulamasında tamamla)",
      }),
    );
    // The Direct Post's settings are chosen in TikTok for a draft; a video draft takes no caption.
    expect(within(form).queryByLabelText('Bu paylaşımı kimler görebilir')).not.toBeInTheDocument();
    expect(within(form).queryByRole('checkbox', { name: 'Yorum' })).not.toBeInTheDocument();
    expect(within(form).queryByRole('switch', { name: 'Ticari içeriği belirt' })).not.toBeInTheDocument();
    expect(within(form).queryByLabelText('Açıklama')).not.toBeInTheDocument();
    expect(
      within(form).getByText(
        "Video taslağı açıklama almaz: açıklamayı paylaşımı tamamlarken TikTok'ta yazarsınız.",
      ),
    ).toBeInTheDocument();
    expect(within(form).getByText(/TikTok gelen kutunuza bir bildirim gönderir/)).toBeInTheDocument();
    // Still the preview and TikTok's declaration; nothing sent until the button is pressed.
    expect(within(form).getByLabelText('Paylaşılacak video')).toBeInTheDocument();
    expect(within(form).getByRole('link', { name: 'Müzik Kullanım Onayı' })).toBeInTheDocument();
    expect(calls.some((c) => c.method === 'POST')).toBe(false);
    await user.click(within(form).getByRole('button', { name: 'TikTok taslaklarına gönder' }));
    await waitFor(() =>
      expect(calls.find((c) => c.method === 'POST' && c.path === '/api/studio/slots/s1/tiktok')?.body).toEqual({
        expected_revision: 3,
        post: {
          mode: 'draft',
          title: '',
          privacy_level: '',
          allow_comment: false,
          allow_duet: false,
          allow_stitch: false,
          disclose_commercial: false,
          your_brand: false,
          branded_content: false,
        },
      }),
    );
    expect(await screen.findByText("Onaylandı. Saati geçtiği için şimdi TikTok'taki taslaklarına gönderiliyor…")).toBeInTheDocument();
  });

  it('a_photo_draft_keeps_its_caption', async () => {
    const calls = mockFetch(
      answers(true, {
        'GET /api/studio/slots/s1/tiktok': screenAnswer({
          media: { kind: 'photos' },
          max_title_units: 4000,
          previews: [{ url: 'https://files.example.com/files/p1', mime: 'image/png' }],
        }),
        'POST /api/studio/slots/s1/tiktok': { revision: 3 },
      }),
    );
    renderAt('/social?slot=s1&tiktok=s1');
    const user = userEvent.setup();
    const form = await postingScreen();
    await user.click(
      await within(form).findByRole('radio', {
        name: "TikTok'a taslak olarak gönder (TikTok uygulamasında tamamla)",
      }),
    );
    expect(within(form).getByLabelText('Açıklama')).toHaveValue('Bugünün menüsü #yemek');
    await user.click(within(form).getByRole('button', { name: 'TikTok taslaklarına gönder' }));
    await waitFor(() =>
      expect(
        (calls.find((c) => c.method === 'POST')?.body as { post: { mode: string; title: string } }).post,
      ).toMatchObject({ mode: 'draft', title: 'Bugünün menüsü #yemek', privacy_level: '' }),
    );
  });

  it('drafts_need_tiktok_reconnected_when_the_grant_lacks_them', async () => {
    mockFetch(
      answers(true, { 'GET /api/studio/slots/s1/tiktok': screenAnswer({ drafts_available: false }) }),
    );
    renderAt('/social?slot=s1&tiktok=s1');
    const form = await postingScreen();
    expect(
      await within(form).findByRole('radio', {
        name: "TikTok'a taslak olarak gönder (TikTok uygulamasında tamamla)",
      }),
    ).toBeDisabled();
    expect(within(form).getByText('Taslakları açmak için TikTok\'u yeniden bağlayın.')).toBeInTheDocument();
    expect(within(form).getByRole('link', { name: 'Bağlantıyı kontrol et' })).toHaveAttribute('href', '/capabilities');
    // Direct posts stay as they were.
    expect(within(form).getByRole('radio', { name: 'Doğrudan paylaş' })).toBeChecked();
  });

  it('a_draft_on_its_way_says_it_goes_to_the_tiktok_drafts', async () => {
    mockFetch(
      answers(false, {
        'GET /api/studio/slots/s1': detail([
          { state: 'unknown', outcome: { status: 'observed', evidence: { external_id: 'v_inbox_file~1', url: null } } },
        ]),
        'GET /api/studio/slots/s1/tiktok/metrics': {
          post: null,
          metrics: null,
          source: null,
          read_at: null,
          draft: true,
        },
      }),
    );
    renderAt('/social?slot=s1&tiktok=s1');
    const card = await screen.findByRole('region', { name: i18n.t('socialAccounts.finishTiktok') });
    expect(
      await within(card).findByText("TikTok taslağı işliyor; bitince TikTok'un bildirimiyle paylaşırsın."),
    ).toBeInTheDocument();
  });

  it('a_sent_draft_says_where_it_is_in_the_slot_detail', async () => {
    // In the plan's seven days, whenever the test runs.
    const published = { ...slot, scheduled_at: new Date().toISOString(), state: 'published', revision: 4 };
    mockFetch(
      answers(false, {
        'GET /api/studio/overview': {
          ...overview(false),
          slots: [published],
          today: { ...overview(false).today, slots: [] },
        },
        'GET /api/studio/slots/s1': { ...detail(), slot: published },
        'GET /api/studio/slots/s1/tiktok/metrics': {
          post: { external_id: 'v_inbox_file~v2-1.7300000000000000010', url: null },
          metrics: null,
          source: null,
          read_at: null,
          draft: true,
        },
      }),
    );
    renderAt('/social?slot=s1&tiktok=s1');
    const editor = await screen.findByRole('region', { name: i18n.t('socialAccounts.finishTiktok') });
    expect(
      await within(editor).findByText(
        'TikTok taslaklarınıza gönderildi: düzenlemeyi bitirip paylaşmak için TikTok gelen kutunuzdaki bildirimi açın. Taslağın sayacı olmaz.',
      ),
    ).toBeInTheDocument();
  });

  it('speaks_english_with_tiktoks_own_words', async () => {
    await i18n.changeLanguage('en');
    try {
      mockFetch(answers());
      renderAt('/social?slot=s1&tiktok=s1');
      const user = userEvent.setup();
      const card = await screen.findByRole('region', { name: i18n.t('socialAccounts.finishTiktok') });
      const form = await within(card).findByRole('form', { name: 'Post to TikTok' });
      await user.click(await within(form).findByRole('switch', { name: 'Disclose commercial content' }));
      expect(
        within(form).getByText('You need to indicate if your content promotes yourself, a third party, or both.'),
      ).toBeInTheDocument();
      expect(within(form).getByText(/By posting, you agree to TikTok's/)).toHaveTextContent(
        "By posting, you agree to TikTok's Music Usage Confirmation.",
      );
      await user.click(within(form).getByRole('checkbox', { name: /Branded content/ }));
      expect(within(form).getByText("Your photo/video will be labeled as 'Paid partnership'")).toBeInTheDocument();
      expect(within(form).getByText(/By posting, you agree to TikTok's/)).toHaveTextContent(
        "By posting, you agree to TikTok's Branded Content Policy and Music Usage Confirmation.",
      );
    } finally {
      await i18n.changeLanguage('tr');
    }
  });
});

describe('TikTok processing notice', () => {
  it('the_approval_says_it_may_take_a_few_minutes_in_tiktoks_words', () => {
    expect(i18n.getFixedT('en')('studio.tiktok.approved', { time: 'x' })).toMatch(
      /it may take a few minutes for the content to process and be visible on your profile\.$/,
    );
    expect(i18n.getFixedT('en')('studio.tiktok.status.due')).toMatch(
      /it may take a few minutes for the content to process and be visible on your profile\.$/i,
    );
    expect(i18n.getFixedT('tr')('studio.tiktok.approved', { time: 'x' })).toMatch(/birkaç dakika sürebilir\.$/);
    expect(i18n.getFixedT('tr')('studio.tiktok.status.due')).toMatch(/birkaç dakika sürebilir\.$/);
    // A draft is posted by the creator in TikTok: its words are its own.
    expect(i18n.getFixedT('en')('studio.tiktok.approvedDraft', { time: 'x' })).not.toMatch(/few minutes/);
  });
});
