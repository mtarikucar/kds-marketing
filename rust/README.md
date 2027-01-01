# Jeeta — Rust çalışma alanı

Jeeta'nın Rust ile yeniden yazımı: tek ikili (`jeeta`), altıgen (hexagonal) mimaride ayrılmış crate'ler.
Tasarım belgesi: `docs/superpowers/specs/2026-10-22-jeeta-rust-yeniden-yazim-design.md`.

İkilinin iki alt komutu vardır:

| Komut | Ne yapar |
|---|---|
| `jeeta serve` | HTTP sunucusu: panel (`/`), panelin JSON API'si (`/api/*`), `/healthz`, MCP uç noktası (`/mcp`) ve sağlayıcıların webhook kapısı (`/hooks/*`), tek dinleyicide; ayrıca zamanlanmış işler |
| `jeeta mcp-stdio` | MCP araçlarını stdin/stdout üzerinden, `JEETA_STDIO_API_KEY` anahtarı adına sunar; HTTP yoktur |
| `jeeta --help` | Kullanımı yazdırır |

Bilinmeyen bir komut kullanımı yazdırır ve `2` koduyla çıkar. Yapılandırma, veritabanı bağlantısı, veritabanı
rolü ya da göç hatası tek, okunur bir satır yazdırır (ör.
`jeeta: configuration: JEETA_SECRET_KEY: must be 64 hexadecimal characters …`) ve `1` koduyla çıkar.

## Önkoşullar

- [rustup](https://rustup.rs). `rust-toolchain.toml` sürümü (Rust 1.96.0) ve `rustfmt`/`clippy`
  bileşenlerini ilk `cargo` çağrısında kendisi kurar.
- cargo-deny 0.19: `cargo install cargo-deny --locked`
- PostgreSQL **14 veya üstü** (yerelde ve CI'da 16). Taban sürümü iki deyim belirler: göçteki
  `create or replace trigger` 14 ister; test veritabanlarını silen `drop database … with (force)` 13 ister.
- Panel için Node 24 ve pnpm 9.

## Yerelde çalıştırma

1. Veritabanı ve uygulama rolü. Rol **süper kullanıcı olmamalı** ve `BYPASSRLS` taşımamalıdır (bkz.
   [Satır düzeyi güvenlik](#satır-düzeyi-güvenlik-rls-ve-veritabanı-rolleri)); öyleyse `jeeta` açılmayı
   reddeder. Yönetici olarak:

   ```sh
   psql postgres://postgres@localhost:5432/postgres <<'SQL'
   create role jeeta login password 'yerel-bir-parola' nosuperuser nobypassrls nocreatedb nocreaterole;
   create database jeeta owner jeeta;
   SQL
   ```

2. Ayarlar. `.env` git'e girmez; sırlar yalnızca orada durur:

   ```sh
   cd rust
   cp .env.example .env
   # .env içinde en azından:
   #   JEETA_DATABASE_URL=postgres://jeeta:yerel-bir-parola@localhost:5432/jeeta
   #   JEETA_SECRET_KEY=<openssl rand -hex 32 çıktısı>
   #   JEETA_PRICE_MINOR=<işletmenin belirlediği pozitif küçük birim tutarı>
   #   JEETA_PRICE_CURRENCY=<üç büyük ASCII harfi>
   #   JEETA_BANK_INSTRUCTIONS=<havale bilgileri>
   #   JEETA_COOKIE_SECURE=false        (yalnızca http://localhost için)
   #   JEETA_PANEL_DIR=panel/dist
   ```

3. Panel ve sunucu:

   ```sh
   make panel-install panel-build   # panel/dist
   make dev                         # cargo run --locked -p jeeta -- serve
   ```

   İkili önce `rust/.env`'i, yoksa çalışılan dizindeki `.env`'i okur; ortamda zaten tanımlı değişkenler
   dosyadakileri ezer. Açılışta sırasıyla: veritabanına bağlanır, rolün RLS'i atlamadığını denetler,
   bekleyen göçleri uygular (boş bir veritabanında `migrations are up to date applied=4 total=4`),
   yapılandırılmışsa ilk platform operatörünü açar, sonra dinlemeye başlar:

   ```text
   INFO jeeta::serve: provider apps: OAuth needs a configured app; webhook and redirect addresses need the public base URL providers="none" public_base_url="unset (JEETA_PUBLIC_BASE_URL)"
   INFO jeeta::serve: outreach email: campaigns launch and send only while JEETA_OUTREACH_ENABLED is on outreach_enabled=false
   INFO jeeta::serve: tiktok videos: uploaded (FILE_UPLOAD) unless JEETA_TIKTOK_VIDEO_PULL is on, then pulled from the file store (PULL_FROM_URL, its host verified at TikTok) tiktok_video_pull=false
   INFO jeeta::serve: jeeta is listening bind=127.0.0.1:8080 panel=served from panel/dist allowed_hosts=0 migrations_applied=4
   ```

   İlk satır hangi sağlayıcı uygulamalarının yapılandırıldığını (yalnız adları: `meta`, `instagram`,
   `x`; kimlik ya da sır asla) ve genel adresi yazar (bkz. [Sağlayıcı uygulamaları](#sağlayıcı-uygulamaları)).

   `curl -s localhost:8080/healthz` → `{"ok":true}`; tarayıcıda `http://127.0.0.1:8080/` paneli açar.

4. Durdurma: `Ctrl-C` (SIGINT) ya da SIGTERM. Sunucu yeni bağlantı almayı bırakır, açık bağlantılara
   en çok 10 saniye tanır, sonra kapanır (açık bir MCP olay akışı bu süreyi doldurur).

### Göçler

`0005`/`0006`, #360/#361 birleştirilene kadar yerinde değişebilir; yerel veritabanları yeniden oluşturulur.

`migrations/` içindeki her göç bir `NNNN_ad.up.sql` / `NNNN_ad.down.sql` çiftidir; ikisi de yeniden
çalıştırılabilir (idempotent) ve `jt_pg/tests/migrations.rs` bütün kümeyi yukarı → aşağı → yukarı
döndürür. `0001`–`0032` arasında otuz iki göç vardır:

| Göç | Ne yapar |
|---|---|
| `0001_foundation` | çalışma alanları, kullanıcılar, oturumlar, roller, üyelikler, API anahtarları, ajan bağlantıları, günlük, platform operatörleri |
| `0002_strategy` | strateji sürümleri, hipotezler, istişare kaydı |
| `0003_capabilities` | kabiliyetler (bildiren ajan bağlantısı `declared_by_connection` dahil), gruplar (adı alan içinde büyük/küçük harf ayırmadan tek: `capability_groups_name_ci`, `lower(name)` üzerinde), bütçe kalemleri ve bağları, harcama kaydı, çalışma alanı politikaları |
| `0004_role_permissions_backfill` | M1a'dan önce açılmış alanların sistem `owner` ve `manager` rollerine `capabilities.manage` ve `budget.manage` izinlerini ekler (özel rollere ve `rep`'e dokunmaz; `down` yalnız bu iki anahtarı o iki rolden çıkarır) ve ajan yoklamasının son kaydını bulan kısmi dizini (`ledger_entries_agent_connection_idx`, yalnız `action = 'work.checkin'` satırları) açar |
| `0005_connectors` | gelen olaylar (`inbound_events`: alan, sağlayıcı ve sağlayıcının kimliği başına bir kez; ham gövde ayrı sütunda; bir tetikleyici yalnız `processed_at`'in yazılmasına ve `raw`'ın silinmesine izin verir, satır silinmez; geçmiş için en yenisi başta bir dizin), bekleyen OAuth akışları (`oauth_pending`: imzalı durumun özeti bütün alanlarda tek, PKCE doğrulayıcısı ve varlıklar mühürlü; akışın oturum açtığı uygulama `app`; yeniden bağlama akışı yenilediği kabiliyeti `capability_id` ile adlar), prob kayıtları (`probe_runs`, yalnız eklenir; bir tetikleyici her değişikliği ve 30 günden genç bir kaydın silinmesini reddeder); bütçe kalemlerine emekliye ayrılma zamanı (`budget_items.retired_at`, canlı kalemde `null`; `down` yalnız bu sütunu düşürür) |
| `0006_inbox` | Gelen kutusu için 13 alan tablosu (36 toplam): kişiler, kimlikler, konuşmalar, mesajlar, yolculuklar ve olayları, görevler, notlar, birleştirmeler, kayıp nedenleri, tüketici kayıtları, gönderim kuyruğu ve 24 saatlik istek anahtarları. FORCE RLS ve bileşik yabancı anahtarlar; varsayılan kayıp nedenleri ve sistem rollerinin gelen kutusu izinleri geriye dönük eklenir. |
| `0007_inbox_policy` | Alan politikalarına `inbox_policy` sütunu ekler; mevcut durum etiketlerini korur, yeni tablo eklemez. |
| `0008_inbox_compliance` | İzinler, engellemeler, teklifler, randevular, komisyonlar, silme kayıtları ve kimlik özetleri, gönderim işleri, posta imleçleri, varsayılan/kullanıcı komisyon oranları ve değişmez yolculuk atfı: 12 yeni alan tablosu, toplam 48. FORCE RLS, bileşik alan anahtarları ve yinelenebilir up/down. |
| `0009_studio` | Growth Studio tenant persistence: 14 tables, total 62; durable claims, replay receipts, learning, spend reservations and reversible owner/manager grant backfill. Includes hypothesis cadence/prior and nullable unit price. |
| `0010_m4_billing` | Payment evidence, permanent entitlement history, stable workspace reference and a platform-only backfill manifest; 66 tables. Schema rollback refuses live rows. |
| `0011_m4_activation_codes` | Workspace-locked keyed activation challenges, attempt cap and replay history; 67 tables. No plaintext or recipient binding. |
| `0012_m4_grandfathered_backfill` | Separate reversible data migration: activated grandfathered grants for existing active workspaces; unchanged, unreferenced migration-owned rows alone can be removed. |
| `0013_probe_reason` | `probe_runs.reason` (the failure line, at most 300 characters) and `unknown` as a legal `error_kind`; down restores the old check only while no `unknown` run is stored. No new table. |
| `0014_social_providers` | `oauth_pending.provider` and `oauth_pending.app` accept `tiktok` and `linkedin`, for their OAuth flows. No new table; `inbound_events` is untouched. |
| `0015_voice_calls` | Voice V0: `call_sessions`, `call_turns`, `call_commands`, `call_duty` (forced RLS, composite keys; 71 tables), `workspace_policies.calls`, `calls.work` for the system owner/manager/rep and `calls.manage` for owner/manager, and the retry columns of `event_consumption` (`attempts`, `retry_at`). Down refuses while a call is not ended. |
| `0016_voice_bridge` | Voice V1: `call_bridge_events` (each event a voice bridge reported, by its `(bridge_call_id, bridge_seq)`; forced RLS; 72 tables), `call_commands.seq` (the queue order commands are handed out in), and `calls.bridge` for the system owner/manager, who issue the bridge's key. No event words or numbers are kept. |
| `0017_device_bridge` | Device bridge D1: `device_commands` (the commands queued for a phone, handed out in `seq` order and answered on their own row), `device_files` (the files the bridges upload, which a result names by id, with the end of their seven-day retention; both forced RLS; 74 tables), and `devices.work` and `devices.bridge` for the system owner/manager; the last is the bridge key's permission, held by them so that they can issue it. `rep` holds none. |
| `0018_tiktok_webhooks` | `inbound_events.provider` accepts `tiktok`, for the events TikTok's webhooks deliver to `/hooks/tiktok`. No new table. Down refuses once a TikTok event is stored (events are never deleted). |
| `0019_inbox_public` | Comments: `public_subjects`, `public_items` and `public_cursors` (FORCE RLS), the outbox's `held` state, and erasure of a public item's author and text. Its checks also took the values of the marketplace module, which `0043` takes out again. Down refuses while rows need the wider checks. |
| `0020_prospects` | Aday havuzu (leads L1): `research_tasks`, `prospects`, `prospect_keys`, `prospect_scores`, `prospect_blocklist` (forced RLS; 82 tables), `workspace_policies.leads_policy`, and `prospects.work` and `prospects.manage` for the system owner/manager; `rep` holds neither. Down refuses while the blocklist holds a do-not-contact or erased entry, and drops `leads_policy` only while every row is `{}`. (`0018` and `0019` are the TikTok webhooks' and the inbox comments/marketplace branches'.) |
| `0021_studio_materials` | The Growth Studio materials library (spec `2026-11-03-studio-materials-design.md`): `studio_olays`, `studio_materials` (one per Studio file; origin, file and generator fixed by a trigger; redacted, never deleted), `studio_piece_materials` (what each piece revision shows; insert only), `studio_calendar_entries`, `studio_shoot_requests` (the çekim listesi), `studio_material_policy`, `studio_material_releases`; forced RLS; 89 tables. An erased material never changes again (trigger). Down refuses while olays, materials, requests, calendar rows, a policy or a caption release are stored. |
| `0022_studio_posts` | Olay-driven publishing (spec `2026-11-03-studio-materials-design.md` §14.2): `studio_package_requests` (the work items the olay, calendar and floor triggers write for agents; one per key; open, answered or expired), `studio_posts` (a slot's planned post: format, channel, publish time, prep start and grace, its olay and package request; nothing changes but its record and its retirement, recorded once, by a trigger; never deleted), `studio_posting_policy` (one row per workspace: the posting policy and its time zone, default `Europe/Istanbul`); forced RLS; 92 tables. `studio_slots` is unchanged: a slot keeps its state, its post the retirement reason. Down refuses while a planned post or a package request is stored. |
| `0023_oauth_flow` | `oauth_pending.flow`: the variant of the app's sign-in a started OAuth flow runs (`null` for the app's own; `whatsapp_business_app` for Meta's WhatsApp Embedded Signup of a number already in the WhatsApp Business app), kept to its completion. No new table. Down deletes the pending flows that run a variant, then drops the column. `0020` belongs to a parallel branch. |
| `0024_whatsapp_erasure` | Erasure finds a person in the events of a number onboarded beside the WhatsApp Business app: `inbox_event_person` also matches a history message's `thread` and `from`/`to`, a phone-app echo's `to` and an app contact's `phone_number`; `inbox_mask_personal` also masks `thread`, `phone_number`, `full_name`, `first_name` (the Rust mask holds the same keys). No new table. Down puts back 0008's functions, and is refused once such events are stored. |
| `0025_inbox_public_erasure` | Puts the erasure additions of `0019` and `0024` in one definition (each replaced 0008's functions on its own branch, so the later one dropped the other's: version order runs 0024 last, production ran 0019 last): the mask and the event matching cover public items and the WhatsApp Business app alike. No new table. Down puts back 0024's functions, and is refused once a comment or a question is stored. |
| `0026_outreach` | E-posta kampanyaları (leads L4): `outreach_templates`, `outreach_campaigns`, `outreach_enrollments` (bir kişinin aynı anda en fazla bir etkin kaydı), `outreach_sends` (forced RLS; 96 tables), and `outreach.work` and `outreach.manage` for the system owner/manager; `rep` holds neither. Nothing here sends: the platform switch `JEETA_OUTREACH_ENABLED` (off by default) is checked at launch, dispatch and claim. Down refuses nothing (an unsubscribe is the inbox's suppression). |
| `0027_distribution` | Dağıtım (leads L3): `people.recipient_kind` (`unknown` by default), `rep_profiles`, `distribution_rules`, `journey_assignments` (one live decision per journey; append-only but `acted_at`/`superseded_at`, each once; goes with its journey) (forced RLS; 99 tables). Down drops the three tables, and `recipient_kind` only while every person reads `unknown`. |
| `0028_mail_files` | E-posta ekleri (leads L6): `mail_files`, one row per attachment kept or skipped (inbound `stored`/`skipped`, outbound `staged`/`attached`, `deleted` once its bytes went; the bytes live in the file store as `application/octet-stream`, never here) (forced RLS; 100 tables). Down drops the table (the files left in the store go with the store's daily sweep of files no record keeps), and is refused while an outbox entry waiting to be sent names mail files. |

| `0029_material_intelligence` | Material analysis records and agent claims in `studio_material_intelligence`, with tenant isolation and FORCE RLS (101 tables). |
| `0030_material_productions` | Revisioned image-production tasks and source provenance in `studio_material_productions`, with tenant isolation and FORCE RLS (102 tables). |
| `0031_production_projects` | Tenant-scoped production projects with revisioned JSON records and FORCE RLS (103 tables). Adds the `project` package-request trigger used by the existing post scheduler. Down inspects all tenants and refuses while any project or project-trigger request remains. |
| `0032_workspace_modules` | Tenant-scoped, revisioned declarative module registry in `workspace_modules` with FORCE RLS (104 tables). Existing workspaces retain their installed sections; new workspaces start with Inbox and Strategy. Down refuses while a registry contains configuration beyond the migration seed. |
| `0033_drop_commissions` | Komisyonlar üründen çıkarıldı (2026-11-10): `0008`'in üç komisyon tablosu (`commissions`, `commission_default`, `commission_user_rates`) düşer (101 tablo). Down tabloları `0008`'deki tanımıyla boş olarak yeniden kurar; silinen satırlar geri gelmez. |
| `0034_split_growth_studio` | Büyüme stüdyosu dört modüle ayrıldı (2026-11-10): kayıtlı modül kayıtlarındaki `growth-studio` girdisi, kurulu olup olmadığı ve ayarlarıyla birlikte `content`, `social`, `ads`, `materials` girdilerine dönüşür; gelen kutusu zorunlu modül olmaktan çıktığı için `legacy` olmayan ya da hiç kaydı olmayan çalışma alanları onu kurulu bir girdi olarak korur. Tablo eklemez (101 tablo). Down dört girdiyi tek `growth-studio` girdisine geri toplar, up'ın eklediği varsayılan gelen kutusu girdisini ve boş kalan kayıtları kaldırır; çalışma alanının sonradan kaydettiği girdilere dokunmaz. |
| `0035_module_permissions` | `studio.work` ve `studio.manage` modül başına ayrıldı: rollerde ve API anahtarı kapsamlarında `studio.work` yerine `content.work`, `social.work`, `ads.work`, `materials.work`; `studio.manage` yerine `content.manage`, `social.manage`, `ads.manage`. Down yalnızca tam kümeyi eski izne geri toplar; eksik bir küme genişletilmez, kaldırılır. |
| `0036_production_areas` | Üretim alanı ne zaman başladığını ve geçerli paketinin ne zaman teslim edildiğini bilir (2026-11-10, İçerik oluşturma): `studio_production_projects` tablosuna `start_at` (boş olamaz) ve `done_at` sütunları, ikisini alan belgesine bağlayan iki CHECK, üretim hattının iki listesi için `production_areas_open` dizini ve belgedeki zamanı okuyan `production_area_time(jsonb)` işlevi. Eski alanlar oluşturuldukları anda başlar, paketsizdir. `studio_material_policy.ai_standalone` (varsayılan açık): ajanın ürettiği görsel tek başına içerik olabilir mi. Geri alma, bir alanda paket, talep (claim), "Olmamış" notu ya da tutulan teslim varken ve bir çalışma alanı ayarı kapatmışken reddeder; böyle bir kayıt yoksa sütunları, dizini ve işlevi kaldırır. |
| `0037_social_accounts` | Sosyal medya yönetimi (2026-11-10): `social_account_days` (bağlı her sosyal hesabın platformunun o gün söylediği sayılar; hesap ve gün başına tek satır, günün ilk başarılı okuması kalır; hesap aynı çalışma alanınındır, bileşik yabancı anahtar; zorunlu RLS; 102 tablo). `studio_posting_policy` tablosuna `paused_capability_ids` (kişinin paylaşımını duraklattığı hesaplar), `revision` (ayarların değişim sayacı) ve `provider_scheduling` (paylaşım platformun kendi zamanlayıcısına bırakılsın mı; varsayılan kapalı) sütunları. Geri alma, bir hesap duraklatılmışken ya da bir çalışma alanı platform zamanlayıcısını açmışken reddeder; yoksa üç sütunu ve tabloyu kaldırır (anlık görüntüler gözlemdir, platformdan yeniden okunur). |
| `0038_lane_approval_to_connections` | Şeridin kendi "insan onayı ister" ayarı kalktı (2026-11-10, S18/B35): ayarı açık olan çalışma alanında o şeridin bugünkü bağlantılarının hepsi kendi `policy.requires_human_approval` işaretini alır (organik şerit: sosyal hesaplar; ücretli şerit: reklam hesabı), böylece dün insan bekleyen paylaşım bugün de bekler; ayar şerit kayıtlarından silinir. Göçten sonra yapılan bağlantı her bağlantı gibi işaretsiz başlar. `studio_control.lane_approval_moved` yalnızca geri alma içindir (hangi şeridin ayarı açıktı, göç hangi bağlantıları işaretledi); uygulama okumaz. Geri alma, kayıttaki şeritlerin ayarını geri açar, göçün işaretlediği bağlantıların işaretini kaldırır (kişinin kendi koyduğu işarete dokunmaz), her şerit kaydına alanı geri yazar ve sütunu kaldırır. Tablo eklemez. |
| `0039_general_ad_budget` | Bütçe (2026-11-10, B37): `budget_items.general` (çalışma alanının genel reklam bütçesi; yalnızca para birimli, dönemi `total` olmayan bir `ad_budget` kalemi, çalışma alanı başına en çok bir canlı kalem: `budget_items_general_rule` CHECK ve `budget_items_one_general` kısmi tekil dizini). Sütun geldiği anda tam bir uygun canlı kalemi olan çalışma alanında o kalem işaretlenir; hiç yoksa ya da birden çoksa kişi Bütçe'de seçer. `budget_spend_entries.module` (`ads`, `inbox`, `outreach`, `calls`, `social`; elle girilen harcamada boş) ve `campaign_id`. Geri alma işareti, kuralı, dizini ve iki sütunu kaldırır; kalemler ve harcama kayıtları kalır. Tablo eklemez. |
| `0040_ads_campaigns` | Reklam yönetimi (2026-11-10, §8): `ads_campaigns` (kampanya başına tek belge: hedef, bütçe, plan, sağlayıcıda kurulanlar, ajanın hamleleri, günlük sonuçlar; `start_at` açık kampanyaları, `closed_at` bitenleri sıralar; zorunlu RLS; 103 tablo). Geri alma, saklı bir kampanya varken reddeder (kampanya paranın kaydıdır ve sağlayıcıda çalışıyor olabilir); yoksa tabloyu kaldırır. |
| `0041_google_provider` | Google Ads hesapları OAuth ile bağlanır (tasarım `2026-11-11-reklam-platformlari-design.md`): `oauth_pending`'in `provider` ve `app` denetimleri `google`'ı da kabul eder. Başka hiçbir tablo değişmez. Geri alma, bekleyen bir Google akışı varken denetimleri genişletilmiş bırakır (akışlar 30 dakikada biter; sonra yeniden çalıştırılır) ve hiçbir satıra dokunmaz |
| `0042_tiktok_ads_app` | TikTok reklam hesapları, TikTok'un paylaşım uygulamasından ayrı bir uygulamayla (TikTok for Business) bağlanır: `oauth_pending`'in `app` denetimi `tiktok_ads`'i de kabul eder. Geri alma, bekleyen böyle bir akış varken denetimi daraltmaz (hiçbir satıra dokunmaz); bağlı `tiktok_ads` yeteneklerine dokunulmaz |
| `0043_remove_marketplace` | Pazaryeri modülü üründen çıkarıldı (2026-11-12): `0019`'un pazaryerleri için tanıdığı değerler dört CHECK'ten çıkar (`inbound_events.provider` artık `trendyol` ve `hepsiburada` almaz; `public_items.kind` yalnız `comment`; `public_items.moderation` `reported` almaz; `public_subjects.kind` yalnız `post`) ve `inbox_event_person` iki alıcı ad alanını bırakır (`inbox_mask_personal` `0025`'teki gibi kalır). Yorumların tabloları, dizinleri, politikaları, yanıt durumları ve `held` durumu değişmez; hiçbir satır silinmez, tablo sayısı aynıdır (103). Bu değerlerden birini ya da sunucunun artık okuyamayacağı bir değeri (`trendyol`/`hepsiburada` türünde bir kabiliyet, alıcı ad alanında bir kimlik, soru kanalında bir ilk temas, izin, engel ya da teklif) taşıyan bir satır varken göç hiçbir şeyi değiştirmeden reddeder. Geri alma dört CHECK'i ve işlevi `0042`'deki haline getirir; hiçbir satıra dokunmaz |
| `0046_knowledge_base` | Bilgi bankası (tasarım `2026-11-19-paylasimlar-ve-bilgi-bankasi-design.md` §4.2, §7.1): `knowledge_settings` (çalışma alanı başına tek satır: bilgi bankasının revizyonları, yasaklar, hedefler, reklam bütçesi sınırı `ad_cap`, ücretli mesaj sınırı `message_cap`, paylaşım onayı anahtarı ve hesap listesi, çerçevenin en son hangi revizyondan türetildiği), `knowledge_cards` (anahtar başına tek tohum kartı), `knowledge_revisions` (her kart, kural ve hedef değişikliğinin olduğu hâli; yalnız eklenir, tetikleyici değişikliği ve silmeyi reddeder), `knowledge_notes` ("Ajanlara bir şey anlat") ve `knowledge_proposals` ("Ajanın önerileri"; tür, kart ve metin başına tek bekleyen öneri); zorunlu RLS; 109 tablo. Mevcut hiçbir satırı okumaz ya da değiştirmez (tohumlama uygulamanındır). Geri alma, beş tabloyu ve tetikleyici işlevini düşürür; planlanmış paylaşımı olmadan iptal edilmiş bir sürüm (`VersionCancel.slot_id` yok) varken reddeder (denetim `app.platform` ile bakar). Sahibin bilgisini sildiği için yalnızca tohumlamayı getiren sürüm dağıtılmadan önce, bu sürümü geri almak için kullanılır; sonraki bir ikili geri dönüşün adımı değildir (önce beş tablo dökülür). Daha eski bir ikiliye dönmeden önce `scripts/rollback/strip_new_wake_reasons.sql` `agent_wakes` satırlarından şema 45'ten yeni uyandırma nedenlerini çıkarır; PR 2'nin ikilisinden PR 1'inkine dönmeden önce `scripts/rollback/write_back_post_approval.sql` Kurallar'daki paylaşım onayını (anahtar ve hesap listesi) sosyal hesapların kayıtlı `requires_human_approval` bayraklarına geri yazar (tasarım §7.6) |
| `0052_knowledge_proposal_card_key` | Marka taraması (`docs/operations/brand-scan.md`): `knowledge_proposals.card_key` (bir `card_new` önerisinin yaptığı tohumlanmamış iyi bilinen kart, bugün `visual_style`; denetim `knowledge_proposals_card_key_rule` yalnız `card_new` ve geçerli bir anahtar kabul eder). Sahip öneriyi eklediğinde kart bu anahtarla açılır. Tablo eklemez. Geri alma, anahtar taşıyan bekleyen önerileri `superseded` kapatır, sonra denetimi ve sütunu düşürür |
| `0053_studio_brand` | Composed posts (`studio.post_render`): `studio_brand`, one row per workspace holding its brand tokens (colours, the two bundled fonts, brand name, logo material) as validated JSON with a `revision`; forced RLS; 114 tables. No row means the neutral defaults. Down drops the table: composed posts go back to the defaults, composed materials keep their files and `composition`. |
| `0054_composed_material_analysis` | A composed material (`studio.post_render`, `data ? 'composition'`) is created analysed; this marks the analysis of every live composed material complete (its fields kept as its own, any lease ended), so it no longer shows as agents' analysis work. Uploads are untouched; no table. Down changes nothing. |
| `0055_message_media` | Chat files (`usecases::inbox::media`): `message_media`, one row per image or document a chat message carries (a customer's WhatsApp file `pending` with the provider's media id when its message is consumed, `stored` once the `inbox_media` job fetched and checked it, `failed` with why, `deleted` once its bytes went by retention or erasure; the bytes live in the file store, never here); forced RLS; 115 tables. Additive. Down drops the table (the files left in the store go with the store's daily sweep), and is refused while an outbox entry waiting to be sent carries an image (`intent.media`). |
| `0057_prospect_purpose` | A prospect's purpose (owner request 2026-11-27): `prospects.icp_key`, the ICP entry (the "sales door") the business was sought for, with its check `prospects_icp_key_check` (`[a-z0-9_]{2,32}`). Backfills only what is certain: a prospect recorded for a standing research task takes that task's entry; one of an ad-hoc task or of none keeps none. Neither revision nor `updated_at` moves. Down drops the column and its check. No new table. |
| `0058_content_studio` | The content studio's store (design `2026-11-29-icerik-studyosu-design.md` §13.1): `studio_edits` (one edit document per production area, stored whole with its revision, kind and base number mirrored in columns), `studio_edit_log` (one row per revision: actor, commands, base number, per-render fingerprints, merged length; append-only by trigger), `studio_runs` (one row per piece of work at a node: tool, declared model and cost, inputs, outputs; a finished run fixed by trigger), `studio_models` (the generation models an API key declared, never deleted) and `studio_model_settings` (the workspace's default model per job kind); forced RLS; 121 tables. No credential has a column. Additive, and no release reads or writes them yet. Down drops the five tables and their two trigger functions, and is refused while an edit document holds a person's override or a run records a person's own work. |
| `0061_chat_files_every_channel` | Chat files on every Meta chat channel (`usecases::inbox::media`): `message_media` takes the kinds `audio` and `video` (a sticker or a GIF is an `image`), a `locator` (`media_id`: WhatsApp's media id, as before; `event`: the address the message's stored inbound event names, Instagram's and Messenger's `attachments[].payload.url`, read by the `inbox_media` job and never copied onto the row, so erasure's mask of the event removes it), and outbound rows from the `provider` (the echo of a file the business sent from its phone); checks `message_media_kind_check`, `message_media_locator_check`, `message_media_source_rule`, `message_media_locator_rule` and `message_media_pending_rule` (pending needs a media id or the event locator). Every existing row keeps the rules; 121 tables. Down deletes the rows the release before cannot read (audio, video, event-located and echoed files; their bytes go with the store's daily sweep, their messages keep their text markers), then restores 0055's checks (`docs/operations/deployment.md`). |
| `0062_chat_content_every_kind` | Every kind of chat content (`usecases::inbox::consumer`): a message its sender deleted after it was sent (an Instagram or Messenger customer who unsent it, the business deleting it from the WhatsApp Business app) keeps nothing. `message_media` takes the reason `unsent` (`message_media_reason_check`, `message_media_reason_rule`: a `deleted` row's); `inbound_events_guard` (0008's, one path added) lets exactly the event the transaction's setting `jeeta.unsent_event_id` names be masked as an erasure masks one (`inbox_mask_personal`) and marked `unsent: true`, its raw body removed (`InboundEventRepo::mask_unsent`); `inbox_mask_personal` (0060's) also masks a WhatsApp form's answers (`response_json`) and an order's items (`product_items`). No row changes; 121 tables. Down deletes the `unsent` rows (their bytes already went; their messages keep the body `[deleted]`), restores 0055's reasons, 0008's guard and 0060's mask; events masked `unsent` stay masked (`docs/operations/deployment.md`). |
| `0063_email_files_by_their_bytes` | Email files by their bytes (`usecases::inbox::attachments`): `mail_files.mime`, the type an inbound email file's bytes were found to be when it is an image, an audio or a video the chat files are checked as (`media::shown_type`; `mail_files_mime_check`: one of those fourteen types, on an inbound row that is not `skipped`, else null). Such a file is kept in the store with that type and listed as `image`, `audio` or `video`, shown or played inline; every other file keeps `mime` null, `application/octet-stream`, a download only. No row changes (files kept before stay downloads: the store never retypes a file under its id); 121 tables. Down drops the column; the release before lists every email file as a download, and its download address serves any stored file as bytes (`docs/operations/deployment.md`). |
| `0064_mcp_oauth` | The MCP endpoint's OAuth 2.1 authorization server (`usecases::mcp_oauth`), so a Claude connector can sign in without a static key: `mcp_oauth_requests` (platform-wide, no `workspace_id`: the authorization requests waiting for a person's consent, found by the hash of their handle, deleted once expired), and per workspace with forced row-level security `mcp_oauth_grants` (one person's approval of one client, backed by an `api_keys` row of its own through which the connection acts as an API key's agent; `revoke_reason` `revoked`, `code_reuse` or `refresh_reuse`), `mcp_oauth_codes` (single use, a minute) and `mcp_oauth_tokens` (`access` an hour, `refresh` thirty days and rotating; `rotated_at` and `grace_uses` let a just-rotated refresh token be honoured again for 60 s, at most 3 times; `parent_id` names the refresh token a token was issued from, and rotating one retires its live siblings as superseded, so only one branch of a grant's refresh chain stays usable). Handles, consent tokens, codes and tokens are stored as SHA-256 hashes only. Rows are bounded where they are made: a decided request is deleted, revoking a grant deletes its codes and tokens, issuing tokens keeps at most 10 live access, 5 live and 10 retired refresh tokens per grant, and an approval deletes the workspace's codes expired a day and grants never redeemed (`redeemed_at` null) a day after approval. No row changes; 125 tables. Down revokes the API key rows behind the grants and drops the four tables; every connector approved since stops working (`docs/operations/deployment.md`). |
| `0065_inbox_latest_first` | The inbox by platform, newest first (`usecases::inbox::platforms`, `ConversationOrder::Latest`): `conversations_latest_first` and `conversations_kind_latest_first` hold a conversation's latest inbound message time, else its latest outbound one, else its creation (`Conversation::activity_at`), newest first with the id, across the workspace and per capability kind; `messages_conversation_latest` finds a conversation's latest message in one step for the list's preview (`MessageRepo::latest_for`). Indexes only: no row changes; 125 tables. Down drops the three indexes; the release before reads the same rows without them (`docs/operations/deployment.md`). |
| `0066_tiktok_direct_messages` | TikTok direct messages (`usecases::inbox::tiktok`, `jt_tiktok::messaging`): `oauth_pending.app` accepts `tiktok_dm`, a sign-in of the platform's TikTok Business Messaging app; `inbox_mask_personal` also masks a TikTok direct message's conversation id (`tiktok_conversation`); `inbox_event_person` finds a person in a `tiktok_dm` capability's events by `sender.id`/`recipient.id` in the `tiktok_dm` identity namespace, scoped to the account. Schema only: no row changes; 125 tables. Down refuses while a `tiktok_dm` identity is stored (the release before cannot read one; `docs/operations/deployment.md` gives the data step first) and keeps the widened constraint while such a flow is pending. |
| `0067_designs` | The design module (`usecases::design`): `designs` (one part, named by its key in its workspace, with what the list shows of its latest version: status `ready`, `open_items` or `sent`, how many items are open, its picture), `design_versions` (a version's record: measurements, dimension checks, the workshop check, assumptions, what checks it again; and the items that keep it from the workshop, as the server derived them), `design_files` (a version's STEP and GLB models, picture, drawing, flat pattern and sources; the bytes are in the file store under the row's id), `design_work_orders` (one per version sent; a version is sent at most once) (forced RLS; 129 tables), and `design.work` on the owner and manager system roles. Down drops the four tables with what they hold and takes the key off the system roles only (a custom role and an API key keep what their workspace gave them; `docs/operations/deployment.md` says what going back loses). |
| `0068_password_resets` | Self-service password recovery (`usecases::auth::request_password_reset`, `reset_password`): `password_resets` (platform-wide, no `workspace_id`, like `users` and `sessions`: one row per reset link mailed, found by the hex SHA-256 of its token; `expires_at` thirty minutes after `created_at`; `used_at` set when the link sets a new password, together with every other open link of the user) (130 tables). Down drops the table: links already mailed stop working. |

`0008` geri alınırken mevcut `mail` olayları korunur: hiç mail satırı yoksa sağlayıcı CHECK'i
`meta/netgsm/x` değerlerine döner; mail satırı varsa genişletilmiş CHECK kalır. Bu koşullu geri
alma istisnası uygulama verisini silmez ve tekrar çalıştırılabilir.

Silme altyapısında `jeeta.erasure = 'on'` ve `jeeta.erasure_person_id` yalnız işlem içinde
`SET LOCAL` ile ayarlanır; hedefin aynı alandaki `erasure_log` kaydı da gerekir. Yolculuk olaylarının
kişisel metni temizlenebilir, olay kimlikleri, geçişler ve tutarlar korunur. Gelen olayların
`payload.person_id`, prob kayıtlarının `facts.person_id` bağı kullanılır; silme izni başka kişinin
satırını açmaz. `ledger_entries` ve `journey_attribution` bu istisnaya dahil değildir; atıf hiçbir
şekilde değiştirilemez veya silinemez. Tam silme akışı aşağıdaki kişi silme bölümünde açıklanır; bu göç korumaları ve kalıcı veri
sözleşmesini sağlar.


**Geliştirme veritabanını yeniden açın.** `0002`, `0003` ve `0004` M1a sırasında, yayımlanmadan önce
değiştirildi (en son: `0003`'e `capabilities.declared_by_connection` sütunu ve grup adlarının büyük/küçük
harf ayırmayan benzersiz dizini eklendi, `0004`'ün yoklama dizini yalnız `work.checkin` satırlarını
tutar oldu); `0005` de M1b sırasında yayımlanmadan önce yerinde değiştirildi (en son: `oauth_pending.app`
sütunu ve `inbound_events_history_idx` dizini eklendi; ondan önce `probe_runs` tetikleyicisi 30 günden eski
kayıtların silinmesine izin verir oldu ve `budget_items.retired_at` sütunu eklendi). Bu göçlerin eski
bir hâlini uygulamış bir veritabanında `jeeta serve` sağlama toplamı (checksum) uyuşmazlığıyla durur
(`migration 3 was previously applied but has been modified`). Bu yalnız yayından önceki yerel
geliştirme veritabanları içindir: değişmiş bir göç, eski hâlini uygulamış dağıtılmış bir veritabanına asla
uygulanmaz. Yerel veritabanını yönetici olarak silip yeniden açın, `jeeta serve` göçleri baştan uygular:

```sh
psql postgres://postgres@localhost:5432/postgres \
  -c 'drop database if exists jeeta with (force)' -c 'create database jeeta owner jeeta'
```

Yayımlanmış bir göç bundan sonra değişmez; her değişiklik yeni bir göçtür: geri alınabilir bir
`NNNN_ad.up.sql` / `NNNN_ad.down.sql` çifti (`down` yalnız `up`'ın eklediğini kaldırır ve yeniden
çalıştırılabilir).

## Yapılandırma

Bütün değişkenler `.env.example` içinde yer tutucularla listelidir. İsteğe bağlı bir değişkenin boş
bırakılması tanımsız sayılır. Her hata ilgili değişkeni adıyla söyler; sırların değeri hiçbir hatada ve
hiçbir günlük satırında görünmez.

| Değişken | Varsayılan | Anlamı |
|---|---|---|
| `JEETA_PRICE_MINOR` | — (zorunlu) | Tek seferlik fiyat, pozitif tamsayı küçük para birimi |
| `JEETA_PRICE_CURRENCY` | — (zorunlu) | Üç büyük ASCII harfi |
| `JEETA_BANK_INSTRUCTIONS` | — (zorunlu) | Salt okunur havale açıklaması, boş olamaz, en çok 4096 bayt |
| `JEETA_DATABASE_URL` | — (zorunlu) | Uygulamanın PostgreSQL adresi, `postgres://kullanıcı:parola@sunucu:port/veritabanı` |
| `JEETA_SECRET_KEY` | — (zorunlu) | Tam 64 onaltılık karakter (32 bayt): `openssl rand -hex 32`. Açılışta doğrulanır. Sır kutusunun (`jt_seal`) ana anahtarıdır: bağlayıcı sırları, her çalışma alanı için bundan türetilen ayrı bir anahtarla mühürlenir (bkz. [Sırların mühürlenmesi](#sırların-mühürlenmesi)). Değiştirilirse önceden mühürlenmiş sırlar açılamaz |
| `JEETA_BIND` | `127.0.0.1:8080` | Dinlenen `ip:port` |
| `JEETA_PANEL_DIR` | — | Derlenmiş panelin dizini; göreli bir yol **çalışılan dizine** göredir: `rust/` içinden (`make dev`) `panel/dist`, depo kökünden `rust/panel/dist`. Yoksa yalnızca API ve MCP sunulur. `index.html` bulunmazsa açılış günlüğü bunu söyler |
| `JEETA_COOKIE_SECURE` | `true` | Oturum çerezlerinde `Secure`. Yalnızca düz `http://localhost` için `false` |
| `JEETA_ALLOWED_HOSTS` | — | MCP uç noktasının `Host` başlığında kabul ettiği genel adlar, virgülle: `jeeta.example.com,jeeta.example.com:8443`. Döngü (loopback) adları her zaman kabul edilir. `JEETA_BIND` döngü adresi değilse zorunludur |
| `JEETA_OAUTH_CLIENT_HOSTS` | — | İsteğe bağlı kısıtlama: MCP uç noktasının OAuth istemcilerinin kimlik belgelerini (Client ID Metadata Document) sunabilecek genel alan adları, virgülle (port, yol, IP yok). Boşken (varsayılan) belgesi genel bir alan adında `https` adreste duran her MCP istemcisi (Claude, Codex, Cursor…) bağlanabilir; doluysa yalnız bu adlardaki belgeler kabul edilir ve yalnız bu adlara gidilir. OAuth, `JEETA_PUBLIC_BASE_URL` doluyken açıktır (bkz. [Claude bağlayıcısı](#claude-bağlayıcısı-oauth)) |
| `JEETA_OAUTH_CLIENT_IDS` | — | İsteğe bağlı, daha dar kısıtlama: OAuth istemcilerinin tam `client_id` adresleri, virgülle (`https`, kullanıcı bilgisi, port, sorgu, parça yok). Doluysa yalnız bunlar istemcidir, başka hiçbir adres çekilmez ve `JEETA_OAUTH_CLIENT_HOSTS` kullanılmaz (ör. `https://claude.ai/oauth/mcp-oauth-client-metadata`) |
| `JEETA_PLATFORM_BOOTSTRAP_EMAIL` | — | İlk platform operatörünün e-postası; parolayla birlikte verilir |
| `JEETA_PLATFORM_BOOTSTRAP_PASSWORD` | — | İlk platform operatörünün parolası (en az 12 karakter); e-postayla birlikte verilir |
| `JEETA_STDIO_API_KEY` | — | `jeeta mcp-stdio` kipinin kullandığı API anahtarı (`jt_live_…`) |
| `JEETA_LOG` | `info,rmcp=warn` | `tracing` süzgeci, ör. `info,rmcp=warn,jeeta=debug`. Kendi süzgecinizde `rmcp=warn`'u koruyun: rmcp her yeni MCP oturum kimliğini (`Mcp-Session-Id`) `info` düzeyinde yazar |
| `JEETA_LOG_FORMAT` | `compact` | `compact` ya da `json`. Günlükler stderr'e yazılır |
| `JEETA_ALLOW_SUPERUSER` | `false` | `true` ise veritabanı rolü süper kullanıcı ya da `BYPASSRLS` olsa da açılır ve bir `WARN` satırı yazar (çalışma alanı yalıtımı uygulanmaz). **Yalnızca yerel geliştirme için**; üretimde asla |
| `JEETA_JOBS_ENABLED` | `true` | `false` ise `jeeta serve` zamanlanmış işleri (jeton yenileme, yoklamalar, NetGSM yoklamaları, temizlik) hiç başlatmaz ve açılışta bunu günlüğe yazar. Aynı veritabanında birden çok örnek varsa işleri yalnız birinde açık bırakın (bkz. [Zamanlanmış işler](#zamanlanmış-işler)) |
| `JEETA_ALLOW_TEST_LOOPBACK` | kapalı | `1` (ya da `true`) ise `jt_outbound`'un `test-loopback` özelliğiyle derlenmiş bir ikili de açılır ve bir `WARN` satırı yazar; kapalıyken böyle bir ikili açılışı reddeder (bkz. [Üretim notları](#üretim-notları)). **Yalnızca yerel test için**; üretimde asla |
| `JEETA_META_APP_ID` | — | Platformun Meta uygulamasının kimliği (Facebook Login, Graph API, Meta webhook'ları); sırla birlikte verilir |
| `JEETA_META_APP_SECRET` | — | Meta uygulamasının sırrı; kimlikle birlikte verilir |
| `JEETA_META_VERIFY_TOKEN` | — | Meta'nın webhook adresini doğrularken geri yolladığı anahtar; Meta uygulamasıyla **zorunlu**. Kendiniz üretin (`openssl rand -hex 32`) ve Meta panelinde de girin |
| `JEETA_META_LOGIN_CONFIG_ID` | — | İsteğe bağlı: Facebook Login for Business yapılandırma kimliği (boşsa izinler tek tek istenir) |
| `JEETA_META_WHATSAPP_CONFIG_ID` | — | İsteğe bağlı: WhatsApp gömülü kayıt yapılandırma kimliği |
| `JEETA_META_INSTAGRAM_CONFIG_ID` | — | İsteğe bağlı: Instagram Unified Login yapılandırma kimliği. Doluysa Instagram Login ile bağlanacak hesaplar bunun yerine Meta uygulaması altında bu yapılandırmayla bağlanır; boşsa hiçbir şey değişmez (`docs/operations/instagram.md` §6) |
| `JEETA_META_GRAPH_VERSION` | `v19.0` | Graph API sürümü, `v` ve iki sayı (ör. `v21.0`); başka bir biçim açılışı durdurur. Reklam hesabına giden çağrılar (hesap, kampanya, reklam seti, reklam, kreatif, önizleme, ölçü, lead formu) yazıldıkları `v27.0`'dan eski bir sürümle gönderilmez: burada daha eski bir sürüm ya da hiçbir şey yazıyorsa onlar `v27.0` ile, daha yenisi yazıyorsa onunla gider (B54) |
| `JEETA_INSTAGRAM_APP_ID` | — | Platformun Instagram uygulamasının kimliği (Instagram Login); sırla birlikte verilir |
| `JEETA_INSTAGRAM_APP_SECRET` | — | Instagram uygulamasının sırrı; kimlikle birlikte verilir |
| `JEETA_META_COMMENT_SCOPES` | kapalı | `1`/`true`: Facebook Login akışları yorum izinlerini de ister. Yalnız Meta App Review bu izinleri onayladıktan sonra açılır; kapalıyken Meta'ya giden her istek bugünkü gibidir. Meta uygulaması olmadan verilemez |
| `JEETA_INSTAGRAM_COMMENT_SCOPES` | kapalı | `1`/`true`: Instagram Login akışları yorum izinlerini de ister. İzin Meta uygulamasında ekli olmalı; Standard Access yalnız uygulamada rolü olan hesaplara yeter. Canlıda açık (CI yazar). Instagram uygulaması olmadan verilemez |
| `JEETA_INSTAGRAM_MESSAGE_SCOPES` | kapalı | `1`/`true`: Instagram Login akışları mesaj iznini (`instagram_business_manage_messages`) de ister; Instagram Login ile bağlı bir hesabın mesajları (`instagram_dm`) Facebook sayfası olmadan Instagram Login ile bağlanır. Yalnız Meta panelinde Instagram ürünü bu izni sunduktan sonra açılır (Instagram, uygulamanın kurulu olmadığı bir izni isteyen girişi bütünüyle reddeder); kapalıyken Instagram'a giden her istek bugünkü gibidir. Instagram uygulaması olmadan verilemez |
| `JEETA_X_CLIENT_ID` | — | Platformun X uygulamasının (OAuth 2.0 gizli istemci) kimliği; sırla birlikte verilir |
| `JEETA_X_CLIENT_SECRET` | — | X uygulamasının istemci sırrı; kimlikle birlikte verilir |
| `JEETA_X_AD_SCOPES` | kapalı | `1`/`true`: X akışları reklam kapsamlarını da ister (`ads.read`, `ads.write`) ve `x_ads` (X reklam hesabı) bağlanabilir. Yalnız X uygulamaya Ads API erişimi verdikten sonra açılır; kapalıyken `x_ads` akışı `409` `details.reason = "provider_product_not_enabled"`. Açıldığında her X akışı bu kapsamları ister. X uygulaması olmadan verilemez |
| `JEETA_TIKTOK_CLIENT_KEY` | — | Platformun TikTok uygulamasının (Login Kit, Content Posting API) client key'i; sırla birlikte verilir |
| `JEETA_TIKTOK_CLIENT_SECRET` | — | TikTok uygulamasının client secret'ı; anahtarla birlikte verilir |
| `JEETA_TIKTOK_ADS_APP_ID` | — | Platformun TikTok for Business uygulamasının (Marketing API; reklam hesapları için) uygulama kimliği. Yukarıdaki TikTok uygulamasından ayrı bir uygulamadır, business-api.tiktok.com portalında açılır; sırla birlikte verilir |
| `JEETA_TIKTOK_ADS_SECRET` | — | TikTok for Business uygulamasının sırrı; kimlikle birlikte verilir |
| `JEETA_LINKEDIN_CLIENT_ID` | — | Platformun LinkedIn uygulamasının (Sign In with LinkedIn using OpenID Connect, Share on LinkedIn) istemci kimliği; sırla birlikte verilir |
| `JEETA_LINKEDIN_CLIENT_SECRET` | — | LinkedIn uygulamasının istemci sırrı; kimlikle birlikte verilir |
| `JEETA_LINKEDIN_ORG_SCOPES` | kapalı | `1`/`true`: LinkedIn akışları kurum kapsamlarını da ister (`r_organization_social`, `w_organization_social`, `rw_organization_admin`) ve `linkedin_page` bağlanabilir. Yalnız LinkedIn uygulamaya Community Management API'yi onayladıktan sonra açılır (onaysız kapsam isteyen yetkilendirmeyi LinkedIn tümden reddeder); kapalıyken `linkedin_page` akışı `409` `details.reason = "provider_product_not_enabled"`. LinkedIn uygulaması olmadan verilemez |
| `JEETA_LINKEDIN_AD_SCOPES` | kapalı | `1`/`true`: LinkedIn akışları reklam kapsamlarını da ister (`rw_ads`, `r_ads`, `r_ads_reporting`, `w_organization_social`, `r_organization_social`) ve `linkedin_ads` (LinkedIn reklam hesabı) bağlanabilir. Yalnız LinkedIn uygulamaya Advertising API'yi onayladıktan sonra açılır; kapalıyken `linkedin_ads` akışı `409` `details.reason = "provider_product_not_enabled"`. Açıldığında her LinkedIn akışı bu kapsamları ister: daha önce farklı kapsamla bağlanmış LinkedIn bağlantıları, aynı üye yeniden giriş yaptığında geçersiz kalır ve yeniden bağlanmalıdır. LinkedIn uygulaması olmadan verilemez |
| `JEETA_LINKEDIN_API_VERSION` | adaptörün sabit sürümü | REST çağrılarının `LinkedIn-Version` başlığı, `YYYYMM`. Sürüm emekliye ayrılınca hata satırı `426` ile sürümü adıyla söyler; LinkedIn uygulaması olmadan verilemez |
| `JEETA_GOOGLE_CLIENT_ID` | — | Platformun Google uygulamasının OAuth istemci kimliği: Google Ads API'si açık olan Google Cloud projesinin "Web application" istemcisi. Google Ads API erişimi projeye verilir (geliştirici belirteci gönderilmez); üretim hesaplarını çağırmak için projenin erişim düzeyi en az "Explorer" olmalıdır. Sırla birlikte verilir |
| `JEETA_GOOGLE_CLIENT_SECRET` | — | Google uygulamasının istemci sırrı; kimlikle birlikte verilir |
| `JEETA_OUTREACH_ENABLED` | kapalı | Soğuk e-posta (outreach) platform anahtarı: yalnız `1`/`true` açar, `0`/`false` ya da boş kapalı tutar, başka bir değer açılışı durdurur. Kapalıyken hiçbir kampanya başlatılmaz ya da sürdürülmez (`403` `details.reason = "outreach_disabled_on_platform"`), gönderici kimliği ayarlı olsa bile hiçbir kampanya e-postası gitmez ve hiçbir ticari gönderi işletme alıcısı dayanağına (B2B) dayanmaz: aday havuzundaki «Mesaj gönder» de (e-posta ve SMS) bu dayanağa dayandığı için rızası olmayan bir adaya gitmez (`403` `IZIN_YOK`). Yalnız abonelikten çıkma ve tıklama adresleri yayına alındıktan ve sahibin avukatı yanıtladıktan sonra açılır (bkz. tasarım D24) |
| `JEETA_SHOWCASE_REVIEWERS` | boş | Vitrine sunulan modül sürümlerini onaylayan ya da geri çeviren hesapların giriş e-postaları, virgülle ayrılır. Boşken kimse onaylayamaz; sunulan modüller bekler, başka işletmeler hiçbirini görmez |
| `JEETA_PAYTR_MERCHANT_ID`, `JEETA_PAYTR_MERCHANT_KEY`, `JEETA_PAYTR_MERCHANT_SALT` | boş | Vitrindeki ücretli modüllerin parasını toplayan PayTR mağazası; üçü birlikte verilir, `JEETA_PUBLIC_BASE_URL` ister. Boşken hiçbir modüle fiyat konamaz, ücretsiz ve teklifli modüller çalışır. PayTR panelindeki bildirim adresleri: ödeme `{genel adres}/hooks/paytr`, satıcıya aktarım `{genel adres}/hooks/paytr/transfer` |
| `JEETA_PAYTR_TEST` | kapalı | `1`/`true` iken ödemeler PayTR'nin deneme ödemesidir, para çekilmez |
| `JEETA_MODULES_KEY` | boş | Mağaza modüllerinin çalıştığı Cloudflare Worker'ının (`cloud/modules`) anahtarı; boşken bu modüller sunucudaki kapalı kutuda çalışır |
| `JEETA_TIKTOK_VIDEO_PULL` | kapalı | TikTok videoları platform anahtarı: yalnız `1`/`true` açar, `0`/`false` ya da boş kapalı tutar, başka bir değer açılışı durdurur. Kapalıyken TikTok videosu `FILE_UPLOAD` ile yüklenir; açıkken TikTok onu dosya deposunun imzalı adresinden kendisi çeker (`PULL_FROM_URL`, fotoğraflar gibi). Yalnız dosya deposunun genel alan adı TikTok geliştirici portalında (URL properties) doğrulandıktan sonra açılır; bkz. [`docs/operations/tiktok.md`](../docs/operations/tiktok.md) §7 |
| `JEETA_PUBLIC_BASE_URL` | — | Panelin dışarıdan ulaşılan genel adresi: `https://alan-adi` ya da `https://alan-adi:port`; yol, sorgu, parça ya da kullanıcı yok (yalnız yerel geliştirmede `http://localhost:port`). Herhangi bir sağlayıcı uygulaması yapılandırılmışsa **zorunlu**. OAuth yönlendirme adresleri ve webhook adresleri bundan kurulur; boşken akış başlamaz ve webhook adresi gösterilmez (`409`, `details.reason = "public_base_url_not_configured"`) |

**Sağlayıcı değişkenleri.** Her uygulama isteğe bağlıdır ama ancak bütün olarak yapılandırılır:
kimliği ve sırrı birlikte (Meta uygulaması ayrıca doğrulama anahtarıyla). Yarım bir uygulama (kimlik var,
sır yok ya da tersi; Meta uygulaması olmadan bir Meta ayarı) açılışı durdurur ve eksik değişkeni adıyla
söyler, hiçbir değeri yazmaz. `JEETA_PUBLIC_BASE_URL` ile `JEETA_ALLOWED_HOSTS` ayrı işlerdir: genel
adres sağlayıcılara verilen adresin kendisidir (yönlendirme ve webhook adresleri), izinli adlar ise MCP uç
noktasının kabul ettiği `Host` başlıklarıdır; aynı adı ikisine de yazmak gerekebilir. `jeeta serve` ve
`jeeta mcp-stdio` aynı yapılandırmayı okur.

Erişim günlüğü her istek için yalnızca yöntemi, rota şablonunu (`/api/team/{membership_id}`), durumu ve
süreyi yazar; ham yol ve sorgu dizesi hiç yazılmaz. Rotası olmayan istekler (panel sayfaları ve dosyaları,
`/invite/<jeton>` dahil) `route="-"`, operatör girişi `route="<redacted>"` olarak görünür.

## İlk platform operatörü

Platform operatörü çalışma alanlarını görür ve durumlarını değiştirir; kullanıcılardan ayrı bir tablodadır ve
yalnızca açılışta oluşturulur:

1. `.env` içine ikisini birden yazın: `JEETA_PLATFORM_BOOTSTRAP_EMAIL=op@example.com` ve
   `JEETA_PLATFORM_BOOTSTRAP_PASSWORD=<en az 12 karakter>`. Yalnızca biri doluysa açılış durur.
2. `make dev`. Günlük `platform operator created` der; operatör zaten varsa (hangi e-postayla olursa olsun)
   `platform operator already present` der ve hiçbir şey yazılmaz.
3. İlk açılıştan sonra parolayı `.env`'den silin (ikisini birden silin).
4. Konsol: `http://127.0.0.1:8080/platform/login`. API'den:

   ```sh
   curl -i -X POST localhost:8080/api/platform/login \
     -H 'Content-Type: application/json' -H 'X-Requested-With: jeeta-panel' \
     -d '{"email":"op@example.com","password":"…"}'      # 200, Set-Cookie: jt_platform=…
   ```

## Kayıt

Panelde `http://127.0.0.1:8080/register`. Kayıt, kullanıcıyı ve onun sahibi olduğu yeni bir çalışma alanını
açar; alan `pending_payment` durumunda başlar. Operatör ödeme kanıtını doğrular ve tek kullanımlık
etkinleştirme kodunu sahibine iletir; kodun panelde kullanılması M4 Task 4 kapsamındadır.

**Etkinleşmeden önce alan kilitlidir.** Çalışma alanı durumu denetimi stratejiden bağımsızdır: `auth.*`,
`workspace.*` ve `platform.*` her durumda çalışır; `strategy.*` ve `work.*` alan `active` ya da
`pending_payment` iken çalışır, `suspended` iken çalışmaz; geri kalan her kullanım durumu (`team.*`, `roles.*`,
`api_keys.*`, `agents.*`, `ledger.*`, `capability.*`, `budget.*`) yalnız alan `active` iken çalışır. Çalışmayan
bir çağrı, panelden de MCP'den de, `423 {"code":"WORKSPACE_INACTIVE","details":{"status":"pending_payment"}}`
(ya da `"suspended"`) alır. Yani ödeme bekleyen bir alan operatör onu etkinleştirene kadar üye davet edemez ve
API anahtarı açamaz; giriş, çıkış, `GET /api/auth/me`, `GET /api/workspace`, alan değiştirme, strateji
istişaresi (bkz. [Strateji](#strateji)) ve bekleyen işler (bkz. [Sırada ne var](#sırada-ne-var)) çalışır.
Ödeme bekleyen bir alan stratejiyi hazırlayıp onaylayabilir ama alan etkinleşene kadar kabiliyet
bildiremez (`capability.*` ve `budget.*` yalnız `active` alanda çalışır). Askıya alınan bir alanda yalnız
giriş, çıkış, oturum ve alan bilgisi çalışır: strateji ve bekleyen işler de kapanır, askıdaki bir alana
bekleyen bir davet de kabul edilemez. API'den (değişiklik yapan her istek
`X-Requested-With: jeeta-panel` başlığını taşımalıdır, yoksa `403`):

```sh
curl -i -c jar.txt -X POST localhost:8080/api/auth/register \
  -H 'Content-Type: application/json' -H 'X-Requested-With: jeeta-panel' \
  -d '{"email":"owner@example.com","password":"correct horse battery","display_name":"Owner","workspace_name":"Acme"}'
# 201, Set-Cookie: jt_session=…
```

## Bir ajanı MCP'ye bağlama

1. Panelde **Ajanlar** sayfasında (`/agents`) **Ajan bağla** ile ajanın anahtarını açın; çalışma alanı
   etkin olmalıdır (bkz. [Kayıt](#kayıt)). Düz metni (`jt_live_…`) yalnızca bir kez gösterilir. Sayfa
   anahtarları ve onlarla bağlanan ajanları tek listede gösterir: her satır bir anahtar ve onunla bağlanan
   ajanlardır; **Erişimi kes** anahtarı iptal eder. Eski `/api-keys` adresi bu sayfaya yönlenir. API'den:
   `POST /api/api-keys` gövdesi `{"name":"ajan"}`, oturum çereziyle.
2. Uç nokta `http://127.0.0.1:8080/mcp`, taşıma **streamable HTTP**, kimlik
   `Authorization: Bearer jt_live_…`. Anahtar her istekte doğrulanır; bir MCP oturumu (`Mcp-Session-Id`) onu
   açan anahtara bağlıdır. Bu bağı olmayan bir oturum kimliği (başka bir anahtarın, silinmiş, hiç
   açılmamış ya da bellekteki 10.000 bağın en eskisi olarak düşmüş bir oturum) her anahtar için
   `404 {"code":"NOT_FOUND","message":"unknown session","details":{}}` alır; istemci yeniden
   `initialize` eder. Ajan anahtarın çalışma alanında, anahtarın kapsamlarıyla çalışır. Anahtarı açan
   üye ekipten çıkarıldığında açtığı bütün etkin anahtarlar aynı işlemde iptal edilir (`team.remove`
   kaydı `revoked_api_key_ids` alanında listeler); üye sonra geri davet edilse bile eski anahtarlar çalışmaz.

   Claude Code:

   ```sh
   claude mcp add --transport http jeeta http://127.0.0.1:8080/mcp \
     --header "Authorization: Bearer jt_live_…"
   ```

   Codex (`~/.codex/config.toml`; streamable HTTP destekleyen bir sürüm, anahtar ortam değişkeninde):

   ```toml
   [mcp_servers.jeeta]
   url = "http://127.0.0.1:8080/mcp"
   bearer_token_env_var = "JEETA_API_KEY"
   ```

   Streamable HTTP desteklemeyen bir istemci için [stdio kipi](#stdio-kipi).

3. Elle deneme:

   ```sh
   curl -si -X POST localhost:8080/mcp -H "Authorization: Bearer $KEY" \
     -H 'Content-Type: application/json' -H 'Accept: application/json, text/event-stream' \
     -d '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"curl","version":"0"}}}'
   # 200, Mcp-Session-Id: …; ardından aynı başlıkla notifications/initialized ve tools/list (bütün araçlar)
   ```

   Geçersiz bir anahtar `401 {"code":"UNAUTHENTICATED","message":"invalid api key","details":{}}` alır.

**M1a'dan önce açılmış anahtarlar yeni kapsamları taşımaz.** Kapsamsız açılan bir anahtar, açıldığı an
sahibinin taşıdığı izinleri kapsam olarak saklar; M1a'dan önce açılmış bir anahtarda bu yüzden
`capabilities.manage` ve `budget.manage` yoktur (sahibinin rolü onları göçle almış olsa bile). Ajanın
kabiliyet bildirmesi ya da bütçe kalemi açması için M1a'dan sonra yeni bir anahtar açın.

**Döngü dışı adlar.** MCP uç noktası DNS yeniden bağlama (rebinding) saldırılarına karşı `Host` başlığını
denetler: varsayılan olarak yalnızca `localhost`, `127.0.0.1` ve `::1` kabul edilir, başka her ad `403` alır.
Sunucuya başka bir adla ulaşılıyorsa (genel bir alan adı, ters vekil (reverse proxy) arkasında bile)
`JEETA_ALLOWED_HOSTS` o adı içermelidir. Port yazılmayan bir ad her portta kabul edilir.


### Claude bağlayıcısı (OAuth)

Claude.ai (web, masaüstü, mobil) statik anahtar gönderemez; OAuth ile girer. `JEETA_PUBLIC_BASE_URL`
doluyken sunucu kendi MCP uç noktasının OAuth 2.1 yetkilendirme sunucusudur (`usecases::mcp_oauth`,
`jt_mcp::oauth`): Claude'da **Settings → Connectors → Add custom connector** ile
`https://<alan>/mcp` eklenir; kişi Jeeta'da oturum açar, onay sayfasında (`/oauth/consent`) bir
çalışma alanı ve izinler seçer. Bağlantı Ajanlar sayfasında API anahtarlarının yanında, "Claude
bağlayıcısı" olarak görünür; **Erişimi kes** onu da keser.

- Keşif: `GET /.well-known/oauth-protected-resource[/mcp]` (RFC 9728),
  `GET /.well-known/oauth-authorization-server` ve `/.well-known/openid-configuration` (RFC 8414); anahtarsız
  `/mcp` `401` ile `WWW-Authenticate: Bearer resource_metadata="…"` döner. Uç noktalar
  `GET /oauth/authorize`, `POST /oauth/token` ve `POST /oauth/register`. `/.well-known/*`, `/oauth/authorize`, `/oauth/token`, `/oauth/register`
  ve `/mcp*` hiçbir zaman panelin sayfasına düşmez.
- İstemci kimliği CIMD'dir (`client_id` genel bir alan adında yollu bir `https` adresi; varsayılan
  olarak her istemci, `JEETA_OAUTH_CLIENT_IDS` doluysa yalnız oradakiler, `JEETA_OAUTH_CLIENT_HOSTS`
  doluysa yalnız oradaki adlardan; onay sayfası istemcinin doğrulanmış alan adını gösterir); belge yalnız kendi adresindeki `https`
  ya da loopback yönlendirmeler bildirebilir. PKCE yalnız S256; `resource` yoksa düz `/mcp` sayılır, başka
  bir adres `invalid_target`; kod tek kullanımlık (60 sn), erişim tokenı 1 saat, yenileme tokenı 30 gün
  ve her kullanımda yenilenir (onaydan en çok 1 yıl). Kullanılmış bir kod bütün bağlantıyı iptal eder;
  döndürülmüş bir yenileme tokenı 60 sn içinde en çok 3 kez daha kabul edilir (kaybolan yanıt, iki
  süreç), sonra yeniden gelmesi bağlantıyı iptal eder. Satırlar birikmez: iptal kodları ve tokenları
  siler, token verilirken eskiler budanır, onay eski kodları ve hiç kullanılmamış onayları siler.
- Hız sınırları çağıranın adresine göredir (Cloudflare → Nginx arkasında `CF-Connecting-IP`, yalnız
  bağlantı bu makineden geliyorsa); `429` `Retry-After` taşır.
- Bir bağlantı tek bir çalışma alanında, onaylayanın o alandaki rolünün hâlâ taşıdığı izinlerle çalışır
  (API anahtarıyla aynı kural, aynı ajan kimliği); `jeeta_agent_whoami` `credential.kind` alanında
  `oauth` der. Birden çok çalışma alanı için her alanın kendi adresi vardır: `https://<alan>/mcp/w/<slug>`
  (onay o alana kilitli, başka alanın kimliği orada `401`); düz `/mcp` için verilen bir bağlantı kendi
  alanının adresinde de geçer. API anahtarları `/mcp`'de eskisi gibi çalışır; `jt_oat_` ile başlamayan
  her bearer eskisi gibi API anahtarı sayılır.
- Modül adresleri (`/mcp/w/<slug>/m/<modül>`, `/mcp/m/<modül>`) kendi başlarına birer kaynaktır: `401`
  meydan okuması ve `/.well-known/oauth-protected-resource/mcp/w/<slug>/m/<modül>` belgesi o adresin
  kendisini `resource` olarak adlar (RFC 9728; Antigravity gibi Go SDK istemcileri başkasını reddeder).
  Kabul kuralı: bir bağlantı kendi adresinde ve onun içindeki adreslerde geçer. Düz `/mcp` bağlantısı
  kendi alanının bütün modül adreslerinde; bir alan adresinin bağlantısı (bugünkü Codex bağlantıları)
  o alanın modül adreslerinde; bir modül adresinin bağlantısı yalnız o modülde geçer (`/mcp/m/<modül>`
  için verilen, aynı modülün kendi alanındaki adresinde de). Hiçbir bağlantı başka bir alanın adresinde,
  bir alan ya da modül bağlantısı düz `/mcp`'de geçmez; tokenı istenen `resource` kodun adresinin içinde
  değilse `invalid_target`.
- Kendini kaydeden istemciler (RFC 7591, Gemini CLI ve bazı IDE'ler): `POST /oauth/register`, yalnız
  herkese açık istemci (`token_endpoint_auth_method: none`, PKCE S256 zorunlu); yönlendirmeler `https`
  ya da loopback `http` (`127.0.0.1`, `[::1]`, `localhost`, her port). Kayıt, sunucu belgesinde
  `registration_endpoint` olarak yalnız istemci kısıtlaması yokken (`JEETA_OAUTH_CLIENT_HOSTS` ve
  `JEETA_OAUTH_CLIENT_IDS` boş) ilan edilir ve açıktır; adres başına dakikada 10, toplam 20 kayıt.
  Kayıtlar `mcp_oauth_clients` tablosundadır (`0076_mcp_oauth_clients`); hiç kullanılmayanlar bir gün,
  kullanılanlar 400 gün boşta kalınca bir sonraki kayıtta silinir. Onay sayfası böyle bir istemciyi
  **doğrulanmamış** gösterir, yönlendirme alan adıyla; bağlantısı Ajanlar sayfasında ötekiler gibi
  listelenir ve kesilir.
- Araç adları her istemcide geçerlidir: `jeeta_<alan>_<eylem>` (`^[a-zA-Z0-9_]{1,48}$`). Eski noktalı
  adlar (`jeeta.inbox.reply`) `tools/call`'da hâlâ kabul edilir; defter yalnız yeni adı yazar.

Ayrıntı ve sorun giderme: [`docs/marketing/mcp-oauth-connector.md`](../docs/marketing/mcp-oauth-connector.md).

## MCP araçları

Araçların sayısını `jt_mcp/tests/registry.rs` tutar; `tools/list` her ajana yalnızca anahtarının etkin izinlerinin yettiğini
gösterir (ör. `team.manage` taşımayan bir anahtar ekibi değiştiren araçları görmez). Her açıklama
risk etiketiyle biter (`[risk: READ]`, `WRITE`, `SPEND`, `DESTRUCTIVE`); geri dönüşü olmayan üç araç,
`jeeta_strategy_archive` (strateji kapısını kapatır), `jeeta_capability_retire` (kabiliyeti kesin olarak
emekliye ayırır) ve `jeeta_budget_items_retire` (bütçe kalemini kesin olarak emekliye ayırır), ayrıca
`confirm: true` ister, yoksa `VALIDATION`. Birleştirmeyi geri alan
`jeeta_inbox_merges_undo` ve `jeeta_inbox_people_erase` de `DESTRUCTIVE` olarak işaretlidir
ve `confirm: true` ister. Panel, silme onayı için `ERASE` yazılmasını ister.
Öteki yıkıcı araçlar istemez, çünkü
etkileri onarılabilir: çıkarılan üye yeniden davet edilir, silinen rol ya da grup yeniden açılır, iptal
edilen anahtarın yerine yenisi çıkarılır; bir grup ancak strateji ona başvurmuyorsa silinir (başvuruyorsa
`CONFLICT`), bu yüzden silinen grup yeniden kurulabilir. Yetki onaydan değil rolden gelir: anahtar, çıkaran insanın
rolünü ve izinlerini kapsamı içinde taşır (onay ve arşiv için sahip ya da yönetici + `team.manage`, bkz.
[Strateji](#strateji)). Hatalar yapısaldır: `{"code": …, "message": …, "details": …}` hem
`structuredContent` hem metin olarak döner. Panelde her aracın ikiz bir rotası vardır, yalnızca
ajanın yoklaması (`jeeta_work_checkin`) hariç. Kendi aracı olmayan panel adımlarını ajan aşağıdaki üç
araçla yapar. Ajanın giriş noktası `jeeta_work_pending`'dir
(bkz. [Sırada ne var](#sırada-ne-var)).

**Panele girmeden (ADR 0003).** Bir insanın panelde yapabildiği her şeyi bağlı ajan da yapar.
`jeeta_panel_steps` kendi aracı olmayan panel adımlarını örnek girdileriyle sayar, `jeeta_panel_read`
okuyanları, `jeeta_panel_do` yazanları çalıştırır. Kararı insanın olan bir adımda (onay, bütçe, bir
fotoğrafın paylaşım izni) ajan insana kendi sohbetinde sorar ve cevabını `person.said` ile, para harcayan
adımda tutarı `person.amount` ile gönderir; adım o insanın adına çalışır, sözleri kayda `person.said` olarak
geçer. Bir insan kararı yüzünden ajanı reddeden araçlar da (`human_required`) aynı yoldan, kendi adlarıyla
çalışır. İzin: `person.relay`. Adım listesi `usecases::panel_steps`'tedir; yeni bir `panel_only` satırı orada
yer almazsa test kırılır.

| Alan | Araç | Ne yapar | Risk |
|---|---|---|---|
| ajan | `jeeta_agent_whoami` | Anahtarın kimin adına çalıştığı: ajan bağlantısı, anahtarı çıkaran üye, alan, rol ve etkin izinler | READ |
| ödeme | `jeeta_billing_report_payment` | Sahip yetkisi ve `team.manage` kapsamında havale kanıtı kaydeder; ödeme doğrulamaz, alanı açmaz, kod almaz | WRITE |
| alan | `jeeta_workspace_info` | Çalışma alanının kimliği, adı, kısa adı ve durumu | READ |
| ekip | `jeeta_team_list` | Üyeler ve açık davetler | READ |
| | `jeeta_team_invite` | Bir e-postayı bir rolle davet eder; tek seferlik davet jetonunu döndürür | WRITE |
| | `jeeta_team_set_role` | Bir üyenin rolünü değiştirir | WRITE |
| | `jeeta_team_remove` | Bir üyeyi çıkarır (açtığı anahtarlar iptal olur) ya da bir daveti iptal eder | DESTRUCTIVE |
| roller | `jeeta_roles_list` | Sistem ve özel roller, izinleriyle | READ |
| | `jeeta_roles_create` | Özel rol açar | WRITE |
| | `jeeta_roles_update` | Özel rolün izinlerini değiştirir | WRITE |
| | `jeeta_roles_delete` | Kullanılmayan bir özel rolü siler | DESTRUCTIVE |
| API anahtarları | `jeeta_api_keys_create` | Anahtar çıkarır; düz metni yalnızca bu yanıtta görünür | WRITE |
| | `jeeta_api_keys_list` | Anahtarlar, önekleri, kapsamları ve son kullanımları (sırları asla) | READ |
| | `jeeta_api_keys_set_scopes` | Anahtarın yapabileceklerini değiştirir; anahtar aynı kalır | WRITE |
| | `jeeta_api_keys_revoke` | Anahtarı hemen iptal eder | DESTRUCTIVE |
| ajanlar | `jeeta_agents_list` | Bağlanan istemciler: sürüm, kullanılan anahtar, ilk/son görülme, araç çağrısı, `overdue` | READ |
| günlük | `jeeta_ledger_list` | Alanın değişmez günlüğü, en yenisi başta, sır değerleri maskeli | READ |
| strateji | `jeeta_strategy_get` | Bilgi bankası, eski rutinlerin okuduğu strateji biçiminde: kimlik kartlardan, yasaklar ve hedefler Kurallar ve Hedefler'den, `knowledge` alanında bilgi bankasının tamamı (tasarım 2026-11-19 §5.4) | READ |
| | `jeeta_strategy_knowledge_get` | Bilgi bankası: kartlar, Kurallar (yasaklar, reklam ve ücretli mesaj sınırı, onay bekleyen hesaplar), Hedefler, notlar, öneriler ve iç çerçeve; ilk okuma alanı kurar | READ |
| | `jeeta_strategy_frame_apply` | Ajanın kartlardan türettiğini çerçeveye uygular: `posting` (kitle, amaç, konular; `content.work`), `prospecting` (ICP, puanlama; `prospects.work`), `paid_cadence` (`ads.work`, hiçbir konuyu emekliye ayırmaz); yalnız yapısal bir değişiklik sürüm yazar, `parts` tek başına "değişmedi" demektir | WRITE |
| | `jeeta_strategy_note_claim` | Sahibin ajanlara yazdığı notu 30 dakikalığına alır | WRITE |
| | `jeeta_strategy_note_file` | Notu istediğiyle kapatır (kartlar, kurallar, hedefler, paylaşım isteği, öneriler) ya da gerekçeyle geçer; paylaşım isteği notun metni ve görselleriyle, notu yazan kişi adına bir içerik açar (`content.post_request` gibi), içerik modülü yoksa `brief` olarak onu alana gider | WRITE |
| | `jeeta_strategy_note_release` | Alınan notu dosyalamadan bırakır | WRITE |
| | `jeeta_strategy_proposal_create` | Sahibe öneri: yeni kart, kartın yeni metni, kural ya da hedef; sahip ekleyene kadar hiçbir şey değişmez | WRITE |
| | `jeeta_strategy_start_consultation` | Taslağı açar (onaylı sürümün kopyası) ya da açık olanı döndürür | WRITE |
| | `jeeta_strategy_record` | İstişareye soru, cevap, varsayım ya da not yazar | WRITE |
| | `jeeta_strategy_write_section` | Taslağın bir bölümünü bütünüyle yazar | WRITE |
| | `jeeta_strategy_set_hypotheses` | Taslağın hipotezlerini yazar (kimliğiyle tutar, kimliksiz ekler, eksik olanı emekliye ayırır) | WRITE |
| | `jeeta_strategy_submit` | Taslağı onaya sunar; eksik varsa `VALIDATION` ve `details.gaps` | WRITE |
| | `jeeta_strategy_approve` | Sunulmuş taslağı okunduğu gibi (`version_id`, `submitted_at`) onaylar, önceki onaylı sürümü arşivler; okunduktan sonra değişmiş bir taslak `CONFLICT` | WRITE |
| | `jeeta_strategy_archive` | Adı verilen onaylı sürümü arşivler, strateji kapısını kapatır | DESTRUCTIVE |
| | `jeeta_strategy_list_versions` | Bütün sürümler, en yenisi başta | READ |
| | `jeeta_strategy_consultation` | Bir sürümün istişare kaydı, sayfa sayfa | READ |
| kabiliyet | `jeeta_capability_list` | Kabiliyetler, etkin durumlarıyla; grup, tür, durum ve kabiliyet grubu süzgeçleri | READ |
| | `jeeta_capability_get` | Tek bir kabiliyet | READ |
| | `jeeta_capability_declare` | Bir kabiliyet bildirir (`declared` başlar) | WRITE |
| | `jeeta_capability_update` | Kabiliyetin adını, açıklamasını ya da dış hesap kimliğini değiştirir; bağlayıcı kabiliyetin hesabı değişirse doğrulaması sıfırlanır ve mühürlü kimlik bilgileri silinir (`verification_reset: true`) | WRITE |
| | `jeeta_capability_verify` | Ajan ya da cihaz kabiliyetini kanıtıyla doğrular (ajan, kendi bağlantısının bildirdiğini `workspace.read` ile) | WRITE |
| | `jeeta_capability_mark_unreachable` | Kabiliyeti nedeniyle ulaşılamaz işaretler | WRITE |
| | `jeeta_capability_set_policy` | Çalışma saatleri, günlük işlem ve harcama tavanı, insan onayı, doğrulama yaşı | WRITE |
| | `jeeta_capability_retire` | Kabiliyeti kesin olarak emekliye ayırır, gruplardan ve bütçe kalemlerinden çıkarır | DESTRUCTIVE |
| | `jeeta_capability_link_budget` | Kabiliyeti türüne uyan bir bütçe kalemine bağlar | WRITE |
| | `jeeta_capability_unlink_budget` | Bütçe bağını kaldırır | WRITE |
| | `jeeta_capability_groups_list` | Kabiliyet grupları, üyeleriyle | READ |
| | `jeeta_capability_groups_create` | Grup açar (marka, şube, amaç …) | WRITE |
| | `jeeta_capability_groups_rename` | Grubu yeniden adlandırır | WRITE |
| | `jeeta_capability_groups_delete` | Grubu siler; üyeler kalır. Stratejinin daralttığı bir grup silinemez (`CONFLICT`) | DESTRUCTIVE |
| | `jeeta_capability_groups_add_member` | Gruba bir kabiliyet ekler | WRITE |
| | `jeeta_capability_groups_remove_member` | Gruptan bir kabiliyeti çıkarır | WRITE |
| bütçe | `jeeta_budget_items_list` | Bütçe kalemleri, dönemdeki harcama ve kalanla | READ |
| | `jeeta_budget_items_create` | Bütçe kalemi açar (tür, birim, tavan, dönem) | WRITE |
| | `jeeta_budget_items_update` | Kalemin adını, tavanını ya da dönemini değiştirir; tür ve birim değişmez | WRITE |
| | `jeeta_budget_items_retire` | Kalemi kesin olarak emekliye ayırır (`confirm: true`): bağları kalkar, bağ ve harcama almaz, harcama geçmişi kalır | DESTRUCTIVE |
| | `jeeta_budget_spend_record` | Bir kaleme harcama yazar; tavan aşılsa da kaydedilir ve işaretlenir | SPEND |
| | `jeeta_budget_spend_list` | Bir kalemin harcamaları, sayfa sayfa | READ |
| bağlayıcı | `jeeta_connector_start_oauth` | Bir Meta ya da X hesabını sağlayıcının girişiyle bağlamayı başlatır; sahibe iletilecek `authorize_url` ve bunu söyleyen `handoff` cümlesi (`tr`, `en`) döner, ajan akışı tamamlayamaz | WRITE |
| | `jeeta_connector_confirm_assets` | Sahibin tamamladığı akışın seçilen varlıklarını kabiliyete çevirir ve yoklar | WRITE |
| | `jeeta_connector_set_credentials` | Sahibin verdiği NetGSM kimlik bilgilerini (ya da yapıştırılmış Meta jetonunu) mühürler ve yoklar; günlük bunu ajanın girdiğini yazar (`by_agent: true`) | WRITE |
| | `jeeta_connector_probe` | Bağlayıcı kabiliyeti sağlayıcısına karşı yoklar: sonuç ve sonraki durum | WRITE |
| | `jeeta_connector_health` | Bütün bağlayıcıların sağlığı: durum, son yoklama, jetonun bitişi, yeniden bağlama gereği | READ |
| | `jeeta_connector_reconnect` | Girişi düşen ya da hiç bağlanmamış (`declared`) Meta ya da X kabiliyeti için ona bağlı bir giriş başlatır (`handoff` ile); onayda ilk seçilen varlık o kabiliyet olur | WRITE |
| | `jeeta_connector_hooks` | Sağlayıcılara girilecek webhook adresleri: alanın her amaç için NetGSM adresi (alanın anahtarıyla) ve platformun Meta adresi (doğrulama anahtarı asla) | READ |
| | `jeeta_connector_set_pbx_policy` | NetGSM santralinin çağrı politikası: `call_mode` (`originate` ya da `linkup`) ve `recording_allowed` (görüşmeler santralde kaydedilsin mi); verilmeyen alan değişmez | WRITE |
| | `jeeta_connector_set_shop_order` | Alanın mağazasının (`shop_mcp`) sipariş şablonu: otomatik yanıtın kabul edilen teklif için mağazada sipariş taslağı açarken çağırdığı araç, argümanları (yer tutucularla) ve sonuçta ödeme bağlantısının ve tutarın yeri; `enabled: false` kapatır. Müşteriden yalnız argümanlarda adı geçen bilgiler istenir. `capabilities.manage` izni olan ajan da ayarlar | WRITE |
| olaylar | `jeeta_events_pending` | İşlenmemiş gelen olaylar, en eskisi başta, sayfa sayfa (`next` ile ileri) | READ |
| | `jeeta_events_ack` | İşlenen olayları işaretler (1–200 kimlik, hepsi ya da hiçbiri); `{acked}` | WRITE |
| | `jeeta_events_list` | Bütün gelen olaylar, en yenisi başta; işlenenler dahil, sağlayıcı ve tür süzgeçleri | READ |
| iş | `jeeta_work_pending` | Bekleyen işler, stratejinin durumu, ajanın gecikmesi | READ |
| | `jeeta_work_checkin` | Ajanın yoklaması: kaydedilir ve bekleyen işleri döndürür (yalnızca MCP) | WRITE |
| | `jeeta_work_set_checkin_interval` | Beklenen yoklama aralığını değiştirir | WRITE |

## Hatalar

Her başarısız çağrı, panelden de MCP'den de aynı yapıyı döndürür:
`{"code": "<KOD>", "message": "<İngilizce açıklama>", "details": {…}}`. MCP'de başarısız bir araç çağrısı
`is_error: true` taşır ve aynı gövdeyi hem yapılandırılmış hem metin içerik olarak verir.

| Kod | Panel HTTP | Ne zaman |
|---|---|---|
| `UNAUTHENTICATED` | 401 | oturum ya da anahtar yok veya geçersiz |
| `FORBIDDEN` | 403 | yetki yok (`details.permission` eksik izni adlar) |
| `NOT_FOUND` | 404 | kayıt yok ya da bu alanın değil |
| `CONFLICT` | 409 | mevcut durumla çelişki (ör. aynı hesap iki kez) |
| `VALIDATION` | 422 | girdi kurala uymuyor (`details.field` ya da `details.gaps`) |
| `STRATEGY_REQUIRED` | 409 | kapılı bir iş onaylı strateji ister |
| `CAPABILITY_REQUIRED` | 409 | modülün gerektirdiği yetenek bağlı değil (`details.module`, `details.missing`) |
| `WORKSPACE_INACTIVE` | 423 | alan etkin değil (`details.status`) |
| `HOST_NOT_ALLOWED` | 403 | dışarıya izinsiz bir adrese gidilmek istendi |
| `UPSTREAM_UNAVAILABLE` | 503 | sağlayıcı meşgul ya da ulaşılamıyor; yalnız `details.retryable: true` ise yeniden denenebilir |
| `INTERNAL` | 500 | beklenmeyen hata; ileti ve ayrıntılar yalnızca günlüğe yazılır, yanıt `"internal error"` ve boş `details` taşır |

`ConnectorError::Unknown`, yazmanın sağlayıcıya ulaşmış olabileceğini belirtir ve `UPSTREAM_UNAVAILABLE`, `retryable: false`, `reason: "outcome unknown"` olarak döner; körlemesine yeniden gönderilmez.

`UPSTREAM_UNAVAILABLE` ayrıntıları olduğu gibi iletilir:
`{"code":"UPSTREAM_UNAVAILABLE","message":"the provider is unavailable; try again later","details":{"provider":"meta","retryable":true,"retry_after_s":30,"reason":"rate limited"}}`
(`retry_after_s` yalnız sağlayıcı bekleme süresi söylediğinde vardır; `reason` maskelenmiştir). Bir yoklamanın
(probe) başarısızlığı hata değildir, yoklamanın sonucudur.

## Strateji

Stratejisi onaylanmamış bir alanda stratejiye bağlı (`Gated`) her araç ve rota (bu sürümde henüz yoktur)
`409 {"code":"STRATEGY_REQUIRED"}` alır; kapı, alanın onaylı bir strateji sürümü olup olmadığını her çağrıda
veritabanından okur (`jt_pg::PgStrategyGate`, panel ve MCP için aynı kapı).

Strateji yalnızca otomatik büyüme işini kapılar: Growth Studio (`studio.*`; fren, defter ve dışa aktarımı
hariç), telefon aramaları (`calls.*`; politikayı okuma ve ses köprüsü hariç) ve gelen kutusunda ticari temas
başlatan tek satır `inbox.send`. Alanın kendi müşterilerinin yazışmalarını okumak ve yanıtlamak strateji
beklemez (sahip kararı, 2026-11-03): diğer bütün `inbox.*` satırları kapıdan muaftır, alan durumu denetimi
(`WORKSPACE_INACTIVE`) ise silme ve engelleme listesi dahil her gelen kutusu satırında aynen sürer. Ayrıntı:
[Inbox outside the strategy gate](#inbox-outside-the-strategy-gate-2026-11-03).

## Büyüme stüdyosunun dört modüle ayrılması (2026-11-10)

Tasarım: `docs/superpowers/specs/2026-11-10-uc-modul-ve-panel-iskeleti-design.md`; yapım planları
`docs/superpowers/plans/2026-11-10-step*.md`. Bu README'nin eski bölümlerinde geçen `studio.work` ve
`studio.manage`, aşağıdaki modül izinlerinin karşılığıdır; işlem adları (`studio.*`), panel yolları
(`/api/studio/...`) ve MCP araç adları (`jeeta_studio_*`) değişmedi.

- **Modüller.** `growth-studio` yerine dört yerleşik modül: `content` (İçerik oluşturma), `social` (Sosyal
  medya yönetimi), `ads` (Reklam yönetimi) ve üçünün ortak deposu `materials` (Materyal kütüphanesi).
  Zorunlu tek modül `strategy`'dir; gelen kutusu sıradan bir modüldür ve yeni bir çalışma alanı yalnızca
  stratejiyle başlar.
- **Her modül tek başına çalışır (2026-12-22).** Bir modülü kurmak yanında başkasını getirmez, kaldırmak
  da başkası yüzünden reddedilmez. Bir işlem, onu kendi işinin parçası olarak yapan modüllerden
  (`gate::gating_modules`: sahibi, araçları arasında sayanlar, ekranı isteyenler ve gelen kutusununkiler
  için müşteriye yazanlar) biri kuruluysa açıktır. Bağlantılar işi modülden modüle kendiliğinden geçirir;
  bağlantı yokken girdi elle (`flow.give`), bir ajandan ya da bir kaynaktan gelir. Bilgi bankası boşken de
  bir çerçeve yürürlüktedir (`knowledge::settle::ready`): modüller varsayılanlarla çalışır, otomatik yanıt
  ise işletmenin standart cevabı yazılana kadar gitmez.
- **Her işlemin modülü.** `jt_app::gate::studio_module` her `studio.*` işlemini bir modüle bağlar: kütüphane
  işlemleri ile içerik teslimi ve denetimi (`piece_submit`, `slot_materials`, `material_check_release`)
  `materials`; üretim alanları, türev üretim, özel gün takvimi ve materyal kuralları `content`; paylaşım
  istekleri, planlı paylaşımlar, yuva okuma ve iptal, TikTok ekranı `social`; reklam seti bağlama ve bütçe
  hamlesi `ads`. Hiçbir modüle ait olmayanlar: `overview`, `pending`, `learned`, `ledger`,
  `ledger_export`, `judgment_record`, `trend_record`, `hypothesis_propose`, `brake`, `approve`. Kişi
  kayıtları (`inbox.people.*`) gelen kutusunu beklemez.
- **Kurulu olmayan modül.** Bir işlemi yapan hiçbir modül kurulu değilse panelde ve MCP'de
  `409 MODULE_NOT_INSTALLED` (`details.module`: sahibi) döner; yasal yükümlülükler ve durdurma işlemleri açık kalır.
  Kaldırılan modülün işi durur, verisi kalır: `social` kurulu değilken organik şerit, `ads` kurulu değilken
  ücretli şerit frenlenmiş gibi okunur (`StudioControl::removed`; kayda yazılmaz), bağlı reklam setleri
  sağlayıcıda duraklatılır; modül yeniden kurulunca kimse bir freni kaldırmadan iş devam eder. Gelen
  kutusunun ücretli gönderimleri bu kuraldan etkilenmez: ortak harcama kapısı, Stüdyo zincirine ait
  olmayan bir rezervasyonda yalnızca insanın frenine bakar.
- **İzinler.** İş izni modül başınadır (yukarıdaki tablo). Birden çok modüle hizmet eden okumalar
  (`overview`, `pending`, `learned`, günlük) modül iş izinlerinden herhangi biriyle; `overview` ve `pending`
  ayrıca `social.manage`, `ads.manage` ya da `budget.manage` ile; `brake` bu üç yönetim izninden biriyle;
  `approve` hedefe göre `social.manage` ya da `ads.manage` ile çalışır (şeridin kendi onay ayarı ve
  `studio.policy_set` 2026-11-10'da kalktı; aşağıda "Sosyal medya yönetimi"). Tek izin
  isteyen bir işlem reddi `details.permission` ile, birkaç izinden birini isteyen `details.permissions` ile
  bildirir.
- **Test dünyaları.** `TestDb::seed_workspace` her yerleşik modülü kurulu bırakır (kayıt öncesinden kalma
  bir çalışma alanı gibi); `TestDb::seed_new_workspace` kayıt akışının bıraktığı hali verir (yalnızca
  strateji). Stüdyo fixture'ları `jt_testkit::studio_contract::install_all_modules` çağırır.

## Üretim alanı ve içerik paketi (İçerik oluşturma, 2026-11-10)

Tasarım §5.4 ve §6; plan `docs/superpowers/plans/2026-11-10-step1-content-creation.md`. Bir **üretim
alanı** tek bir içerik işidir: bir cümlelik hedef ve başlama saatinden, denetimden geçmiş bir
**içerik paketine** kadar. İşi yalnızca ajan yapar; Jeeta hiçbir model ya da medya servisi çağırmaz,
alanı ajana verir, ajanın yerini tutar ve teslim edileni denetler. Kimse paketi onaylamaz.

**Kayıt.** Alan, bugünkü üretim projesidir (`studio_production_projects`, tek belge); yeni alanların
hepsi varsayılanlıdır, eski belge hatasız okunur. `start_at` (yoksa `created_at`), `opened_by`
(`{"kind":"human"}` ya da `{"kind":"system","trigger":"olay"|"calendar"|"floor","key":…}`), `hints`
(açan kişinin seçtiği biçimler ve hesaplar), `claim` (ajanın tutuşu; belgede yalnızca belirtecin özeti
durur), `progress` (`step` 1–14, `note`), `packages` (eskiden yeniye; sonuncusu geçerli paket; belge
son 20 paketi tutar, her teslim günlükte kalır), `redo` (yanıtlanmamış "Olmamış" notu), `refused`
(art arda ret sayısı) ve `refusal` (son reddedilen teslim ve nedenleri). Her yanıttaki
`state: {state, step, note, starts_at}` o anın izdüşümüdür, saklanmaz.

**Durum**, ilk tutan kural: arşivde → `archived`; art arda üç ret → `held`; açık çekim talebi →
`waiting_material`; süresi dolmamış talep → `working`; geçerli paket var, "Olmamış" notu yok →
`done`; değilse `queued`. Ajan yoklamada `queued` olup saati gelmiş alanı görür. Bir alan, istenen
çekim beklenirken ya da "Olmamış" notu dururken bitmiş sayılmaz (`done_at` boştur).

**İşlemler.**

| İşlem | Kim | Ne yapar |
|---|---|---|
| `studio.project_create` | insan, `content.manage` | `brief` (hedef; 1–2000 karakter) zorunlu; `title` boşsa hedefin ilk 60 karakteri; `start_at` boşsa şimdi (en çok bir yıl sonrası); `formats`, `capability_ids` isteğe bağlı |
| `studio.project_list` | `content.work` | `scope=open`: bitmemiş alanlar, başlama saatine göre (en çok 200); `scope=done`: bitenler, yeniden eskiye, 50'şer, `done_before` / `next_done_before` ile; `scope` yoksa eski davranış |
| `content.area_claim` | ajan, `content.work` | Saati gelmiş, sırada bekleyen alanı alır; `claim_token` yalnızca bu yanıtta döner. Bir alanda tek canlı talep: aynı anda isteyen iki ajandan biri reddedilir |
| `content.area_progress` | talebin ajanı | Hangi adımda olduğunu bildirir; talep 30 dakika uzar |
| `content.area_release` | talebin ajanı | Alanı bırakır (durduğu ya da istediği çekimi beklediği için) |
| `content.area_deliver` | talebin ajanı; onaylı strateji ister | Platform sürümlerini tek pakette teslim eder (aşağıda) |
| `content.area_redo` | insan, `content.manage`; yalnızca panel | "Olmamış": ne değişeceğini yazar. Not, kişinin gördüğü pakete bağlıdır (`package_revision`): ajan o sırada adım bildirse de kabul edilir, araya yeni paket girdiyse `409` |
| `content.delivery_accept` | insan, `content.manage`; yalnızca panel; onaylı strateji ister | Tutulan alanda, yalnızca metin denetimine takılan teslimi olduğu gibi kabul eder |

Alanda çalışan (`content.work`) materyal ekler (`studio.project_materials`), gerçek çekim ister
(`studio.project_request`) ve talebi yanıtlar (`studio.project_request_update`); alandan kaynak
çıkarmak `content.manage` ister.

**Teslim ve denetim.** Bir sürüm: `format`, isteğe bağlı `capability_id` (hangi hesap için), `text`
(en çok 5.000 karakter), `title` (160), `tags` (en çok 30, her biri 100), `link` (genel http/https
adresi), `material_ids` (1–10, yinelenmez), `hypothesis_id`, `content_type`; bir pakette 1–12 sürüm.
Biçimi bozuk teslim `VALIDATION` (`details.field = "versions[n].alan"`) döner ve ret sayılmaz. Her
sürüm için: materyaller alanın materyalidir (kaynak ya da alanda üretilmiş), canlıdır ve paylaşılabilir
(materyal kapısı, `jt_studio::eligibility`); metin, başlık ve etiketler doğruluk denetiminden geçer
(`jt_studio::truth::check_caption`); hedef onaylı stratejinin hipotezlerinden biridir; hesap verilmişse
canlı bir sosyal hesaptır ve biçimi alır. Bir sürümün ayrı bir konusu yoktur: materyalleri tek bir
olaydan geliyorsa o olaydan, hiçbirinden ya da birkaçından geliyorsa belirli bir şeyden söz etmez.
Sürümlerin hepsi geçer ya da hiçbiri saklanmaz. Ret `409 CONFLICT`,
`details: {"reason":"package_refused","versions":[{"index":n,"findings":[{"kind":"material"|"text","code":…}]}]}`
döner, `refused` sayacını artırır ve alanda `refusal` olarak saklanır. Kabul edilen paket talebi
bitirir; ajanın alanı alırken gördüğü "Olmamış" notunu yanıtlar, sonradan yazılanı bırakır. Teslim
`request_key` ile yinelenir (ret dahil).

**Üç ret ve insanın kabulü (B9, B45).** Art arda üç ret alanı tutar: talep ölür, ana sayfaya
`content_area_held` düşer. Alan sayfası tutulan sürümleri ve nedenlerini gösterir. İnsan ya not yazıp
ajana geri gönderir (`content.area_redo`; sayaç ve tutulan teslim silinir), ya alanı arşivler, ya da
nedenlerin hepsi metin bulgusuysa teslimi olduğu gibi kabul eder (`content.delivery_accept`).
Kabulde denetimler yeniden çalışır; materyal kapısının tuttuğu (paylaşım izni yok, silinmiş, alana
ait değil), hesabın ya da hedefin tuttuğu hiçbir şey kabul edilmez (`409`, `not_releasable`). Kabul
eden kişi ve kabul edilen bulgular pakette (`released`) ve günlükte durur.

**Ajanın ürettiği görsel (B39).** Ajan görseli kendi araçlarıyla üretir, `studio.file_upload` ile
yükler, `studio.material_add` ile kütüphaneye ekler (`genel: true`, `origin: ai_generated`,
`quality: publishable`, `depicts: []`, `share: shareable`) ve alana bağlar. İçinde kişi, ad ya da logo
olmayan böyle bir görsel, **belirli bir şeyden söz etmeyen** bir sürümün tek materyali olabilir; bir
olaydan söz eden içerikte eskisi gibi yalnızca destek görselidir, ve genel bir metinde onaylı bir olayın
adı, yeri ya da müşterisi geçerse sürüm tutulur. Kural çalışma alanı ayarıdır
(`MaterialPolicy.ai_standalone`, varsayılan açık; `studio.material_policy_set` bu alan verilmezse
ayara dokunmaz); kapalıyken her içerikte en az bir gerçek çekim bulunur (2026-11-03 tasarımının D10
kuralı). Sunucu görsele bakmaz: ajanın "ben ürettim" dediği görselin neyi gösterdiğini denetleyemez.

**İş listesi.** `content_area {project_id, expected_revision, redo_note}` ajana (`content.work`),
saati gelmiş sıradaki alan için; ipucu, sistemi hiç görmemiş bir ajanın neyi okuyup neyi hangi sırayla
çağıracağını yazar, 14 adım modülün `workflow` alanındadır (`jeeta_modules_list`).
`content_material_request {project_id, request_id}` insana (`content.work`), açık çekim talebi için.
`content_area_held {project_id}` insana (`content.manage`). `studio_project` türü kalktı. Bir modülün
ajan işleri yalnızca modül kuruluyken ve, modüle ajan atanmışsa (`config.agent_ids`), yalnızca atanan
ajana listelenir; atama yoksa izni olan her ajana (B34). Bu kural dört modülün bütün iş türleri için
geçerlidir.

**Sistemin açtığı alan.** `content::open_by_system(repos, ctx, trigger, key, goal, sources, start_at)`
çağıranın işlemi içinde, `key` başına bir kez alan açar (kimlik `planner::stable_id`); dışa açık değildir,
Adım 2 planlayıcının tetikleyicilerini buna çevirir.

## Modül yetenek kilidi (2026-11-10)

Bir modül, gerektirdiği yetenek bağlanmadan açılmaz (sahip kararı; tasarım:
`docs/superpowers/specs/2026-11-10-module-capability-gating-design.md`). Blueprint'in her `requirements`
satırı, `|` ile birleşen yetenek türü ya da grup anahtarlarıdır (`messaging`,
`mailbox|sms_line|whatsapp_cloud`); hepsi karşılanmalıdır, satır içindeki herhangi biri yeter. Ayrıştırılamayan
satır kilitlemeyen bir nottur. Bir satırı yalnız `verified` ya da `unreachable` durumdaki yetenek karşılar
(`declared` ve `retired` sayılmaz). Yerleşik gereksinimler: Gelen kutusu `messaging|social_account` (şikâyet, kriz, hazır cevap ve eski konuşmalar hesapsız da açılır: `gate::NEEDS_NO_ACCOUNT`), Sosyal medya yönetimi
`social_account`, Reklam yönetimi `ads`, Kampanyalar `mailbox|sms_line|whatsapp_cloud`, Aramalar `telephony`;
Strateji, İçerik oluşturma, Materyal kütüphanesi, Kişiler ve Aday havuzu hiçbir şey beklemez.

`GET /api/workspace/modules` (ve `jeeta_modules_list`) her modül için `availability: {ready, missing}` döner.
`check_gate`, alan durumu ve strateji denetiminden sonra `inbox.*` (kişi kayıtları `inbox.people.*` hariç),
her `studio.*` işleminin kendi modülü, `outreach.*` ve `calls.*` (ses köprüsünün `calls.bridge.*` satırları
hariç) için modülün hazır olmasını ister; değilse panel ve MCP aynı
`409 CAPABILITY_REQUIRED` cevabını verir. Kilit hiçbir zaman şunları durdurmaz: kişi silme, izin ve engelleme
kayıtları, stüdyo freni, kampanyayı duraklatma/durdurma, aramayı bitirme/aktarma (`jt_app::gate::CAPABILITY_EXEMPT`).
Webhook'lar, gelen olay işleme ve zamanlanmış işler kapıdan geçmez.

**İlk adımlar.** `GET /api/workspace/guide` (ve `jeeta_modules_guide`) kurulu her modülün ilk adımlarını döner:
`steps` (`key`, `done`), sıradaki `next` (`null`: bitti), `closed` (kişi adımları atladı) ve `yours` (bu üye
yapabilir mi). Adımlar `usecases::guide` içindeki `PATHS` tablosundadır; bir adımın yapıldığı modülün kendi
kayıtlarından okunur (`GuideFacts`), elle işaretlenmez. `PUT /api/workspace/guide/{module_id}` (yalnız panel)
`{closed}` ile modülü adımsız açar. Panelde her modülün soruları `panel/src/pages/guide` altındadır.
`POST /api/content/own` (`content.own_make`, yalnız panel) kişinin kendi metni ve dosyalarıyla içeriği tek seferde bitirir.

Strateji kayıtlı bir istişareyle kurulur; ajan ya da panel aynı adımları izler (`jeeta_strategy_get`
açıklaması ajana bu sırayı söyler):

| Adım | Panel | MCP aracı | İzin |
|---|---|---|---|
| Okuma (onaylı sürüm, taslak, eksikler) | `GET /api/strategy` | `jeeta_strategy_get` | `workspace.read` |
| İstişareyi açma | `POST /api/strategy/consultation` | `jeeta_strategy_start_consultation` | `team.manage` |
| Soru, cevap, varsayım, not | `POST /api/strategy/consultation/entries` | `jeeta_strategy_record` | `team.manage` |
| Bölüm yazma | `PUT /api/strategy/draft/sections/{section_key}` | `jeeta_strategy_write_section` | `team.manage` |
| Hipotezler | `PUT /api/strategy/draft/hypotheses` | `jeeta_strategy_set_hypotheses` | `team.manage` |
| Onaya sunma | `POST /api/strategy/draft/submit` | `jeeta_strategy_submit` | `team.manage` |
| Onaylama (gövde `{"version_id": …, "submitted_at": …}`: taslak okunduğu gibi) | `POST /api/strategy/draft/approve` | `jeeta_strategy_approve` | sahip ya da yönetici + `team.manage` |
| Arşivleme (gövde `{"version_id": …, "confirm": true}`; yanıt iki kapıda da `200 {"version_id": …, "archived": true}`) | `POST /api/strategy/archive` | `jeeta_strategy_archive` | sahip ya da yönetici + `team.manage` |
| Sürümler | `GET /api/strategy/versions` | `jeeta_strategy_list_versions` | `workspace.read` |
| İstişare kaydı (`limit`, `before_at` + `before_id`) | `GET /api/strategy/versions/{version_id}/consultation` | `jeeta_strategy_consultation` | `workspace.read` |

Bilgi bankası (tasarım `docs/superpowers/specs/2026-11-19-paylasimlar-ve-bilgi-bankasi-design.md` §4)
sahibin kendi sözleridir ve hemen geçerlidir: taslak, sunma ya da onay yoktur. İç çerçeveyi (onaylı
strateji sürümü) sistem uygular: ilk kart metni yeni bir alanda çerçeveyi kurar, Kurallar'daki reklam
ve ücretli mesaj sınırları çerçevenin şeritlerine yansır, `knowledge_settle` işi her 10 dakikada
çerçeveyi bilgi bankasına göre düzeltir. Eski istişare araçları rutinler taşınana kadar çalışır; onları
kullanan bir onay bilgi bankasını eşitler, onaylı sürümü arşivlemek ise kurulmuş bir alanda
`CONFLICT use_brake` ile reddedilir. Panelin `/api/strategy` yazma yolları (istişare, kayıt, bölüm,
hipotezler, sunma, onay, arşiv) bilgi bankası kurulmuş bir alanda `409 CONFLICT`,
`details.reason = "use_knowledge_base"` döner: o sayfanın yerini Bilgi bankası aldı; okuma yolları
çalışır. Bilgi bankasına PDF de eklenebilir (`studio.file_upload`, en çok 20 MB); PDF hiçbir zaman
materyal olmaz (`material_add` `422 VALIDATION file_not_media`) ve paylaşılmaz.

| Adım | Panel | MCP aracı | İzin |
|---|---|---|---|
| Okuma (ilk okuma alanı kurar) | `GET /api/knowledge` | `jeeta_strategy_knowledge_get` | `workspace.read` |
| Kart ekleme (`201`) | `POST /api/knowledge/cards` | — | `team.manage`, kişi kendisi |
| Kart düzenleme (`expected_revision`) | `PATCH /api/knowledge/cards/{card_id}` | — | `team.manage`, kişi kendisi |
| Kart kaldırma ya da geri getirme | `POST /api/knowledge/cards/{card_id}/archive` | — | `team.manage`, kişi kendisi |
| Kart geçmişi (`before`) | `GET /api/knowledge/cards/{card_id}/history` | — | `team.manage` |
| Kurallar (yasaklar, reklam bütçesi, ücretli mesaj sınırı, onay) | `PUT /api/knowledge/rules` | — | `team.manage`, sınırlar için `budget.manage`, onayı gevşetmek için sahip ya da yönetici |
| Hedefler | `PUT /api/knowledge/goals` | — | `team.manage` |
| Bir hesabın onayı | `POST /api/knowledge/post-approval` | — | `social.manage` ya da `team.manage`; kaldırmak için sahip ya da yönetici |
| Ajanlara not (`201`, `request_key` ile tekrarı aynı notu döndürür) | `POST /api/knowledge/notes` | — | `team.manage`, kişi kendisi |
| Notu geri alma | `POST /api/knowledge/notes/{note_id}/withdraw` | — | notu yazan, sahip ya da yönetici |
| Öneriyi ekleme / geçme | `POST /api/knowledge/proposals/{proposal_id}/accept`, `…/skip` | — | `team.manage`, kişi kendisi |
| Türetmeyi çerçeveye uygulama (`request_key` ile tekrar) | — | `jeeta_strategy_frame_apply` | bölüm başına `content.work`, `prospects.work`, `ads.work`; yalnız ajan |
| Notu alma, dosyalama, bırakma | — | `jeeta_strategy_note_claim`, `note_file`, `note_release` | herhangi bir iş izni; yalnız ajan |
| Öneri (`request_key` ile tekrar) | — | `jeeta_strategy_proposal_create` | herhangi bir iş izni; yalnız ajan |

Eksikleri olan bir taslak onaya sunulamaz: `422 VALIDATION`, `details.gaps` her eksiği alan yoluyla sayar.
Bir bölüm yazılırken bilinmeyen bir alan, `lane` ya da `period`'u olmayan bir bütçe şeridi ve sınırını aşan
bir metin de `422 VALIDATION` ile reddedilir: kimlik alanları, kanal gerekçesi, segment açıklaması ve hedef en
çok 2.000; adlar, anahtarlar, kanallar, KPI hedefleri ve para birimi en çok 200; her yasak en çok 500
karakter. Saklanmış bir sürüm okunurken bunların hiçbiri uygulanmaz (eksik şerit `organic`, eksik dönem
`monthly` okunur).

**Onayda varsayımlar listelenir ve onay taslağı adlandırır.** Bir taslağın yanıtı (`VersionOut`), istişarede
cevap alınmadan konan varsayımları (`assumptions`: `assumption` türündeki kayıtlar, en yenisi başta) taşır;
onaylı ve arşivlenmiş sürümlerde bu liste boştur. Panel onaylamadan önce bir onay penceresi açar: varsayımları
ve yürürlüğe girecek hipotez sayısını gösterir, istek ancak orada onaylanınca gider. Onay, taslağı okunduğu
gibi adlandırır (`version_id` ve `submitted_at`, `GET /api/strategy`'nin ya da `jeeta_work_pending`'in
verdiği hâliyle); kilitler alındıktan sonra taslak başka bir sürümse ya da o arada yeniden sunulmuşsa
`409 {"code":"CONFLICT","message":"the draft changed since you read it","details":{"version_id": …,
"submitted_at": …}}` döner (ayrıntılar taslağın şimdiki hâlidir) ve hiçbir şey değişmez.
Arşivleme yalnızca adı verilen onaylı sürümü arşivler (başka bir sürüm yürürlükteyse `409`) ve kapıyı
yeniden kapatır. Bir anahtarın kapsamları her zaman daraltır: `team.manage` taşımayan bir sahip anahtarı
istişareyi yürütemez, onaylayamaz ve arşivleyemez. Stratejinin kanalları kabiliyet kaydından okunur
(bkz. [Kabiliyetler](#kabiliyetler)): bir kanal `any` ya da alanın emekliye ayrılmamış bir kabiliyetinin
türüyse (`phone`, `mailbox`, `instagram` …) onaylanabilir; bir kanalın daraltıldığı grup (`group_id`) alanın
bir kabiliyet grubu olmalıdır; bir hipotezin kanalı stratejinin seçtiği kanallardan biri ya da `any`
olmalıdır. Strateji, alan ödeme beklerken de hazırlanıp onaylanabilir (`strategy.*` alan `pending_payment`
iken durum denetiminden muaftır); askıya alınmış bir alanda strateji araçları da `WORKSPACE_INACTIVE` alır
(bkz. [Kayıt](#kayıt)).

**Ajan için istişare protokolü.** İstişare sohbette ajanla sahip arasında geçer; sistem onu yapılandırır
ve kaydeder. Ajan şu sırayı izler:

1. `jeeta_work_pending` bir `consult_strategy` işi gösterir (strateji yok ya da taslak açık).
2. `jeeta_strategy_get`: onaylı sürümü, açık taslağı ve taslağın eksiklerini (`gaps`) okur.
3. `jeeta_strategy_start_consultation`: taslak açar; onaylı bir sürüm varsa taslak onun kopyasıdır ve her
   hipotezi korur. Açık bir taslak varsa onu döndürür, yeniden açmaz.
4. Sahibe açık soruları sohbette sorar ve her soruyu, cevabı, cevapsız koyduğu varsayımı ve notu
   `jeeta_strategy_record` ile yazar (`kind`: `question`, `answer`, `assumption`, `note`; isteğe bağlı
   `section_key`). Metin günlüğe değil istişare kaydına girer. Onaya sunulmuş bir taslağa yazılan varsayım
   sunumu geri çeker (onay varsayımları sahibe okur; günlükte `strategy.submission_withdrawn`); ajan
   taslağı yeniden sunar.
5. `jeeta_strategy_write_section` ile her bölümü bütünüyle yazar: `identity`, `audience`, `channels`,
   `goals`, `budget_frame`, `prohibitions`, `cadence`, `paid_enabled`. Yanıt kalan eksikleri gösterir;
   eksikler yazmayı engellemez.
6. `jeeta_strategy_set_hypotheses` ile hipotezleri yazar: tutulan hipotez kimliğiyle verilir, yenisi
   kimliksiz (ya da `id: null`); onaylı sürümde olup listede olmayan emekliye ayrılır.
7. `jeeta_strategy_submit`: eksik kalmadıysa taslak onaya sunulur; kalmışsa `VALIDATION` ve
   `details.gaps` döner, ajan 4–6'ya döner.
8. Onay sahibin ya da yöneticinin işidir. Ajan önce taslağın varsayımlarını (`jeeta_strategy_get` →
   `draft.assumptions`) sahibe okur; sahip panelde onaylar ya da sohbette onayladığını söyler ve ajan,
   sahibin ya da yöneticinin `team.manage` taşıyan anahtarıyla, okuduğu taslağın `version_id` ve
   `submitted_at` değerleriyle `jeeta_strategy_approve` çağırır (ek kod istenmez; taslak o arada değiştiyse
   `CONFLICT` döner ve ajan yeniden okur). `jeeta_work_pending` artık `{"approved": {"number": …}}` okur.

## Kabiliyetler

Kabiliyet, alanın eylemde bulunabildiği her şeydir: bir hesap, bir cihaz, bir ajan bağlantısı, bilgisayar
erişimi ya da üçüncü taraf bir araç. Türler, on grupta 52 anahtarlık kapalı bir listedir; listede olmayan
bir tür `422 VALIDATION` alır, `third_party` içindeki `other` türü ise aracın adını `key_detail` alanında
ister (`[a-z0-9_-]`, 2–40 karakter). Aynı türden birden çok kabiliyet olabilir (iki SMS hattı, iki ajan
bağlantısı); aynı dış hesap (tür ve `external_id`) ise emekliye ayrılmamış tek bir kabiliyette durur.
Kabiliyet araçları strateji kapısından muaftır (istişare alanın neye sahip olduğunu bilmek ister), çalışma
alanı durumu denetiminden muaf değildir.

| Grup (ulaşım yolu) | Türler (anahtar: paneldeki ad) |
|---|---|
| `social_account` Sosyal hesaplar (bağlayıcı) | `instagram`: Instagram, `facebook_page`: Facebook sayfası, `x`: X, `linkedin_page`: LinkedIn sayfası, `linkedin_member`: LinkedIn kişisel hesap, `tiktok`: TikTok, `pinterest`: Pinterest, `youtube`: YouTube, `google_business`: Google İşletme Profili |
| `messaging` Mesajlaşma (bağlayıcı) | `whatsapp_cloud`: WhatsApp Business, `instagram_dm`: Instagram mesajları, `messenger`: Messenger, `sms_line`: SMS hattı, `mailbox`: E-posta kutusu, `webchat`: Web sohbeti |
| `telephony` Telefon (bağlayıcı; ses köprüsü cihaz gibi) | `netgsm_pbx`: NetGSM santrali, `voice_bridge`: Ses köprüsü |
| `community` Topluluk (bağlayıcı) | `discord`: Discord, `reddit`: Reddit, `review_google`: Google yorumları, `review_facebook`: Facebook yorumları |
| `ads` Reklam (bağlayıcı) | `meta_ads`: Meta reklamları, `tiktok_ads`: TikTok reklamları, `linkedin_ads`: LinkedIn reklamları, `google_ads`: Google reklamları, `x_ads`: X reklamları |
| `calendar` Takvim (bağlayıcı) | `google_calendar`: Google Takvim, `outlook_calendar`: Outlook takvimi |
| `device` Cihazlar (cihaz) | `phone`: Telefon, `computer`: Bilgisayar, `printer`: Yazıcı, `printer_3d`: 3B yazıcı, `audio_io`: Ses giriş/çıkışı, `camera`: Kamera, `screen`: Ekran, `scanner`: Belge tarayıcı, `usb_storage`: USB bellek |
| `agent_connection` Ajan bağlantıları (ajan) | `claude_code`: Komut satırı kod ajanı, `codex`: Kod ajanı, `claude_ai`: Web sohbet asistanı, `other_agent`: Başka bir ajan |
| `computer_access` Bilgisayar erişimi (ajan) | `filesystem_root`: Dosya sistemi, `browser_profile`: Tarayıcı profili, `shell`: Kabuk, `adb`: Android hata ayıklama köprüsü, `screen_control`: Ekran denetimi |
| `third_party` Üçüncü taraf araçlar (ajan) | `notion`: Notion, `slack`: Slack, `gmail`: Gmail, `apify`: Apify, `firecrawl`: Firecrawl, `other`: Başka bir araç (`key_detail` ile) |

**Ajan kendi ellerini nasıl bildirir.** Ajan, kendi tuttuğu bir cihazı (`phone`, `printer` …) ya da
erişimi (`shell`, `adb`, `browser_profile` …) `jeeta_capability_declare` ile bildirir; kabiliyet
`declared` durumunda başlar. Sonra `jeeta_capability_verify` ile kanıtını verir: ne çalıştırdığı ya da
ne gördüğü (`evidence.text`) ve isteğe bağlı dayanaklar (`evidence.refs`: seri numarası, dosya ya da ekran
görüntüsü kimliği). Kanıt ajanın beyanı olarak kaydedilir, sistem onu denetlemez; doğrulama, politikanın
`verify_max_age_days` süresi (varsayılan 30 gün) dolunca `stale` okunur ve ajan yeniden doğrular.
Bildirilen kabiliyet onu bildiren ajan bağlantısını saklar (`declared_by_connection`; bir kişi bildirdiyse
`null`). Bir ajan bir ajan ya da cihaz kabiliyetini yalnızca `workspace.read` ile ancak **kendi bağlantısı
bildirdiyse** doğrulayabilir; başka bir bağlantının ya da bir kişinin bildirdiğini doğrulamak için
`capabilities.manage` ister (yoksa `403`, `details.permission = "capabilities.manage"`). Panelde bir kişi her
zaman `capabilities.manage` ister. Bağlantı, anahtar ve istemci adı ile sürümüne bağlıdır: istemcinin sürümü
değişince yeni bir bağlantı açılır. Bağlayıcıyla (connector) ulaşılan hesaplar (`mailbox`, `instagram`, reklam
hesapları …) bir beyanla doğrulanamaz (`409`), kendi yoklamalarıyla (probe) doğrulanır (bkz.
[Bağlayıcılar](#bağlayıcılar)). Bir bağlayıcının ulaşacağı adresler `connector_public.hosts` alanında bildirilir ve yalnızca genel
(public) adresler kabul edilir. Emekliye ayrılan bir kabiliyetin mühürlü kimlik bilgileri aynı işlemde
silinir. `connector_public` hiçbir sır taşımaz: sır gibi görünen bir anahtar adı,
her derinlikte, `422 VALIDATION` alır; bu, günlüğün maskeleme listesindeki adlar (`password`, `token`,
`api_key`, `plaintext` …) ile adında büyük/küçük harf ayırmadan `pass`, `secret`, `token`, `key`, `auth` ya
da `credential` geçen her addır (`token_count`, `author` da reddedilir).

**Çıkış (egress) denetimi.** Bir adres iki anda denetlenir. Bildirildiği an yalnızca metniyle (IP adresi
yazımları ve yalnız özel ağların çözdüğü ad kalıpları); bağlanırken de DNS koruması, adın çözüldüğü
adresleri aynı bloklara göre süzer: genel olmayan her adres atılır (özel ağlar, geri döngü, bağlantı-yerel,
CGNAT gibi blokların tek ve eksiksiz listesi `jt_outbound::validate_public_host` belgesindedir; iki denetim
aynı kodu kullanır); geriye adres kalmazsa ya da ad çözülmezse istek hiçbir soket açılmadan düşer
(DNS korumasının reddi `HOST_NOT_ALLOWED`, `details.reason = "no_public_address"`). Koruma sağlayıcıların sabit
adreslerine de uygulanır; böylece genel görünen bir ad özel bir adrese çözülse (DNS yeniden bağlama) bile
ona ulaşılmaz. HTTP dışındaki bağlantılar (M2'nin SMTP/IMAP soketleri) aynı denetimi
`jt_outbound::resolve_public` ile paylaşır. Kiracı adresleri bellekte tutulur;
`jt_outbound::rebuild_tenant_hosts` onları kabiliyet kayıtlarından (emekliye ayrılmamış bağlayıcı
kabiliyetlerinin `connector_public.hosts` alanı) yeniden kurar; `jeeta serve` ve `jeeta mcp-stdio` bunu
her açılışta, istek almadan önce yapar.
Yalnızca `https` kabul edilir; tek istisna bir sağlayıcı kısıtıdır: NetGSM Netsantral'in tıkla-ara ucu
yalnız düz `http` sunar, bu yüzden `crmsntrl.netgsm.com.tr:9111` yalnızca `netgsm` bağlayıcısının kapsamında
düz `http` ile çağrılır. Testler için `jt_outbound`'un `test-loopback` özelliği (feature), bu makinedeki
sahte sunuculara (`127.0.0.1`) düz `http` ile ulaşmayı ve onları bir bağlayıcının sabit adreslerine
eklemeyi (`Egress::with_test_hosts`) açar; yalnız `[dev-dependencies]` bölümleri açabilir, `bin/jeeta` hiç
açmaz.

| Adım | Panel | MCP aracı | İzin |
|---|---|---|---|
| Liste (`group`, `kind`, `status`, `group_id` süzgeçleri) | `GET /api/capabilities` | `jeeta_capability_list` | `workspace.read` |
| Okuma | `GET /api/capabilities/{capability_id}` | `jeeta_capability_get` | `workspace.read` |
| Bildirme | `POST /api/capabilities` | `jeeta_capability_declare` | `capabilities.manage` |
| Düzenleme (`{"name"?, "description"?, "external_id"?}`, en az biri; yanıt: kabiliyet ve `verification_reset`) | `PATCH /api/capabilities/{capability_id}` | `jeeta_capability_update` | `capabilities.manage` |
| Doğrulama (gövde `{"evidence": {"text": …, "refs": […]}}`) | `POST /api/capabilities/{capability_id}/verify` | `jeeta_capability_verify` | ajan: kendi bağlantısının bildirdiğine `workspace.read`, başkasınınkine `capabilities.manage`; kişi: `capabilities.manage` |
| Ulaşılamaz işaretleme (`{"reason": …}`) | `POST /api/capabilities/{capability_id}/unreachable` | `jeeta_capability_mark_unreachable` | `capabilities.manage` |
| Politika (gövde politikanın kendisi) | `PUT /api/capabilities/{capability_id}/policy` | `jeeta_capability_set_policy` | `capabilities.manage` |
| Emekliye ayırma (`{"confirm": true}`) | `POST /api/capabilities/{capability_id}/retire` | `jeeta_capability_retire` | `capabilities.manage` |
| Bütçe kalemine bağlama | `POST /api/capabilities/{capability_id}/budget-links` | `jeeta_capability_link_budget` | `capabilities.manage` |
| Bağı kaldırma (yanıt: kabiliyetin kendisi) | `DELETE /api/capabilities/{capability_id}/budget-links/{budget_item_id}` | `jeeta_capability_unlink_budget` | `capabilities.manage` |
| Gruplar | `GET /api/capability-groups` | `jeeta_capability_groups_list` | `workspace.read` |
| Grup açma, adlandırma | `POST /api/capability-groups`, `PATCH /api/capability-groups/{group_id}` | `jeeta_capability_groups_create`, `groups_rename` | `capabilities.manage` |
| Grup silme (yanıt: `{"group_id": …, "deleted": true}`; onaylı sürüm ya da açık taslak bir kanalı ona daraltmışsa `409`, `details.version_ids`) | `DELETE /api/capability-groups/{group_id}` | `jeeta_capability_groups_delete` | `capabilities.manage` |
| Grup üyeliği (yanıt: grubun kendisi) | `POST /api/capability-groups/{group_id}/members`, `DELETE …/members/{capability_id}` | `jeeta_capability_groups_add_member`, `groups_remove_member` | `capabilities.manage` |
| Bütçe kalemleri | `GET /api/budget/items` | `jeeta_budget_items_list` | `workspace.read` |
| Bütçe kalemi açma | `POST /api/budget/items` | `jeeta_budget_items_create` | `budget.manage` |
| Bütçe kalemi düzenleme (`{"name"?, "cap"?, "period"?}`, en az biri) | `PATCH /api/budget/items/{budget_item_id}` | `jeeta_budget_items_update` | `budget.manage` |
| Bütçe kalemini emekliye ayırma (`{"confirm": true}`) | `POST /api/budget/items/{budget_item_id}/retire` | `jeeta_budget_items_retire` | `budget.manage` |
| Harcama bildirme (`{"amount": …, "reference": …}`) | `POST /api/budget/items/{budget_item_id}/spend` | `jeeta_budget_spend_record` | `workspace.read` |
| Harcamalar (`limit`, `before_at` + `before_id`) | `GET /api/budget/items/{budget_item_id}/spend` | `jeeta_budget_spend_list` | `workspace.read` |

Her değişiklik iki kapıda da aynı yanıtı verir: panel rotası, `DELETE` rotaları dahil, ikiz MCP aracının
döndürdüğü JSON'u döndürür (açma `201`, gerisi `200`). Panelde sorgu parametresi alan her liste ve sayfa
ucu (`GET /api/ledger`, `GET /api/capabilities`, `GET /api/budget/items/{budget_item_id}/spend`,
`GET /api/strategy/versions/{version_id}/consultation`) tanımadığı bir parametreyi yok saymaz,
`422 VALIDATION` ile reddeder.

Bütçe kalemleri alanın kendi parası ve tavanlarıdır (sistemin kredisi değil). Kalemin birimi türüne uyar:
nakit, reklam ve SMS bütçesi bir para birimiyle (en küçük biriminde, ör. kuruş), ajan kotası ve sarf
malzeme bir sayı birimiyle, ajan çalışma saati dakikayla; uymayan `422 VALIDATION`
(`details.reason = "unit_mismatch"`). Bir kabiliyet yalnızca türüne uyan kaleme bağlanır (reklam
hesabı reklam bütçesine ya da nakde, SMS hattı SMS bütçesine ya da nakde, ajan bağlantısı ajan kotasına ya
da çalışma saatine, yazıcılar sarf malzemeye ya da nakde, gerisi nakde). Harcama tavanı aşsa da kaydedilir
ve `budget.over_cap` kaydıyla işaretlenir; bağlayıcıların harcamasında tavan M3'te sert sınır olur.

**Düzenleme.** Bir kabiliyetin adı, açıklaması ve dış hesap kimliği (`external_id`) bildirimdeki
kurallarla değiştirilir: bildirimde, düzenlemede ve kimlik bilgisi girişinde üçü de kırpılır, boş kalan
ad ya da dış kimlik ve denetim karakteri (satır sonu …) taşıyan dış kimlik `422 VALIDATION`
(sağlayıcının yoklamada bildirdiği hesap kimliği ise olduğu gibi karşılaştırılır); verilmeyen alan
olduğu gibi kalır, hiçbir alan vermeyen düzenleme `422 VALIDATION` (`details.fields`). Türü, ulaşılma
yolu, bağlayıcı ayarları (`connector_public`) ve politikası bu yolla değişmez; gövdede başka bir alan
`422`. Türünün başka bir canlı kabiliyetinin tuttuğu hesap `409 CONFLICT` (`details.kind_key`,
`details.external_id`). Bağlayıcıyla ulaşılan bir kabiliyetin hesabı değişirse eski hesabı kanıtlayan
hiçbir şey yenisini kanıtlamaz: kabiliyet yeniden `declared` okunur, doğrulama zamanı ve kanıtı silinir,
mühürlü kimlik bilgileri düşer ve yanıt `verification_reset: true` taşır; eski hesabı anlatan genel
bilgiler de gider (son yoklama `health`, yoklama bilgileri `facts`, OAuth varlığı `asset`, `account`,
düşen kimlik bilgisinin `access` bilgileri), `provider` ve `hosts` kalır. Bağlayıcı sağlığı
(`connector.health`) son yoklamayı `connector_public.health` alanından okur, böylece yeni bağ hiç
yoklanmamış görünür. Hesap yeniden bağlanır, sonra yoklanır. Bir ajan ya da cihaz kabiliyetinin kimliği
değişince doğrulaması kalır. Günlük kaydı `capability.update` değişen alanların adlarını (`fields`),
değiştiyse yeni adı ve dış kimliği, hesap değişimi doğrulamayı sıfırladıysa `rebind: true` taşır;
açıklamanın metnini asla. Bağlayıcıların yazdığı `connector_public` anahtarları (`access`, `account`,
`asset`, `facts`, `health`, `provider`, `reconnect_required`) bildirimde reddedilir (`422 VALIDATION`,
"reserved public key", `details.gaps`); `hosts` bildirilebilir, bağlayıcı kendi adreslerini ona ekler.

Bir bütçe kaleminin adı, tavanı ve dönemi değiştirilir; türü ve birimi değişmez (gövdede `kind` ya da `unit`
`422`). Dönemde harcanandan düşük bir tavan kabul edilir: harcama kayıtlı kalır, kalem tavanı aşmış okunur.
Günlük kaydı `budget.items.update` değişen alanları ve önceki değerlerini (`previous`) taşır. Bir kalemi
emekliye ayırmak (`confirm: true` ister) kesindir: bütün bağları aynı işlemde kalkar (`budget.items.retire`,
`links_removed`), harcama geçmişi kalır, listede `retired_at` ile görünmeye devam eder; artık bir kabiliyete
bağlanamaz, harcama almaz ve düzenlenemez (`409 CONFLICT`, "budget item is retired").

Emekliye ayırma kesindir: kabiliyet gruplarından ve bütçe kalemlerinden aynı işlemde çıkar, kaydı kalır;
emekliye ayrılmış bir kabiliyet artık düzenlenemez, doğrulanamaz, ulaşılamaz işaretlenemez, bir gruba
eklenemez, bir kaleme bağlanamaz ve politikası değişmez (`409 CONFLICT`, "capability is retired"). Politikanın çalışma
saatleri yarı açık bir aralıktır: `from` 0–23, `to` 1–24 (`24` gün sonundaki gece yarısı; `18`–`24`
akşam, `0`–`24` bütün gün), `from < to`; gece yarısını aşan bir pencere iki günün pencereleri olarak
yazılır.

Sistem rollerinin izinleri:

| İzin | Sahip | Yönetici | Temsilci |
|---|---|---|---|
| `workspace.read` | ✓ | ✓ | ✓ |
| `team.manage` | ✓ | ✓ | — |
| `api_keys.manage` | ✓ | ✓ | — |
| `ledger.read` | ✓ | ✓ | — |
| `capabilities.manage` (kabiliyetleri ve grupları değiştirme) | ✓ | ✓ | — |
| `budget.manage` (bütçe kalemi açma, düzenleme, emekliye ayırma) | ✓ | ✓ | — |
| `inbox.work` (gelen kutusunda çalışma) | ✓ | ✓ | ✓ |
| `inbox.manage` (kayıp nedenleri ve yetkili yolculuk işlemleri) | ✓ | ✓ | — |
| `materials.work` (materyal kütüphanesinde çalışma) | ✓ | ✓ | — |
| `content.work` (içerik oluşturmada çalışma) | ✓ | ✓ | — |
| `content.manage` (üretim alanı açma ve değiştirme) | ✓ | ✓ | — |
| `social.work` (sosyal medya yönetiminde çalışma) | ✓ | ✓ | — |
| `social.manage` (paylaşımı planlama kararları, TikTok paylaşım ekranı) | ✓ | ✓ | — |
| `ads.work` (reklam yönetiminde çalışma) | ✓ | ✓ | — |
| `ads.manage` (bütçe hamlesi ve reklam kararları) | ✓ | ✓ | — |
| `calls.work` (arama yapma ve görüşme kaydını görme) | ✓ | ✓ | ✓ |
| `calls.manage` (arama politikasını yönetme, görüşmenin numarasını görme) | ✓ | ✓ | — |
| `calls.bridge` (ses köprüsü olarak çalışma; yalnızca köprünün anahtarı) | ✓ | ✓ | — |
| `devices.work` (telefonları kullanma) | ✓ | ✓ | — |
| `devices.bridge` (cihaz köprüsü olarak çalışma; yalnızca köprünün anahtarı) | ✓ | ✓ | — |
| `prospects.work` (aday havuzunda çalışma) | ✓ | ✓ | — |
| `prospects.manage` (aday havuzunu yönetme: yeniden açma, iletişim yasağını kaldırma, silme, saklama süreleri) | ✓ | ✓ | — |
| `outreach.work` (e-posta kampanyalarında çalışma) | ✓ | ✓ | — |
| `outreach.manage` (kampanyaları onaylama, iptal etme, ayarlar; işletme alıcısı dayanağını yalnızca sahip, avukat onayıyla, kanal kanal açar) | ✓ | ✓ | — |
| `person.relay` (insanın sohbette verdiği kararı onun adına uygulama; bkz. ADR 0003) | ✓ | ✓ | ✓ |
| `design.work` (tasarım modülünde çalışma: parça kaydetme, yeniden kontrol, atölyeye gönderme) | ✓ | ✓ | — |

`calls.bridge` ve `devices.bridge` bir köprünün API anahtarının izinleridir; sahip ve yönetici onları o anahtarı
verebilmek için taşır.

`capabilities.manage` ve `budget.manage` M1a ile geldi. Yeni bir alanın sahip ve yönetici rolleri onları
açılışta alır; M1a'dan önce açılmış alanlarınkine `0004_role_permissions_backfill` göçü ekler (bkz.
[Göçler](#göçler)). Özel rollere kendiliğinden eklenmezler: bir özel role sahibi ya da yöneticisi verir.

Bir API anahtarının kapsamları sahibinin izinlerini daraltır: yalnızca `workspace.read` taşıyan bir anahtarla
ajan okur, kendi bağlantısının bildirdiği kabiliyeti doğrular ve harcama bildirir, ama bildiremez,
gruplayamaz, başkasının bildirdiğini doğrulayamaz ve kalem açamaz.

Grup adları alan içinde büyük/küçük harf ayırmadan tektir ("Marka A" ile "marka a" aynı addır); kullanım
durumu bunu yazmadan önce denetler, veritabanı da `capability_groups_name_ci` dizini ile (`lower(name)`)
zorlar: dizine takılan bir yazma da `409 CONFLICT` alır.

## Bağlayıcılar

Meta (Facebook sayfası, Instagram, WhatsApp Business, Messenger, Meta reklamları, Facebook yorumları), NetGSM
(SMS hattı, santral) ve X hesapları bağlayıcıyla ulaşılan kabiliyetlerdir; ajanın beyanıyla değil, sistemin
kendi yoklamasıyla (probe) doğrulanırlar. Bağlantı araçları strateji kapısından muaftır (istişare bağlı
hesapları bilmek ister), çalışma alanı durumu denetiminden muaf değildir: ödeme bekleyen ya da askıya
alınmış bir alan hesap bağlamaz (`423 WORKSPACE_INACTIVE`).

**İki giriş yolu.** Meta ve X hesapları platformun sağlayıcı uygulamalarına OAuth ile bağlanır; NetGSM
hatları (ve bir Meta jetonu, panelde "Gelişmiş" altında) elle girilen kimlik bilgileriyle. X'in elle giriş
yolu yoktur. Bir OAuth akışı şöyle yürür:

1. Sahip panelde (ya da ajan `jeeta_connector_start_oauth` ile) akışı başlatır; yanıt sağlayıcının
   `authorize_url`'idir. Ajan bu adresi sahibe iletir (yanıtın `handoff` cümlesi bunu söyler); akışı
   tamamlayamaz.
2. Sahip kendi tarayıcısında sağlayıcıda oturum açar; sağlayıcı tarayıcıyı panelin sayfasına,
   `{genel adres}/oauth/callback/{uygulama}?state=…&code=…` adresine geri gönderir (yönlendirme adresi
   API değil, paneldir). `{uygulama}` akışın oturum açtığı platform uygulamasıdır: `meta` (Facebook
   Login: `instagram` dışındaki bütün Meta türleri), `instagram` (Instagram Login: `instagram` türü) ya da
   `x`. Kod değişiminde de aynı adres gönderilir; her uygulama kendi adresini kaydeder (bkz.
   [Sağlayıcı uygulamaları](#sağlayıcı-uygulamaları)).
3. Sayfa `state` ve `code`'u okur ve geri dönüş rotasını aynı uygulama adıyla
   (`GET /api/connectors/oauth/callback/{meta|instagram|x}`) kendisi çağırır. Bu istek aynı sitedendir, bu
   yüzden `SameSite=Strict` oturum çerezini taşır (sağlayıcının siteler arası yönlendirmesi taşımazdı). Rota
   oturum ister (`401`), alanın etkin olmasını ister (`423`); durum (`state`) bu alan ve bu adın sağlayıcısı
   için imzalanmış, on dakikadan eski olmayan ve kullanılmamış olmalı, akış da bu adın uygulamasıyla
   başlamış olmalıdır (Instagram Login akışı `meta`'ya, Facebook Login akışı `instagram`'a dönemez), değilse
   nedeni ne olursa olsun `403 FORBIDDEN` ve sağlayıcıya hiç gidilmez. Başka bir ad `422`'dir. Sorgu yalnız
   `state` ve `code` alır. Yanıt, hesabın ulaştığı varlıklardır (tür, ad, dış kimlik, genel bilgiler; hiçbir
   jeton), `Cache-Control: no-store` ile.
4. Sahip panelde bağlanacak varlıkları işaretler; onay (`POST /api/connectors/oauth/{pending_id}/confirm`,
   gövde `{"selected": [dış kimlikler]}`) her birini bir kabiliyete çevirir, kimlik bilgisini mühürler ve
   yoklar. Akış onaydan sonra silinir.

**Bir kabiliyete bağlı akış.** Yeniden bağlama (`reconnect`) akışı bir kabiliyete bağlıdır: hesabı belli
bir kabiliyet için geri dönüş yalnızca o hesabı sunar ve onay kimlik bilgisini yeniler; hiç bağlanmamış
(`declared`) ve hesap kimliği taşımayan bir kabiliyet için ise geri dönüş sağlayıcının bütün varlıklarını
sunar. Onayda **ilk seçilen** (seçim sırasıyla) ve kabiliyetin türünden olan varlık o kabiliyet olur
(hesabı ona bağlanır, kimlik bilgisi mühürlenir; adı sahibin verdiği ad kalır), kalan seçilenler yeni
kabiliyetler olur; böylece önceden bildirilmiş bir kabiliyet yetim kalmaz. Türünden olmayan bir ilk seçim
`422` (`selected`), başka bir canlı kabiliyetin tuttuğu hesap `409 CONFLICT`'tır ve hiçbir şey yazılmaz.
Günlük kaydı `connector.connected` bağlanan kabiliyet için `bound: true`, yenilenen için
`reconnected: true` taşır. Panelde `declared` bir Meta ya da X kabiliyetinin **Bağla** düğmesi bu yolu
kullanır.

Panelde hesaplar **Hesap bağla** sayfasından (`/connect`) bağlanır: Meta türleri "Meta", NetGSM türleri
"NetGSM" başlığı altında, X ayrı; Meta ve X için sağlayıcıda oturum açılır, NetGSM için kimlik bilgisi formu
doldurulur (parola alanları gizlidir, değerler hiçbir önbellekte tutulmaz ve kayıttan sonra formdan silinir),
yapıştırılmış Meta jetonu ise "Gelişmiş" altındadır; X hiçbir kimlik bilgisi formu göstermez. Kabiliyetler
sayfası her bağlayıcı kabiliyetinin sağlığını (`connector.health`: son yoklama ve yaşı, hata türü, yeniden
bağlama gereği, yaklaşan jeton bitişi) gösterir ve duruma uyan işlemleri sunar: **Bağla** (`declared`),
**Yeniden bağla** (Meta ve X sağlayıcıya yeniden gider, NetGSM yeni kimlik bilgisi alır) ve **Yokla**.
Ana sayfadaki `reconnect_connector` işi doğrudan o kabiliyetin yeniden bağlanmasına götürür.
Sağlayıcının hata dönüşü (`error`, `error_description`) panelde kendi metniyle gösterilir, ham hali asla.
Bir türün platform uygulaması yapılandırılmamışsa o türün OAuth akışı `409 CONFLICT` ("provider app not
configured", `details.reason = "provider_app_not_configured"`) alır; genel adres yapılandırılmamışsa her
akış ve webhook adresleri `409 CONFLICT` ("public base url not configured", `details.reason =
"public_base_url_not_configured"`) alır; panel ikisini de kendi cümlesiyle söyler. NetGSM elle girişi
uygulama istemez.

### Sağlayıcı uygulamaları

Meta, Instagram, X, TikTok ve LinkedIn hesapları platformun kendi OAuth uygulamalarına bağlanır: uygulamalar kiracı başına
değil platform başınadır, ortamdan okunur (bkz. [Yapılandırma](#yapılandırma)), kiracılar kendi
hesaplarını bu uygulamalara bağlar. Uygulamaları açmak, ayarlamak ve onaylatmak **platform sahibinin
işidir**; Jeeta yalnız aşağıdaki değerleri okur. Kayıtlı yönlendirme adresleri, her biri sağlayıcının
panelinde birebir girilir (`{genel adres}` = `JEETA_PUBLIC_BASE_URL`):

| Uygulama | Değişkenler | Sağlayıcı panelinde | Yönlendirme adresi |
|---|---|---|---|
| Meta (Facebook Login, Graph API) | `JEETA_META_APP_ID`, `JEETA_META_APP_SECRET`, `JEETA_META_VERIFY_TOKEN`; isteğe bağlı `JEETA_META_LOGIN_CONFIG_ID`, `JEETA_META_WHATSAPP_CONFIG_ID`, `JEETA_META_INSTAGRAM_CONFIG_ID`, `JEETA_META_GRAPH_VERSION` | developers.facebook.com → uygulama → Ayarlar → Temel: Uygulama Kimliği ve Uygulama Sırrı; Facebook Login (for Business) → Ayarlar → Geçerli OAuth Yönlendirme URI'leri; Webhooks → Sayfa, Instagram ve WhatsApp Business Hesabı nesneleri için geri çağırma adresi `{genel adres}/hooks/meta` ve doğrulama anahtarı (`JEETA_META_VERIFY_TOKEN` ile aynı değer) | `{genel adres}/oauth/callback/meta` |
| Instagram (Instagram Login) | `JEETA_INSTAGRAM_APP_ID`, `JEETA_INSTAGRAM_APP_SECRET` | Meta uygulamasının Instagram ürünü → API setup with Instagram login: Instagram uygulama kimliği ve sırrı; "Business login settings" → OAuth redirect URIs | `{genel adres}/oauth/callback/instagram` |
| X | `JEETA_X_CLIENT_ID`, `JEETA_X_CLIENT_SECRET`; isteğe bağlı `JEETA_X_AD_SCOPES` | developer.x.com → proje → uygulama → User authentication settings: OAuth 2.0, tür "Web App, Automated App or Bot" (gizli istemci), okuma ve yazma izni (Jeeta `tweet.read`, `tweet.write`, `users.read`, `offline.access`, `media.write` ister), Callback URI; Keys and tokens → OAuth 2.0 Client ID ve Client Secret. Reklam hesapları için uygulamaya **Ads API** erişimi istenir (ads.x.com/help üzerinden başvuru; X Ads API Sözleşmesi kabul edilir) → `JEETA_X_AD_SCOPES=1`; aynı giriş, aynı yönlendirme adresi | `{genel adres}/oauth/callback/x` |
| TikTok | `JEETA_TIKTOK_CLIENT_KEY`, `JEETA_TIKTOK_CLIENT_SECRET` | developers.tiktok.com → uygulama: ürünler **Login Kit** ve **Content Posting API** (Direct Post); Login Kit → Redirect URI; kapsamlar `user.info.basic`, `video.publish`, `video.upload`, `video.list`, `user.info.stats`; Webhooks → Callback URL `{genel adres}/hooks/tiktok` (imza client secret ile); denetimden (audit) önce yalnız gizli hesaplara ve yalnız test kullanıcılarıyla paylaşım; fotoğraf paylaşımı için dosya deposunun genel alan adı URL properties altında doğrulanır. Ayrıntı: [`docs/operations/tiktok.md`](../docs/operations/tiktok.md) | `{genel adres}/oauth/callback/tiktok` |
| TikTok mesajları (TikTok Business Messaging) | `JEETA_TIKTOK_DM_APP_ID`, `JEETA_TIKTOK_DM_SECRET` | business-api.tiktok.com → geliştirici uygulaması; TikTok'un incelemesinden (Data security & privacy review) sonra verilen **Business Messaging** erişimi; kapsamlar `user.info.basic`, `user.info.username`, `user.info.profile`, `message.list.read`, `message.list.send`, `message.list.manage`; "TikTok account holder redirect URL" olarak yandaki adres; webhook `{genel adres}/hooks/tiktok_dm` portalda değil API ile (`business/webhook/update/`, `event_type: DIRECT_MESSAGE`) uygulama başına bir kez kaydedilir. Reklam uygulamasına bu erişim verildiyse aynı değerler olabilir; ayrı yapılandırılır. Ayrıntı: [`docs/operations/tiktok-messaging.md`](../docs/operations/tiktok-messaging.md) | `{genel adres}/oauth/callback/tiktok_dm` |
| TikTok reklamları (TikTok for Business) | `JEETA_TIKTOK_ADS_APP_ID`, `JEETA_TIKTOK_ADS_SECRET` | business-api.tiktok.com → geliştirici kaydı (şirket alan adlı e-posta, şirket sitesi) → uygulama: kapsamlar **Ad Account Management**, **Ads Management**, **Reporting**, **Creative Management**; "Advertiser redirect URL" olarak yandaki adres; uygulama incelemesi. Reklamveren, uygulamanın yetkilendirme sayfasında e-posta koduyla onay verir; belirtecin süresi dolmaz | `{genel adres}/oauth/callback/tiktok_ads` |
| LinkedIn | `JEETA_LINKEDIN_CLIENT_ID`, `JEETA_LINKEDIN_CLIENT_SECRET`; isteğe bağlı `JEETA_LINKEDIN_ORG_SCOPES`, `JEETA_LINKEDIN_AD_SCOPES`, `JEETA_LINKEDIN_API_VERSION` | linkedin.com/developers → uygulama (bir Şirket Sayfasına bağlı): ürünler **Sign In with LinkedIn using OpenID Connect** ve **Share on LinkedIn** (kişisel akış, `openid profile w_member_social`); kurum sayfaları için **Community Management API** onayı → `JEETA_LINKEDIN_ORG_SCOPES=1`; reklam hesapları için **Advertising API** onayı → `JEETA_LINKEDIN_AD_SCOPES=1` (Development kademesinde en çok beş reklam hesabı, hesaplar geliştirici portalında uygulamaya eşlenir); Auth → Authorized redirect URLs; programatik yenileme yoksa erişim 60 günde biter ve bağlantı yeniden kurulur | `{genel adres}/oauth/callback/linkedin` |
| Google (Google Ads) | `JEETA_GOOGLE_CLIENT_ID`, `JEETA_GOOGLE_CLIENT_SECRET` | console.cloud.google.com → proje → APIs & Services: **Google Ads API**'yi etkinleştir; OAuth consent screen (kapsam `https://www.googleapis.com/auth/adwords`; "Testing" durumunda yenileme belirteçleri 7 günde bir düşer, yayına alınıp doğrulanmalıdır); Credentials → OAuth client ID, tür "Web application" → Authorized redirect URIs. Projenin Google Ads API erişim düzeyi (Test → Explorer → Basic → Standard) Google Ads API Center'dan yükseltilir | `{genel adres}/oauth/callback/google` |

(Panel menülerinin adları sağlayıcıların arayüzüne göre değişebilir; aranan alanlar uygulama kimliği, sırrı,
OAuth yönlendirme adresleri ve Meta için webhook geri çağırma adresi ile doğrulama anahtarıdır.)

- **Meta uygulama incelemesi (App Review).** Facebook Login'in istediği izinler (`pages_show_list`,
  `pages_manage_posts`, `pages_read_engagement`, `pages_messaging`, `pages_manage_metadata`,
  `business_management`, `instagram_basic`, `instagram_manage_messages`, `instagram_content_publish`,
  `instagram_manage_insights`, `whatsapp_business_management`, `whatsapp_business_messaging`, `ads_read`,
  `ads_management`, `read_insights`, `leads_retrieval`) ve Instagram Login'in izinleri
  (`instagram_business_basic`, `instagram_business_content_publish`) başka işletmelerin hesapları için
  ancak Meta'nın incelemesinden (Advanced Access) ve iş doğrulamasından sonra çalışır; inceleme sürecinde
  uygulama yalnız rolü olan hesaplarla (yönetici, geliştirici, test kullanıcısı) denenebilir. İnceleme ve
  iş doğrulaması **sahibin işidir** (tasarım §14); Jeeta'nın kodu bunu beklemez, eksik bir izin yoklamada
  `permission` olarak görünür. `leads_retrieval` verilmemişse (ya da Meta `leadgen` alanını reddederse)
  bağlanan Sayfa yalnız mesajlaşma alanlarına abone edilir (`connector_public.leadgen = false`): mesajlar
  gelir, lead formu gönderimleri gelmez.
- **Webhook yalnız Meta uygulamasıyla açılır.** `/hooks/meta` Meta uygulaması (ve doğrulama anahtarı)
  yapılandırılmadıkça kapalıdır; Instagram Login webhook'ları Instagram uygulamasının sırrıyla da
  imzalanabildiği için kapı iki sırrı da dener, ama yalnız Instagram uygulaması yapılandırılmış bir
  kurulumda webhook alınmaz (OAuth bağlantısı ve yoklama çalışır).
- **Bir uygulama ya hep ya hiç.** Yarım yapılandırma açılışı durdurur; bir uygulama yokken onun türleri
  bağlanamaz ama sunucu açılır. Genel adres, herhangi bir uygulama varken zorunludur; hiç uygulama yokken de
  NetGSM webhook adreslerinin gösterilebilmesi için gerekir.

### Yoklama, sağlık ve yeniden bağlama

Bir bağlayıcı kabiliyetini yalnız sistemin kendi deneme çağrısı (yoklama, `connector.probe`) doğrular.
Başarılı bir yoklama hesabın kimliğini (`facts.account_id`) söylemek zorundadır ve bu kabiliyetin hesabı
olmalıdır; değilse `permission` ("account mismatch") sayılır. Yoklamanın sonucu durumu şöyle değiştirir:

| Sonuç | Kayıtlı durum | Ayrıca |
|---|---|---|
| başarı | `verified` (`last_verified_at` şimdi) | `reconnect_required` temizlenir |
| `auth` (giriş artık kabul edilmiyor) | `unreachable` | `reconnect_required = true`: bekleyen işlerde 1. öncelikte "yeniden bağla" |
| `permission`, `permanent` (izin yok, hesap uyuşmuyor, kalıcı ret) | `unreachable` | — |
| `throttle`, `transient` (sağlayıcı meşgul ya da ulaşılamıyor) | değişmez | bağlantı hakkında bir şey söylemez |

Doğrulanmış bir kabiliyet, son başarılı yoklamasından politikanın `verify_max_age_days` süresi (varsayılan
30 gün) geçince `stale` okunur; zamanlayıcının `probe_all` işi etkin alanlarda her canlı bağlayıcıyı
saatte bir yokladığı için sağlıklı bir bağlantı tazeliğini korur (ödeme bekleyen bir alanın bağlantıları
yoklanmaz, jetonları yine yenilenir). Her yoklama `probe_runs` kaydına yazılır (sonuç sınıfı, başarısızlık
satırı `kind: provider: reason` (en çok 300 karakter, sağlayıcı hatasının kurucusunda maskelenmiş) ve genel
bilgiler, 30 gün tutulur; `unknown` da geçerli bir sınıftır, migration 0013); günlüğe (`connector.probe`)
yalnız durum değiştiğinde yazılır. Sağlık (`connector.health`) her bağlayıcı kabiliyetinin şimdiki
durumunu, son yoklamasını (başarısızsa `reason` satırıyla), jetonun bitişini ve yeniden bağlama gereğini
mühür açmadan okur; panel bu satırı hata türünün cümlesinin altında gösterir. Yeniden bağlama (`connector.reconnect`) Meta ve X için
kabiliyete bağlı yeni bir OAuth akışı başlatır; NetGSM kabiliyeti yeni kimlik bilgisi alır.

**Hangi uygulamayla yeniden bağlanır.** Bir OAuth akışının verdiği kimlik bilgisi, akışın oturum açtığı
uygulamayı kaydeder (`connector_public.access.app`: `meta`, `instagram` ya da `x`; jeton yenilemesi
korur; yapıştırılan bir Meta jetonu `meta` adlar, elle girilen NetGSM kimlik bilgisi uygulama adlamaz) ve
yeniden bağlama o uygulamayla oturum açar; akış uygulamasını
geri dönüşe kadar taşır, başka bir uygulamanın geri dönüş adresi `403`'tür. Facebook Login'le (sayfası
üzerinden) bağlanmış bir `instagram` kabiliyeti Meta uygulamasıyla döner, Instagram uygulaması
yapılandırılmamış olsa da; Instagram Login'le bağlanmış olan Instagram uygulamasıyla döner (o uygulama
yoksa `409 provider_app_not_configured`); jetonu yapıştırılarak bağlanmış olan Meta uygulamasıyla döner.
Uygulama adlamayan bir `instagram` kabiliyeti (yalnız bildirilmiş) Meta uygulaması yapılandırılmışsa
onunla, değilse Instagram uygulamasıyla bağlanır;
öteki türler hep kendi uygulamalarıyla.

### Sabit çıkış adresleri

Bağdaştırıcılar yalnız kendi sağlayıcılarının sabit adreslerine çıkar (`jt_outbound::FIXED_HOSTS`, testte
birebir sabitlenir; başka hiçbir crate `reqwest` adını anmaz):

| Bağlayıcı | Adresler |
|---|---|
| `meta` | `graph.facebook.com`, `graph.instagram.com`, `api.instagram.com`, `rupload.facebook.com`, `lookaside.fbsbx.com`, `*.cdninstagram.com`, `*.fbcdn.net` (Meta'nın medya CDN'i: bir Instagram paylaşımının görseli, belirteçsiz okunur; `*.` altındaki her adı kapsar, adın kendisini değil) |
| `netgsm` | `api.netgsm.com.tr`, `whatsappapi.netgsm.com.tr`, `sesdosya.netgsm.com.tr`, `crmsntrl.netgsm.com.tr:9111` |
| `x` | `api.twitter.com`, `api.x.com`, `ads-api.x.com` |

Hepsi yalnız `https`'tir; tek istisna Netsantral'in tıkla-ara ucudur: sağlayıcı onu yalnız düz `http` ile,
`crmsntrl.netgsm.com.tr` adresinin 9111 portunda sunar, bu yüzden yalnız `netgsm` kapsamında, yalnız o
adres ve port için düz `http` kullanılır (bir sağlayıcı kısıtı; DNS koruması yine uygulanır). Tarayıcının
gittiği giriş sayfaları (`www.facebook.com`, `www.instagram.com`, `twitter.com`) çıkış değildir: sunucu
onlara hiç istek atmaz, yalnız adreslerini kurar.

### Webhook'lar

Sağlayıcılar olaylarını (gelen mesaj, iletim durumu, potansiyel müşteri formu, arama, İYS izni) sunucunun
webhook kapısına (`jt_webhook`, `/hooks/*`) gönderir. Kapı panelin oturum ve istek başlığı denetimlerinin
dışındadır (sağlayıcının oturumu yoktur), güvenlik başlıkları ve erişim günlüğü içindedir; günlük rotayı
şablonuyla yazar, bu yüzden adresteki anahtar günlüğe hiç düşmez. Adresler genel adresin
(`JEETA_PUBLIC_BASE_URL`) altındadır; panelde **Kabiliyetler** sayfasının "Webhook adresleri" bölümü
(yalnız `capabilities.manage` taşıyana) her birini kopyalanacak biçimde gösterir, ajan aynı listeyi
`jeeta_connector_hooks` ile okur (`GET /api/connectors/hooks`, yanıt `{meta, netgsm: [{purpose, url}]}`).
Genel adres yapılandırılmamışsa liste `409 CONFLICT`'tır (`details.reason =
"public_base_url_not_configured"`).

| İstek | Yanıt |
|---|---|
| `GET /hooks/meta` (doğrulama) | `hub.mode=subscribe` ve doğru `hub.verify_token` için `hub.challenge` düz metin olarak, `200`; başka her şey `403`; Meta uygulaması yapılandırılmamışsa `404` |
| `POST /hooks/meta` | imza başlığı yoksa ya da Meta uygulaması yoksa gövde okunmadan `401`; 3 MB üstü `413`; imza tutmazsa `401`; olaylar yazılınca (ya da kurala göre atılınca) `200 EVENT_RECEIVED`; veritabanı hatası `500` (Meta yeniden gönderir) |
| `POST /hooks/netgsm/{workspace_id}/{anahtar}/{amaç}` | bozuk ya da bilinmeyen parça, yanlış anahtar, var olmayan ya da askıya alınmış (`suspended`) alan: gövde okunmadan çıplak `404`; 256 KB üstü `413`; okunamayan gövde `202` (hiçbir şey yazılmaz); olaylar yazılınca `202`; veritabanı hatası `503` (NetGSM yeniden gönderir) |
| `POST /hooks/tiktok_dm` | TikTok mesajlaşma uygulaması yapılandırılmamışsa gövde okunmadan `401`; 64 KB üstü `413`; bir `Tiktok-Signature` başlığı varsa uygulamanın sırrıyla doğrulanır, tutmazsa ya da bayatsa `401`; başlıksız teslim yalnız bir ipucudur (sayılır). Hiçbir şey saklanmaz: adlanan konuşma TikTok'tan hesabın jetonuyla geri okunur (`inbox::tiktok::spawn_read_back`); okunamayan, başka uygulamanın, konuşma adlamayan (okundu bilgisi, AB mesajı) ve bağlı hesabı olmayan teslim `200` alır ve atılır; yönlendirmede veritabanı hatası `500` |
| `POST /hooks/telegram/{workspace_id}/{bot kimliği}` | `X-Telegram-Bot-Api-Secret-Token` başlığı botun jetonundan türeyen sırla (HMAC-SHA256, saklanmaz) tutmazsa, alan ya da bot bilinmiyorsa, kabiliyet emekliyse gövde okunmadan çıplak `404`; 256 KB üstü `413`; yalnız özel sohbetlerin `message` güncellemeleri saklanır (`<bot>:<sohbet>:<mesaj>`, ham gövdeyle); gruplar, botlar, düzenlemeler `200` alır ve atılır; veritabanı hatası `503` (Telegram yeniden dener) |
| `GET /u/{workspace_id}/{belirteç}/{mac}` | ticari bir e-postanın abonelikten çıkma sayfası (e-postanın alt bilgisinin dilinde, tek düğme aynı adrese `POST` eder); abonelikten **çıkarmaz** |
| `POST /u/{workspace_id}/{belirteç}/{mac}` | RFC 8058 tek tıkla çıkış (`List-Unsubscribe=One-Click`) ya da sayfanın formu: çerez, oturum, CSRF belirteci istenmez; alanın durumu ne olursa olsun abonelikten çıkarır (tekrarı hiçbir şey yazmaz), `200` küçük bir sayfa; 1 KB üstü gövde `413` |
| `GET`, `HEAD /c/{workspace_id}/{belirteç}/{bağlantı}/{mac}` | tıklama izleyen bir kampanyanın e-postasındaki bağlantıya `302`; `HEAD`, `User-Agent`'sız istek ve gönderimden sonraki 60 saniye içindeki tıklama otomatik sayılır; askıdaki alan yönlendirir ama sayılmaz |

**Genel bağlantılar** (`/u/…`, `/c/…`): belirteç e-postanın giden kutusu kaydının kimliğidir, MAC alanın
o amaç için türetilen anahtarıyla (`outreach.unsubscribe`, `outreach.click`) hesaplanır ve sabit zamanda
karşılaştırılır; her şeyden önce denetlenir. Tutmayan MAC, standart biçimde olmayan belirteç ya da bağlantı
sırası, hiçbir e-postanın olmayan belirteç: hepsi aynı `404` sayfası, hiçbir şey yazılmaz. Silinmiş
(erasure) bir alıcının çıkışı `200` döner, hiçbir şey yazmaz ve kişi hakkında hiçbir şey söylemez. İstemci
hakkında hiçbir şey (adres, tarayıcı dizesi) saklanmaz ya da günlüğe yazılmaz. Sayfalar `Cache-Control:
no-store`, `Referrer-Policy: no-referrer` ve `Content-Security-Policy: default-src 'none'; style-src
'unsafe-inline'; form-action 'self'; frame-ancestors 'none'` taşır.

**Alanın durumu.** Meta olayları hesaba göre yönlendirilir ve hesabı tutan alan **etkin** ya da **ödeme
bekliyor** (`pending_payment`) ise yazılır: ödeme beklerken bağlı hesapların olayları kaybolmaz. Alan
**askıya alınmışsa** (`suspended`) olay atılır: hiçbir yere satır yazılmaz, `unrouted_meta` sayacı
artar ve günlüğe yalnız sağlayıcı, neden (`reason="inactive"`), hesap türü ve sayı yazılır (gövde, hesap
kimliği ya da mesaj asla); Meta'ya yine `200` döner (yeniden gönderim bir şey değiştirmezdi). NetGSM'in
adresi alanı kendisi adlar; Meta gibi etkin (`active`) ve ödeme bekleyen (`pending_payment`) alanların
olaylarını saklar, askıdaki (`suspended`) alanın adresi ise `404` döner.

- **NetGSM**: her amaç için ayrı bir adres, `{genel adres}/hooks/netgsm/{workspace_id}/{anahtar}/{amaç}`;
  amaç `mo` (gelen SMS), `events` (santral çağrı olayları), `iys` (İYS izin değişiklikleri), `voice-report`
  (sesli mesaj raporları) ya da `autocall-report` (otomatik arama raporları). Anahtar, alanın gizli
  anahtarından o amaç için türetilen HMAC'tir (saklanmaz, her istekte yeniden hesaplanır, sabit zamanda
  karşılaştırılır); adresi elle kurmayın, paneldeki "Webhook adresleri" bölümünden kopyalayıp NetGSM
  panelinde ilgili geri çağırma alanına yapıştırın ve başkasıyla paylaşmayın (adres alanın anahtarını
  taşır; şimdilik döndürülemez). Çözülemeyen bir adres parçası (bozuk yüzde kodlaması), bilinmeyen amaç, bozuk alan
  kimliği, yanlış anahtar, var olmayan ya da askıya alınmış alan: hepsi gövde okunmadan çıplak `404` alır
  ve hiçbir şey yazılmaz. Gövde en çok 256 KB'tır (`413`).
  Okunamayan bir gövde `202` alır, hiçbir şey yazılmaz, yalnız amaç günlüğe yazılır ve sayılır (NetGSM
  başka her yanıtı yeniden denerdi). Olaylar alanın o amaca ait tek canlı kabiliyetine bağlanır (`mo` ve
  `iys` → `sms_line`, ötekiler → `netgsm_pbx`; hiç ya da birden çok varsa hiçbirine). Başarı `202`'dir;
  yazma başarısız olursa `503` (NetGSM yeniden gönderir).
- **Meta**: platformun tek adresi `{genel adres}/hooks/meta`; Meta uygulamasının panelinde (Webhooks)
  geri çağırma adresi olarak bu, doğrulama anahtarı olarak platformun doğrulama anahtarı girilir
  (`JEETA_META_VERIFY_TOKEN`; platform sahibinin işidir ve anahtar hiçbir yanıtta görünmez, panel yalnız
  nereye girildiğini söyler). `GET` doğrulaması `hub.mode=subscribe` ve doğru
  `hub.verify_token` için `hub.challenge`'ı düz metin olarak döndürür, değilse `403`; Meta uygulaması
  yoksa `404`. `POST` teslimleri eşzamanlıdır: imza başlığı (`X-Hub-Signature-256`) yoksa ya da uygulama
  yoksa gövde okunmadan `401`; gövde en çok 3 MB'tır (WhatsApp Cloud API yükleri bu boyuta varır;
  üstü `413`); imza, ham gövde üzerinde her şeyden önce Meta uygulamasının sırrıyla ve platformun
  Instagram uygulaması yapılandırılmışsa onun sırrıyla da (Instagram Login webhook'ları onunla imzalanır)
  sabit zamanda doğrulanır; biri imzalıyorsa geçer, hiçbiri imzalamıyorsa `401` ve hiçbir şey yazılmaz. Her olay hesabıyla (sayfa, Instagram hesabı,
  WhatsApp numarası) bütün alanlarda aranır ve hesabı **bağlı** tutan tek alana yazılır (mühürlü kimlik
  bilgisi, en az bir kez yoklamayla doğrulanmış, emekli değil; jetonu sonradan düşse bile). Hesabı bağlı
  tutan alan yoksa (`reason="unrouted"`) ya da o alan askıdaysa (`reason="inactive"`) olay **atılır**:
  hiçbir alana satır yazılmaz, günlüğe yalnız sağlayıcı, neden ve hesap türü yazılır ve sayılır. Teslim
  **eşzamanlıdır**: imza → ayrıştırma → yönlendirme → alanın işleminde yazma → `200 EVENT_RECEIVED`;
  yanıt ancak her şey yazıldıktan sonra döner, bu yüzden kaybolan bir yanıt yeniden gönderimdir, kaybolan
  bir olay değil. Veritabanı hatası `500` (Meta yeniden gönderir).

Bir olay alan, sağlayıcı ve sağlayıcı kimliği (`wamid`, `mid`, `netgsm-mo:<gorevid>` …) başına bir kez
saklanır: yeniden gönderim ve aynı anda gelen kopyalar tek satır bırakır. Bir teslimin olayları her
alanda sağlayıcı kimliklerinin sırasıyla yazılır (alanlar da kimlik sırasıyla), böylece aynı olayları
farklı sırada taşıyan iki teslim kilitleri aynı sırada alır ve birbirini kilitlemez. Ham gövde teslim ve
alan başına bir kez, oraya yeni yazılan ilk olayın yanında tutulur (bin olaylı bir gövde bin kez
saklanmaz; kardeş olaylar aynı `received_at`'i taşır); 30 gün tutulur ve hiçbir yanıtta görünmez. Ham
gövde **alanın kendisinindir**: Meta bir teslimde birkaç alanın sayfalarını, Instagram hesaplarını ya da
WhatsApp numaralarını bir arada gönderebilir; her alan yalnız kendi olaylarının geldiği girdileri (bir
WhatsApp girdisinde yalnız kendi numaralarının `changes` öğelerini) `{"object", "entry": […]}` olarak
saklar (ayrıştırılmış gövdeden yeniden yazılır; imza özgün gövdeyi kapsar), gövdenin tamamı o alanınsa
olduğu gibi saklar. Hiçbir alanın almadığı bir öğe (bağlı olmayan hesap, askıdaki alan, olay çıkmayan
öğe) hiçbir yerde saklanmaz. NetGSM gövdesi adresin adladığı tek alanındır ve olduğu gibi saklanır. Daha
eskilerini zamanlayıcının günlük `purge_raw_bodies` işi her alanda ayrı ayrı siler
(`webhook::purge_raw_in`, bkz. [Zamanlanmış işler](#zamanlanmış-işler)); olaylar kalır. Olaylar günlüğe
(ledger) yazılmaz: dış dünyanın kayıtlarıdır.

### Gelen olaylar

Ajan gelen olayları okur ve işlediklerini işaretler; sonraki aşamalar olayları konuşmalara ve
ölçümlere çevirene dek tüketicisi odur. Araçlar strateji kapısından muaftır (olaylar gözlemdir,
planlanmış iş değil), çalışma alanı durumu denetiminden muaf değildir. Bir olay `{id, provider,
capability_id, external_id, kind, payload, received_at, processed_at}` olarak döner; `payload`
sağlayıcının ögesidir (bağdaştırıcının ayıkladığı haliyle), sağlayıcı olayın ne zaman olduğunu söylediyse
`occurred_at` da taşır; ham gövde asla. Sayfalar `{events, next}`'tir: `next` boş değilse bir sonraki
sayfanın imlecidir ve olduğu gibi geri gönderilir.

| Adım | Panel | MCP aracı | İzin |
|---|---|---|---|
| İşlenmemişler, en eskisi başta (`limit` varsayılan 50, en çok 200; `after_at`, `after_id`) | `GET /api/events/pending` | `jeeta_events_pending` | `workspace.read` |
| İşaretleme (gövde `{"ids": [...]}`, 1–200; bilinmeyen kimlik `404` ve hiçbiri işaretlenmez; yanıt `{acked}`; günlük `events.acked {n}`) | `POST /api/events/ack` | `jeeta_events_ack` | `capabilities.manage` |
| Hepsi, en yenisi başta (`limit`, `before_at`, `before_id`, `include_processed` varsayılan `true`, `kind`, `provider`) | `GET /api/events` | `jeeta_events_list` | `workspace.read` |
| Webhook adresleri | `GET /api/connectors/hooks` | `jeeta_connector_hooks` | `capabilities.manage` |

İşaretleme `capabilities.manage` ister: olayların geldiği bağlantıları yöneten izindir ve daha hafif bir
yazma izni yoktur; `workspace.read` olayları yalnız okur.

- **Devir noktası.** Gelen olaylar M2'ye (gelen kutusu: konuşmalar, kişiler) ve M3'e (ölçüm) devrin
  kendisidir: o aşamaların tüketicileri gelene dek ajan `jeeta_events_pending` ile okur, işlediğini
  `jeeta_events_ack` ile işaretler, geçmişe `jeeta_events_list` ile bakar. Olay kaydı günlüğe yazılmaz;
  yalnız işaretleme `events.acked` olarak yazılır.
- **İmleç.** `events.pending` en eskiden ileri gider: yanıtın `next`'i (`after_at`, `after_id`) bir sonraki
  sayfanın başıdır. Bir olay geç kaydedilip (işlemi geç biterse) imlecin gerisine düşebilir; o yüzden ajan
  her turu imleçsiz başlatır (işlenmemişlerin başından), imleci yalnız aynı turun sayfaları arasında
  kullanır: işaretlenmeyen hiçbir olay kaybolmaz. `events.list` en yeniden geriye gider (`before_at`,
  `before_id`).
- **İşaretleme sırası.** Kimlikler tekilleştirilir ve sıralanır, sonra her biri tek tek işaretlenir: aynı
  olayları ters sırada işaretleyen iki istek satır kilitlerini aynı sırada alır ve birbirini kilitlemez;
  ikisinin `acked` toplamı işaretlenen olay sayısına eşittir.

| Adım | Panel | MCP aracı | İzin |
|---|---|---|---|
| OAuth başlatma (gövde `{"kind_key": …}`; yanıt `{authorize_url, pending_id, expires_at}`, araç ayrıca `handoff`) | `POST /api/connectors/oauth/start` | `jeeta_connector_start_oauth` | `capabilities.manage` |
| Geri dönüş (yalnızca panel; sorgu `state`, `code`; yanıt `{pending_id, assets}`) | `GET /api/connectors/oauth/callback/{provider}` | — | `capabilities.manage` |
| Varlık onayı (gövde `{"selected": […]}`; yanıt kabiliyetlerin listesi, araçta `{capabilities}`) | `POST /api/connectors/oauth/{pending_id}/confirm` | `jeeta_connector_confirm_assets` | `capabilities.manage` |
| Elle kimlik bilgisi (gövde `{capability_id}` ya da `{kind_key, name}`, isteğe bağlı `external_id`, `credential`) | `POST /api/connectors/credentials` | `jeeta_connector_set_credentials` | `capabilities.manage` |
| Yoklama (gövdesiz; yanıt `{result, status}`) | `POST /api/connectors/{capability_id}/probe` | `jeeta_connector_probe` | `workspace.read` |
| Sağlık (yanıt liste, araçta `{connectors}`) | `GET /api/connectors/health` | `jeeta_connector_health` | `workspace.read` |
| Kabiliyete bağlı giriş: yeniden bağlama ya da `declared` bir kabiliyetin ilk bağlanması (gövdesiz; yanıt başlatma gibi) | `POST /api/connectors/{capability_id}/reconnect` | `jeeta_connector_reconnect` | `capabilities.manage` |
| Santralin çağrı politikası (gövde `{call_mode?, recording_allowed?}`, en az biri; yalnız `netgsm_pbx`, başka tür `409`; yanıt `{capability_id, call_mode, recording_allowed}`; günlük `connector.pbx_policy_set`). Bu iki `connector_public` anahtarı ayrılmıştır: bildirim ve bağlantı adımı yazamaz, kaydın açılması tek ve günlüklü bir karardır | `PUT /api/connectors/{capability_id}/pbx-policy` | `jeeta_connector_set_pbx_policy` | `capabilities.manage` |
| Mağazanın sipariş şablonu (gövde `{enabled, tool, currency, arguments, result}`, bütünüyle denetlenir, kuralı çiğneyen `422`; yalnız `shop_mcp`, başka tür `409`; yanıt `{capability_id, enabled, tool, currency, asks}`, `asks` müşteriden istenen bilgiler; günlük `connector.shop_order_set {tool, enabled, asks}`; kişi de ajan da ayarlar). `connector_public.order` ayrılmış bir anahtardır: yalnız bu yazar (bkz. `docs/operations/auto-reply.md`) | `PUT /api/connectors/{capability_id}/shop-order` | `jeeta_connector_set_shop_order` | `capabilities.manage` |

Kimlik bilgisi biçimleri (`credential.kind`): `netgsm_sms` (`usercode`, `password`, `msgheader`;
`sms_line` için), `netgsm_pbx` (`username`, `password`, isteğe bağlı `trunk`, `pbxnum`; `netgsm_pbx` için)
ve `meta_token` (`access_token`; Facebook sayfası ve WhatsApp jetonu `external_id` ister). Gövde katı
okunur: bilinmeyen alan, eksik alan ya da yanlış türde değer `422 VALIDATION` alır ve ret hiçbir değeri
tekrarlamaz. Mühürlenen kimlik bilgisi hiçbir yanıtta, günlük kaydında ya da log satırında görünmez;
günlük kaydı `connector.credentials_set` yalnızca türü ve girenin ajan olup olmadığını (`by_agent`) yazar.
Doğrulanmış bir kabiliyet kimlik bilgilerini bir yoklama düşene dek tutar (`409`). Bir NetGSM kabiliyeti
yeniden bağlanmaz, yeni kimlik bilgisi alır (`422`, `details.reason = "use_set_credentials"`).

**Deneme (smoke).** Sağlayıcılara karşı bütün otomatik testler süreç içinde, `127.0.0.1`'e bağlı sahte
sunuculara karşı çalışır (kayıtlı sağlayıcı yanıtları `tests/fixtures/` altındadır); hiçbir test internete
çıkmaz. "Testler geçti", gerçek bir hesabın bağlandığı anlamına gelmez: gerçek hesaplarla canlı deneme
(uygulamalar ve genel adres yapılandırıldıktan sonra bir Meta sayfası, bir Instagram hesabı, bir X hesabı ve
bir NetGSM hattı bağlamak, webhook'ları doğrulatmak) elle yapılır ve adımları sahibin canlı deneme
listesindedir.

Sunucu (`jeeta serve` ve `jeeta mcp-stdio`) üç sağlayıcının gerçek bağdaştırıcılarını (`jt_meta`,
`jt_netgsm`, `jt_x`) üretim adresleriyle ve tek bir çıkış istemcisiyle (`jt_outbound::Egress`) kurar
(`bin/jeeta/src/connectors.rs`); bağdaştırıcılar yalnızca o istemciyle, yalnızca sağlayıcılarının sabit
adreslerine ulaşır. Her biri yalnızca uyguladığı işlemler için sunulur: Meta bağlantı, OAuth, yayın, sayaçlar,
mesajlaşma, reklam bütçesi ve potansiyel müşteri formları; NetGSM bağlantı, SMS, arama, İYS izni ve iletim
raporları (OAuth yok); X bağlantı, OAuth, yayın ve sayaçlar.

`SendReceipt`, `provider_id` yanında sağlayıcı bildirdiğinde en küçük para birimi cinsinden `cost_minor: Option<i64>` taşır; NetGSM gönderim yanıtındaki `cost_minor` okunur, bildirilmeyen tutar (Meta dahil) `None` kalır.

## Sosyal medya yönetimi (2026-11-10)

Tasarım §7; plan `docs/superpowers/plans/2026-11-10-step2-social-media.md`. Bitmiş içerik insan
beklemeden yayınlanır: modülün ajanı her platform sürümüne bir hesap ve bir saat verir; planlamayı,
denetimi ve yayını bugünkü paylaşım motoru yapar. Modül kendi başına hiçbir şey yayınlamaz.

**İşlemler.**

| İşlem | Kim | Ne yapar |
|---|---|---|
| `social.versions_waiting` (`GET /api/social/packages`) | `social.work` | Saat bekleyen sürümleri olan bitmiş paketler; her sürümde şu an gidebileceği hesaplar (duraklatılmış hesap listede yoktur) |
| `social.version_schedule` (`POST /api/social/versions/schedule`) | ajan ya da insan, `social.work`; onaylı strateji ister | `{project_id, version_id, capability_id, publish_at, request_key}`: sürümü o hesapta o saate planlar. Tek işlemde planlı paylaşımı kurar (`posts_propose` ile aynı sınırlar: sessiz saatler, günlük tavan, aralık, ufuk, hazırlık süresi) ve sürümü yuvanın içeriği yapar (materyal kapısı ve doğruluk denetimi yeniden çalışır). Bir sürüm bir kez planlanır: aynı `request_key` aynı yanıtı verir, başka anahtar `409 version_already_scheduled` |
| `social.post_plan` (`POST /api/social/posts`, `jeeta_social_post_plan`) | ajan ya da insan, `social.work` | `{capability_id, publish_at, format, material_ids, text, tags, link, request_key}`: elde olan dosya ve metinle, stüdyodan bir içerik gelmeden paylaşım planlar. İnsanın paylaşımı istediği saatte gider; ajanınki çalışma alanının hazırlık süresini bekler (`lead_too_short`, `earliest_at`) |
| `social.time_check` (`GET /api/social/time-check`, `jeeta_social_time_check`) | `social.work` | `{capability_id, format, publish_at, move_from}`: hazır bir paylaşımın o hesapta o saate planlanıp planlanamayacağı, planlamadan önce: `open` ya da motorun vereceği `reason`, uygun ilk saat (`next_at`) ve hesabın etiket sınırı (`max_hashtags`). Hiçbir şey yazılmaz, saat tutulmaz |
| `social.accounts_list` (`GET /api/social/accounts`) | `social.work` | Bağlı sosyal hesaplar (emekli olanlar hariç), ada göre: duraklatıldı mı, platformun son söylediği sayılar, sıradaki planlı paylaşım |
| `social.account_get` (`GET /api/social/accounts/{capability_id}?from=&until=`) | `social.work` | Bir hesabın dönemi (varsayılan son 30 gün, en çok 366): gün gün sayılar, sıradaki paylaşımlar, çıkan paylaşımlar ve her birinin ulaştığı, dönem toplamları |
| `social.account_pause` (`POST /api/social/accounts/{capability_id}/pause`) | insan, `social.manage`; yalnızca panel | `{paused, expected_revision}`: bir hesabın paylaşımını duraklatır ya da sürdürür |
| `social.own_posts` (yalnızca MCP, `jeeta_social_own_posts`) | ajan, `social.work` | `{capability_id, limit?, cursor?}`: hesabın platformda yayımlanmış kendi paylaşımları (Jeeta'ya bağlanmadan öncekiler de), en yenisi başta, sayfa başına varsayılan 30, en çok 50: kimlik, kalıcı bağlantı, tür, metin, zaman ve platformun verdiği sayılar; verilmeyen sayı `null`, `unavailable` nedenini söyler. Instagram ve TikTok. Hiçbir şey saklanmaz (marka taraması, `docs/operations/brand-scan.md`) |
| `social.own_post_image` (yalnızca MCP, `jeeta_social_own_post_image`) | ajan, `social.work` | `{capability_id, post_id, index?}`: o paylaşımın görselini (karuselde `index`, videoda kapak) platformdan şimdi okur ve MCP görsel içeriği olarak verir, en çok 5 MiB. Yalnız Instagram. Saklanmaz, platform adresi verilmez |
| `social.own_post` (yalnızca MCP, `jeeta_social_own_post`) | ajan, `social.work` | `{capability_id, post_id}`: tek paylaşımın derin okuması: platformun o tür için verdiği bütün sayılar (yeniden paylaşım, etkileşim, getirdiği takip ve profil ziyareti, videoda ortalama ve toplam izlenme süresi, atlama oranı), erişime oranlar, videonun süresi, şimdiki dosya adresi (süresi dolar, saklanmaz) ve elde tutma oranı. Verilmeyen sayı `unavailable` içinde nedeniyle. Yalnız Instagram |
| `social.audience` (yalnızca MCP, `jeeta_social_audience`) | ajan, `social.work` | `{capability_id}`: hesabın kitlesi: takipçiler ve son dönemde etkileşenler yaş, cinsiyet, şehir, ülke kırılımıyla, takipçilerin çevrimiçi olduğu saatler, 30 günde takip eden ve bırakan. Platformun vermediği bölüm (100 kişinin altında demografi yok) `unavailable` içinde. Yalnız Instagram. Saklanmaz |

**Sayılar asla uydurulmaz.** Platformun vermediği sayı her yerde `null`'dır, sıfır değil: hesabın beş
sayısı (`followers`, `reach`, `views`, `engagement`, `profile_visits`), bir paylaşımın ulaştığı
(`reach`, `views`, `engagement`) ve dönem toplamları (içinde hiç sayı olmayan toplam `null`). Okunamayan
gün satırsız kalır (boşluk), sıfır yazılmaz.

**Hesabın günlük sayıları.** `studio_measure` işi (saatte bir), `social` kurulu çalışma alanlarında,
bugünün satırı olmayan her canlı sosyal hesap için `InsightsReader::account_metrics` çağırır ve
günün ilk başarılı okumasını `social_account_days`'e yazar (ham sayaçlarla birlikte). Duraklatılmış,
okuma izni olmayan ya da kimlik bilgisi kullanılamayan hesap okunmaz; başarısız okuma bir sonraki
çalışmada yeniden denenir. Satırlar 400 gün tutulur.

**Sıradaki paylaşım ne bekliyor.** `upcoming[].state`: `ready` (saatinde çıkar), `waiting_person`
(`waits_for`: `tiktok_screen` — TikTok'un paylaşım ekranı; `approval` — bağlantının kendi onay ayarı),
`held` (içeriği yok, denetim tutuyor, hesap duraklatılmış ya da şerit frenli). `held_at_provider`:
paylaşım platformun kendi zamanlayıcısında bekliyor. Panelde onay bekleyen paylaşım hesabın
sayfasından ve ana sayfadaki işten açılır (`/social?slot=…`), "Onayla" o sürümü serbest bırakır.

**Duraklatma (§7.6).** Duraklatılmış hesaba yeni paylaşım planlanmaz (`account_paused`), planlı olanı
saatinde gönderilmez (başarısız sayılmaz), günlük sayıları okunmaz; sürdürülünce, süresi geçmemiş
planlı paylaşım çıkar. Duraklatan ve sürdüren günlüğe yazılır (`social.account.paused`,
`social.account.resumed`). Ayarların her değişimi `revision`'ı artırır; duraklatma gördüğü
`revision`'ı söyler (`409`: ayarlar değişmiş).

**Onay (S18, B35).** Yayın öncesi onay yoktur. Şeridin "insan onayı ister" ayarı ve `studio.policy_set`
kalktı. Kalan tek onay bağlantının kendi ayarıdır (`policy.requires_human_approval`, Bağlantılar
sayfası): açıksa o hesaba gidecek paylaşım ana sayfada onay bekler. `studio.approve` bunun,
TikTok ekranının ve bütçe hamlelerinin onayıdır.

**"Olmamış" ve tetikleyiciler.** `content.area_redo`, paketin yayınlanmamış planlı paylaşımlarını geri
çeker (`studio.slot_cancel`, neden `content_redo`); sürüm yeniden saat bekler. `content` kuruluyken
planlayıcının olay, takvim ve taban tetikleyicileri paylaşım isteği yazmak yerine üretim alanı açar
(`content::open_by_system`); kurulu değilken eski yol sürer (paylaşım isteği → `studio.posts_propose`
→ `studio.piece_submit`).

**İş listesi.** `social_schedule {project_id, version_id}` ajana (`social.work`), saat bekleyen her
sürüm için.

### Platformun kendi zamanlayıcısı (§7.3, B47)

Çalışma alanı ayarıdır (`PostingSettings.provider_scheduling`, Sosyal medya → Ayarlar → Takvim ve
saat), **varsayılan kapalı**: kapalıyken her paylaşımı saatinde Jeeta gönderir. Açıkken, platformu
tutabiliyorsa hazır paylaşım saatinden önce platformun zamanlayıcısına bırakılır.

- **Hangi paylaşım.** Bugün yalnızca Facebook Sayfası: metin, bağlantı ve tek görselli gönderi
  (`jt_meta::schedule`; 15 dakika ile 29 gün arası önceden). Tek görselli gönderi iki çağrıyla
  bırakılır (B56): görsel geçici ve yayımlanmamış yüklenir, gönderi `/feed` üzerinde
  `attached_media` ile zamanlanır; yükleme başarısız olursa hiçbir şey zamanlanmaz. Hikâye, video, çoklu görsel ve başka her
  platform Jeeta'da kalır (`Publisher::schedule_window` → `None`).
- **Nasıl.** Bırakma, yuvanın tek yayın denemesidir, erken yapılır (`publish::hold_ahead`,
  `claim_publication_held`): gönderimle aynı yetki, aynı talep çiti, aynı harcama rezervasyonu;
  denetimler paylaşımın saatine göre yapılır (hesabın saatleri, materyal kapısı, bağlantının onayı).
  Günlük işlem tavanı paylaşımın çıkacağı günde sayılır. Deneme `held_until` ile saklanır
  (`PublishAttempt::is_held`). Bırakma çağrısı başarısız olursa bu başarısız bir yayındır; yuva
  yeniden gönderilmez (motorun kuralı: hiçbir sonuç yeniden denenmez).
- **Sonuç.** Saatinden sonra `studio_publish_recover` platforma sorar (`Publisher::scheduled`): çıktı
  → yayın kaydı; platformda artık yok → başarısız; saatinden 30 dakika sonra hâlâ bekliyor ya da
  okunamıyor → bilinmeyen sonuç, bir insan bakar.
- **Geri çekme.** Jeeta'nın göndermeyeceği her durumda platformdaki paylaşım geri çekilir
  (`Publisher::withdraw`). `studio_publish` işi her dakika, göndermeden önce bakar
  (`publish::withdraw_stopped`): fren, modülün kaldırılması, hesabın duraklatılması, bağlantının
  onayının açılması, paylaşım izninin geri alınması, stratejinin kalkması, yuvanın değişmesi. Geri
  çekilen paylaşım iptal edilir (`studio.publish.withdrawn`) ve içerik paketinin sürümüyse yeniden saat
  bekler: durdurma kalkınca ajan yeni saat verir. Kişinin kendi eylemleri ("Olmamış", yuva iptali)
  önce platformdan geri çeker; platform doğrulamazsa eylem reddedilir (`409 withdraw_unconfirmed`) ve
  hiçbir şey değişmez. Platformda bekleyen paylaşımın içeriği değiştirilemez (`409 held_at_provider`).
- **Sınırlar.** Saatine iki dakikadan az kalmış paylaşım geri çekilmez (çıkıyor; çıkmış paylaşım asla
  silinmez). Platformun reddettiği geri çekme bilinmeyen sonuç olarak kaydedilir
  (`studio.publish.withdraw_unconfirmed`) ve yuva bir daha gönderilmez; geçici hata bir sonraki
  dakikada yeniden denenir.
- **Gerçek Sayfada ilk deneme (2026-11-11).** Tek görselli bir gönderi sahibin kendi Sayfasına
  bırakıldı: eski tek çağrılı yolu (`/photos` + `scheduled_publish_time`) Facebook kabul etti ama
  yanıtta gönderi kimliği yoktu; sonuç "bilinmeyen" kaydedildi ve Facebook'ta izlenemeyen bir
  zamanlanmış gönderi kalmış olabilir. Bırakma bu yüzden iki çağrılı yola çevrildi (B56). Yeni yol
  aynı gün aynı Sayfada çalıştırıldı: tek görselli gönderi Facebook'un zamanlayıcısına bırakıldı
  (hesabın sıradaki paylaşımlarında `held_at_provider`) ve yuva iptal edilince Facebook'tan geri
  çekildi (`studio.publish.withdrawn`); hiçbir şey yayınlanmadı. Metin ve bağlantı gönderisi ile
  saatinde yayınlanmış bir gönderinin okunması gerçek Sayfada denenmedi. Ayar kapalı gelir; açmadan
  önce kendi Sayfa'nda bir paylaşımın zamanlandığını ve geri çekildiğini gör.
- **Platformda duran, Jeeta'nın bilmediği gönderi (B59).** `social.account_get`, platformun kendi
  zamanlayıcısı okunabiliyorsa (bugün Facebook Sayfası, `GET /{page}/scheduled_posts`) orada şu an
  duran gönderileri `at_platform` alanında verir: `{external_id, publish_at, title, known}`.
  `known: false`, Jeeta'nın orada tutmadığı gönderidir (elle zamanlanmış ya da sonucu bilinmeyen bir
  bırakmadan kalmış). Jeeta onu izlemez ve geri çekmez; panel hesabın sayfasında uyarır, ajan sahibe
  söyler. Okuma başarısız olursa alan gelmez; hesabın sayfası etkilenmez.
- **Sonucu bilinmeyen bırakma (B60).** `studio_publish_recover` işi, sonucu öğrenilemeyen bir
  bırakmanın yuvası artık yayınlanmayacaksa (iptal, değişiklik) ve saati gelmemişse gönderiyi
  platformun zamanlayıcısında arar (`publish::reconcile_unknown_hand_overs`): aynı hesap, aynı saat,
  aynı metin. Tek ve birebir eşleşme geri çekilir (`studio.publish.withdrawn`, neden
  `unknown_hand_over`); başka hiçbir gönderiye dokunulmaz. Yuvası hâlâ duran bilinmeyen sonuç
  insanın bakacağı iş olarak kalır.
- **Saat değiştirme (B57).** Ajan, bir içerik sürümünün planlanmış paylaşımını hiçbir şey
  gönderilmeden iptal ederse (`studio.slot_cancel`) sürüm yeniden saat bekler ve
  `social.version_schedule` ona yeni saat verir. İnsanın iptali paylaşmama kararıdır; denenmiş
  (sonucu bilinmeyen dahil) paylaşım yeniden sunulmaz.

**Bir sürümün yolu hiç kapanmaz (B53).** Paylaşım motoru yalnızca organik sıklığı
(`hypotheses[n].cadence.organic`, haftada sıfırdan çok paylaşım ve en az bir içerik türü) olan bir
hipotez için paylaşım planlar. Bu alanı ne panel ne de istişare sorar; bu yüzden `strategy.submit`,
strateji paylaşım yapıyorsa (`cadence.per_week` > 0), organik sıklık adlandırmamış her canlı hipoteze
varsayılanı yazar: `{slots_per_week: per_week, content_types: [{key: "general", 0–10000}]}`. Kendi
sıklığını adlandıran hipotez olduğu gibi kalır; `slots_per_week: 0` "bu hipotez paylaşım yapmaz"
demektir. Paketteki sürümün `content_type` alanı etikettir: strateji o türü hipotez için
adlandırmıyorsa paylaşım hipotezin ilk türüyle planlanır (`content_type_unknown` ile geri çevrilmez).
`social.versions_waiting`, hiçbir hesabın alamadığı sürümde nedeni verir (`blocked`):
`no_approved_strategy`, `no_connected_account`, `account_paused`, `its_account_unavailable`,
`format_not_supported`, `channel_not_in_strategy`, `hypothesis_does_not_post`. Panel aynı nedeni
"Hazır paketler"de gösterir; sosyal modülün durum satırı onaylı stratejide paylaşım yapan hipotez
yoksa bunu söyler. Bu sürümden önce onaylanmış bir strateji yeniden onaya sunulunca tamamlanır.

**Uçtan uca akış testleri.** `jt_meta/tests/ad_campaign_flow.rs` ve `social_post_flow.rs`,
uygulamanın kendi kullanım durumlarını (bellekte) gerçek Meta bağlayıcısına bağlar ve yerel sahte
Graph sunucusuna karşı koşar: hedeften çalışan reklama, okumaya, durdurmaya ve bitirmeye; üretim
alanından ajanın zamanladığı ve yayıncının Sayfa'ya gönderdiği paylaşıma. Gerçek bir çalıştırma
değildir (sahte sunucu Meta'nın belgelerinin söylediğini yanıtlar), ama iki tarafın birbirine
uymadığı bir adım burada düşer.

## Bütçe: genel reklam bütçesi, modül bazında harcama, durdurma (2026-11-10)

Tasarım §9; plan `docs/superpowers/plans/2026-11-10-step3-budget-and-ads.md`.

**Genel reklam bütçesi (B37).** Bir bütçe kalemi `general` işaretlenebilir (`budget.items.create` /
`update`, alan `general`): para birimli, dönemi `total` olmayan bir `ad_budget`; çalışma alanında en
çok bir tane (`409 general_exists`); tavanı onaylı stratejinin ücretli şerit tavanını aşamaz
(ikisi kalemin dönemine getirilir: gün × 7 = hafta, gün × 30 = ay; `422 above_strategy_cap`,
`details.cap` en çok ne olabileceğini söyler). Reklam kampanyaları bu kalemden çeker; kampanyaların
gerçek harcaması bu kaleme yazılır.

**Modül bazında harcama (S6).** `budget.breakdown` (`GET /api/budget/breakdown?from=&until=`,
`jeeta_budget_breakdown`; `budget.manage` ya da bir modülün iş izni): her canlı kalem için dönemde
modül modül (`ads`, `inbox`, `outreach`, `calls`, `social`) ve reklamda kampanya kampanya harcama;
hiçbir modülün yapmadığı (elle girilen) harcama `unattributed_minor`. Üç kayıt birlikte okunur:
harcama kayıtları (`module`, `campaign_id`), kesinleşmiş harcama rezervasyonları (mesaj, paylaşım) ve
bağlı reklam setlerinin günlük harcaması. Dönem verilmezse ayın başından şu ana.
Genel reklam bütçesinin satırı ayrıca `held_minor` taşır: açık reklam kampanyalarının şu an tuttuğu
(harcanmamış bütçeleri; başka kampanya alamaz), dönemden bağımsız; tutulan yoksa alan gelmez.
Aday havuzundan atılan ilk mesajlar gelen kutusunun gönderim yolundan gider ve `inbox` altında
sayılır; `outreach` yalnızca kampanya adımları ve test gönderimleridir.

**Durdurma (S7, B36).** `budget.stop` (`POST /api/budget/stop`, yalnızca panel, `budget.manage`,
insan): `{scope: "all" | {"module": "<id>"}, stopped, expected_revision}`. Yalnızca harcama durur;
para harcamayan iş sürer. Reklamı (ya da tümünü) durdurmak ücretli şeridin frenidir: bağlı reklam
setleri ve Jeeta'nın kurduğu kampanyalar sağlayıcıda duraklatılır. Diğer modüller (`inbox`,
`outreach`, `calls`, `social`) tek harcama kapısında reddedilir (`spend_stopped`,
`reserve_connector_spend`); arama başlatılmadan önce reddedilir. "Tümünü sürdür" çalışma alanı
frenini de kaldırır; tek tek durdurulan modül durdurulmuş kalır. Yanıt durma durumudur:
`{revision, all, modules, paused: [{module, title, state: "paused" | "pausing"}]}`. Her değişiklik
günlükte (`budget.stop`). `studio.brake` olduğu gibi kalır (ajan çalışanı durdurabilir).

## Reklam yönetimi (2026-11-10)

Tasarım §8. Bir hedef ve bütçeden, ajanın izleyip iyileştirdiği çalışan reklama. Ajan yalnızca karar
verir: tek bir yapılandırılmış plan teslim eder. Jeeta planı denetler, kampanyanın bütün bütçesini
her sınıra karşı tutar ve kampanyayı sağlayıcıda (reklam hesabının platformunda; aşağıda "Platformlar")
kendisi kurar: önce duraklatılmış, bütçe sağlayıcının kendi toplam bütçesi olarak (B32).

**İşlemler.**

| İşlem | Kim | Ne yapar |
|---|---|---|
| `ads.campaigns_list`, `ads.campaign_get` | `ads.work` | Açık (başlama saatine göre) ya da biten (yeniden eskiye, 50'şer) kampanyalar; biri: planı, sağlayıcıda kurulanlar, hamleler, reklam başına günlük sayılar, materyaller |
| `ads.campaign_open` | insan, `ads.manage`; yalnızca panel | `{request_key, goal, budget_minor, start_at, title?, account?, end_at?}`. Onay beklemez (S20). Genel reklam bütçesi yoksa (`no_general_ad_budget`), onaylı stratejide ücretli şerit yoksa (`no_paid_lane`) ya da bütçe genel bütçede kalandan fazlaysa (`above_general_budget`, `details.left`) reddedilir |
| `ads.campaign_propose` | ajan, `ads.work`; yalnızca MCP; onaylı strateji ister | Öneri: bir insan onaylayana dek hiçbir şey harcamaz (S24), yedi günde kendiliğinden kapanır (B16); haftada en çok bir öneri (`proposal_limit`) |
| `ads.campaign_approve`, `ads.campaign_decline` | insan, `ads.manage`; yalnızca panel | Öneriyi onaylar (para denetimiyle; yedi günü geçmişse `proposal_expired`) ya da nedeniyle reddeder |
| `ads.campaign_claim`, `ads.campaign_release` | ajan, `ads.work` | Plan bekleyen (ya da reklamı reddedilmiş) kampanyayı 30 dakikalığına alır; bırakır |
| `ads.plan_submit` | talebin ajanı; onaylı strateji ister | Planı teslim eder (aşağıda) |
| `ads.campaign_move` | `ads.work`; onaylı strateji ister | Kurulmuş kampanyanın reklamlarını değiştirir: `pause_ad`, `resume_ad`, `add_ad` (en çok 6), `fix_ad` (sağlayıcının reddettiği reklamın yerine yenisi), `none`; her biri nedeni ve sonucuyla kampanyada kalır. Tutmayan yeni reklam `409 move_refused` |
| `ads.campaign_pause` | `ads.work` | Kampanyayı nedeniyle durdurur; sağlayıcıda hemen duraklatılır. Ajan çalışanı durdurabilir |
| `ads.campaign_resume`, `ads.campaign_end`, `ads.campaign_update` | insan, `ads.manage`; yalnızca panel | Sürdürür (para denetimiyle; bütçenin durdurduğu kampanya `stopped_by_budget`), bitirir, bütçeyi ya da bitiş tarihini değiştirir (yalnızca kurulmadan önce: `already_built`) |
| `ads.ad_preview` | `ads.work` | Kurulmuş bir reklamın sağlayıcıdaki önizleme çerçevesi (`{html}`); yalnızca Meta'da, başka platformda `409 no_preview_on_this_platform` |
| `ads.breakdown` (yalnızca MCP, `jeeta_ads_breakdown`) | `ads.work` | `{campaign_id, by, since?, until?}`: kurulmuş kampanyanın sayıları tek kırılımla (saat, yerleşim, yaş, cinsiyet, yaş+cinsiyet, ülke, cihaz): harcama, gösterim, tıklama, sonuç, sonuç başı maliyet, harcama payı. Sağlayıcıdan o an okunur, saklanmaz |
| `ads.placement_check` (yalnızca MCP, `jeeta_ads_placement_check`) | `ads.work` | `{campaign_id}`: planın istediği yerleşimler ile sağlayıcının reklam setinde uyguladığı yerleşimler; `kept`, `dropped`, `added` |
| `ads.placement_controls_get` / `ads.placement_controls_set` (yalnızca MCP) | `ads.work` | `{capability_id}` / `{capability_id, excluded}`: reklam hesabının hiçbir kampanyada göstermediği yerler (hesap düzeyi yerleşim kontrolü); yalnızca daraltır |
| `ads.audiences_list` / `ads.audience_create` (yalnızca MCP) | `ads.work` | Reklam hesabının kayıtlı kitleleri; video izleyenlerden ya da başka bir kitleye benzeyenlerden yeni kitle. Bu ikisi platformun kendi kullanıcı bilgisiyle kurulur. Üçüncü tür `customer_list`: yalnızca "reklam platformuyla paylaşım" izni geçerli olan kişiler (`jeeta_inbox_ad_share_record`), e-posta ve telefonun SHA-256 özetiyle gider; aynı adla yeniden istenince liste baştan gönderilir, izni geri çeken kitleden çıkar |
| `ads.test_set` / `ads.test_read` / `ads.test_close` (yalnızca MCP) | `ads.work` | Bir kampanyanın kendi reklamları arasındaki test: soru, değişen tek şey, ölçü (`results`, `cost_per_result`, `click_rate`) ve her reklamın ulaşması gereken örneklem. Kazanan ancak her reklam örnekleme ulaşınca ve ölçünün öne koyduğu reklam için yazılır (`small_sample`, `tie`, `not_the_leader`); kazanansız bitirmek her zaman olur. Sağlayıcıda hiçbir şey değişmez |

**Durum**, ilk tutan kural: bitti → `ended`; reddedildi → `declined`; onaylanmamış öneri: yedi günü
geçti → `expired`, değilse `proposed`; üç plan reddi ya da sağlayıcının kesin reddettiği kurulum →
`held`; durduruldu → `paused`; kuruldu: etkinleştirilmedi → `building`, bir reklam reddedildi →
`rejected`, çalışan reklamların hepsi etkin → `live`, değilse `in_review`; canlı talep → `planning`;
değilse `queued`.

**Para (P4).** Kampanya bütçesi toplamdır. Kampanya açıldığı (ya da öneri onaylandığı) andan
itibaren harcanmamış bütçesi tutulur; açma, onay, plan, sürdürme ve etkinleştirme aynı kapıdan geçer
(`ads::check_money`, tek işlemde): bir insanın durdurması; genel reklam bütçesinin dönemindeki kalanı
(dönem harcaması + açık kampanyaların tuttuğu); stratejinin ücretli şerit tavanı; reklam hesabının
kendi tavanı. Bağlı reklam setlerinin bütçe hamleleri de kampanyaların tuttuğunu görür. Sağlayıcı
bütçeyi kampanyanın ömür boyu bütçesi olarak alır: Jeeta ne yaparsa yapsın ondan fazlasını harcayamaz.

**Plan.** Kapalı şema (bilinmeyen alan reddedilir): reklam hesabı, sonuç (`link_click` + site ya da
`lead_form` + form), kitle (ülkeler, yaş 18–65, cinsiyet, ilgi alanları; geniş kitlede (`broad`, Meta Advantage+) alt yaş
18–25, üst yaş 65 olmak zorundadır, çünkü Meta o kitlede üst yaşı kabul etmez), yerleşimler, bitiş (başlangıçtan
24 saat–90 gün sonra), 1–6 reklam (tek görsel, metinler, eylem çağrısı, Facebook Sayfası). Biçimi bozuk
plan `VALIDATION` döner ve ret sayılmaz. Kural bozan plan bütün bulgularıyla reddedilir
(`409 plan_refused`): özel reklam kategorisi (B33), AB ülkesi (`eu_targeting_needs_payer`), canlı
olmayan hesap ya da sayfa (çalışma alanının reklam hesabına yazılamıyorsa nedeni söylenir, B58:
`credential_scope_missing` ve gereken izin `needs`, `capability_unavailable`, `access_expired`), hesabın para birimi bütçeninkinden farklı (B24), bütçe hesabın en düşük
günlük bütçesi × gün sayısının altında, gelen kutusu kurulu değilken form (B25), onaylı stratejide
olmayan hipotez, canlı ve paylaşılabilir olmayan görsel, doğruluk denetiminden geçmeyen metin (B10).
Art arda üç ret kampanyayı insana bırakır.

**Kurulum (B11).** `ads::build`: kampanya (toplam bütçe) → form → reklam seti → her reklam için görsel,
kreatif, reklam (hepsi duraklatılmış) → etkinleştirme. Her nesnenin adı kampanyanın kimliğini taşır
(`jeeta:<kampanya>:campaign`, `:adset`, `:creative:<n>:<kuşak>`, `:ad:<n>:<kuşak>`), sağlayıcı kimliği
bir sonraki adımdan önce kaydedilir ve oluşturmadan önce o adla aranıp varsa benimsenir: kaybolan bir
yanıt ikinci bir nesne oluşturmaz. Sağlayıcının kesin reddettiği adım kurulumu söylediğiyle bitirir
(kampanya `held`); başka her hata kurulumu olduğu yerde bırakır, sonraki çalışma oradan sürer.
Durdurulmuş ya da bir sınırı aşan kampanya etkinleştirilmez.

**İzleme.** `studio_control` işi her çalışmasında: süresi dolan öneriler kapanır; kurulumlar sürer;
bir insan harcamayı durdurmuşken ya da genel reklam bütçesinin dönemi tükenmişken çalışan her kampanya
durur, bitince kendiliğinden sürer (B31); sağlayıcı durdurmayı izler. Saatte bir her kurulmuş kampanya
okunur: reklamların durumu ve inceleme notu, reklam başına günlük sayılar (sağlayıcının vermediği sayı
boştur, sıfır değil), yeni harcama genel reklam bütçesine yazılır (`module: ads`, `campaign_id`);
bitiş tarihi geçen ya da bütçesi harcanan kampanya biter. Sonuç, kampanyanın amacının sayısıdır:
form kampanyasında yalnızca `lead`, site kampanyasında yalnızca `link_click`.

**Biten kampanya sağlayıcıda susana kadar izlenir (B51).** Bir kampanya bittiğinde (insan, bütçe ya da
bitiş tarihi) sağlayıcıda duraklatılır. Sağlayıcı o an yanıt vermezse kampanya Jeeta'da biter ama
`state.note = provider_still_running` taşır: izleme duraklatmayı sağlayıcı onaylayana dek her
çalışmasında yeniden dener ve o zamana kadar kampanyanın harcanmamış bütçesi tutulmaya devam eder
(sağlayıcı hâlâ harcayabilir; başka bir kampanya o parayı alamaz). Bitişten sonraki 48 saat boyunca
kampanya saatte bir okunmaya devam eder (`SETTLE_WINDOW`): son okuma ile bitiş arasındaki ve
sağlayıcının geç bildirdiği harcama bütçeye yazılır. 48 saatten sonra bildirilen harcama yazılmaz.
Reklam yönetimi modülü kaldırılırsa çalışan her kampanya sağlayıcıda durdurulur (`module_removed`),
modül yeniden kurulunca kendiliğinden sürer.

**Etkin olmayan çalışma alanı (B52).** Çalışma alanı etkin değilken (ödemesi bekliyor ya da askıya
alınmış) paneli kapalıdır; kimse reklamı göremez ya da durduramaz. `studio_control` işi o alanlarda
yalnızca şunu yapar: Jeeta'nın kurduğu kampanyalar sağlayıcıda durdurulur (`workspace_inactive`),
harcamaları okunmaya devam eder; çalışma alanı yeniden etkinleşince kendiliğinden sürerler.

**İş listesi.** `ads_campaign_plan {campaign_id, expected_revision, rejected}` ve
`ads_campaign_review {campaign_id}` (canlı kampanya, günde bir) ajana; `ads_campaign_proposal` ve
`ads_campaign_held` reklamı yöneten insana.

**Platformlar (tasarım `2026-11-11-reklam-platformlari-design.md`, B61–B97).** Bir kampanya tek bir
reklam hesabında, yani tek bir platformda çalışır (B61); platform hesabın türünden gelir
(`AdsPlatform::of_kind`) ve kurulan kampanyada `built.platform` olarak durur. Açma, planlama, kurma,
izleme, durdurma ve para her platformda aynıdır; değişen, planın neyi taşıdığıdır. O kurallar tek bir
tablodur (`jt_app::usecases::ads::platform`) ve `ads.campaign_get` yanıtında `platforms` olarak gelir:

| | Meta (`meta_ads`) | Google (`google_ads`): arama reklamı (B68) | LinkedIn (`linkedin_ads`): tek görselli sponsorlu içerik | TikTok (`tiktok_ads`): tek görselli kaydırmalı reklam (B69) | X (`x_ads`): web sitesi kartı taşıyan tanıtılan gönderi (B92) |
|---|---|---|---|---|---|
| `page` | canlı bir `facebook_page` | alınmaz | alınmaz: reklam, reklam hesabının kendi şirket Sayfası adına konuşur (B85) | alınmaz: reklam, reklam hesabına bağlı TikTok hesabı adına konuşur (B88) | alınmaz: reklam, reklam hesabının kendi X kullanıcısı adına konuşur (B92) |
| `instagram` | isteğe bağlı | alınmaz | alınmaz | alınmaz | alınmaz |
| `material_ids` | tam bir görsel | alınmaz | tam bir görsel; JPG, PNG ya da GIF (başkası `image_type_not_taken` bulgusudur) | tam bir görsel; JPG ya da PNG | tam bir görsel; JPG ya da PNG |
| `primary_text`, `headline`, `description` | en çok 1000, 100, 100 karakter (`description` isteğe bağlı) | alınmaz | en çok 3000 ve 200 karakter; `description` alınmaz | yalnızca `primary_text`: en çok 100 karakter, emoji yok (`no_emoji`) | `primary_text` (gönderinin metni) en çok 280 karakter, yazıyla bağlantı yok (`no_link`); `headline` (kartın başlığı) en çok 70 karakter; `description` alınmaz |
| `call_to_action` | listedeki dokuz değer | alınmaz | yedi değer: `LEARN_MORE`, `SIGN_UP`, `SHOP_NOW`, `GET_QUOTE`, `SUBSCRIBE`, `APPLY_NOW`, `DOWNLOAD` | listedeki dokuz değer | alınmaz: web sitesi kartında düğme yoktur |
| `headlines`, `descriptions` | alınmaz | 3–15 başlık (en çok 30 karakter), 2–4 açıklama (en çok 90 karakter); hiçbiri iki kez | alınmaz | alınmaz | alınmaz |
| planın `keywords` alanı | alınmaz | 1–20 anahtar sözcük, her biri en çok 80 karakter ve 10 sözcük | alınmaz | alınmaz | alınmaz |
| kitle | ülkeler, bölge, şehir, yaş, cinsiyet, ilgi alanı, `broad` | yalnızca ülkeler | yalnızca ülkeler (B87) | yalnızca ülkeler (18 yaş ve üstü herkes) | yalnızca ülkeler |
| `placements` | `automatic` ya da platformlar | `automatic` (verilmezse o) | `automatic` (verilmezse o) | `automatic` (verilmezse o); yalnızca TikTok'un kendisi | `automatic` (verilmezse o); yalnızca X'in kendisi |
| sonuç | `link_click`, `lead_form` | `link_click` | `link_click` | `link_click` | `link_click` |
| süre | 24 saat – 90 gün | 72 saat – 89 gün | 24 saat – 90 gün | 24 saat – 90 gün | 24 saat – 90 gün |
| iki reklam aynı şeyi söyleyebilir mi | evet | hayır (`same_as_another_ad`): Google'da reklamın adı yoktur | evet | evet | evet |
| toplam bütçe kesin sınır mı | evet | evet | evet | evet | **hayır**: X bunu söylemiyor; Jeeta kampanyayı 15 dakikada bir okur ve bütçe dolunca kendisi durdurur (B67) |
| önizleme | var | yok | yok | yok | yok |

- Platformun almadığı bir alan verilirse plan o alanın adıyla reddedilir (`VALIDATION`,
  `field_not_for_this_platform`); gereken bir alan yoksa `required_on_this_platform`. Alan sessizce
  atılmaz. Bunlar biçim hatasıdır, ret sayılmaz.
- Platformun çalıştırmadığı bir süre (`duration_not_supported`, `least_hours` ve `most_days` ile;
  kampanyanın gerçekten başlayacağı andan ölçülür) ve hesabın en düşük bütçesinin altındaki bütçe
  (`below_the_accounts_minimum`: hesabın en düşük günlük bütçesi × gün ile en düşük toplam bütçesinden
  büyük olanı) reddedilen planın bulgusudur (B66). Bir insan kampanyayı açarken hem reklam hesabı hem
  bitiş verirse süre o an denetlenir (`VALIDATION`, `duration_not_supported`); bitişi sonradan
  değiştirirken de.
- Görseli olmayan reklamın metinleri materyalsiz doğruluk denetiminden geçer
  (`materials::check_texts`): hiçbir şeye bağlı olmayan bir metin, yalnızca doğrulanmış bir olayın
  kendi materyalinin söyleyebileceğini söyleyemez.
- Kurulum adımları her platformda aynıdır (B70): kampanya → kampanyanın altındaki düzey (Meta'da
  reklam seti, Google'da ve TikTok'ta reklam grubu, LinkedIn'de kampanya, X'te satır öğesi (line
  item); anahtar sözcükler ve
  bütçe ona da verilir) → her reklam. Görseli
  olmayan reklamda görsel adımı yoktur; kendi kreatif nesnesi olmayan platformda kreatif adımı çağrı
  yapmaz ve reklam adımı kreatifin kendisini taşır (`AdSpec.creative`).
- Tutulan (`pause_ad`) ya da yerine yenisi konan bir reklamı sağlayıcı hâlâ çalışıyor diye
  bildirirse izleme onu her okumada yeniden duraklatır (B77): duraklatma isteği sağlayıcıya ulaşmamış
  ya da sağlayıcı o an kabul etmemiş olabilir.
- Reklam yönetimi modülü, türü ne olursa olsun bağlı bir reklam hesabı ister (B62).

**LinkedIn reklam bağlayıcısı (`jt_linkedin`, B85–B87).** `linkedin_ads` hesabı LinkedIn girişiyle
bağlanır; bunun için platformun LinkedIn uygulamasında Advertising API onaylı ve
`JEETA_LINKEDIN_AD_SCOPES` açık olmalıdır. Giriş yapan üyenin kampanya yöneticisi ya da üstü rolde
olduğu, etkin ve bir şirket Sayfası adına reklam veren her reklam hesabı para birimiyle seçime
sunulur. Hiçbir çağrı LinkedIn'e karşı çalıştırılmadı; ilk gerçek kampanya sahibin kendi hesabında,
küçük bütçeyle ve o anki onayıyladır (B38). Çağrıların tamamı ve ilk gerçek çalıştırmanın
göstereceği noktalar `jt_linkedin`'in crate belgesindedir; özeti:

- **Üç düzey.** Jeeta'nın "kampanya"sı LinkedIn'de kampanya grubudur (toplam bütçe ve süre),
  altındaki düzey LinkedIn kampanyasıdır (ülkeler, süre, bütçe bir kez daha ömür boyu bütçe olarak:
  `pacingStrategy: LIFETIME`), reklam ise gönderisiyle birlikte tek çağrıda oluşturulan kreatiftir.
  Günlük bütçe hiç kullanılmaz.
- **Önce duraklatılmış.** Kampanya `PAUSED`, kreatifler taslak (`DRAFT`) olarak oluşturulur; kurulum
  bitince kreatifler, kampanya ve kampanya grubu bu sırayla etkinleştirilir. LinkedIn'in incelemesi
  kreatif taslaktan çıkınca başlar.
- **Sayfa.** Reklamın görselinin sahibi, gönderinin yazarı ve kampanyanın bağlı kurumu, reklam
  hesabının adına reklam verdiği şirket Sayfasıdır; plan Sayfa taşımaz, ayrıca bir `linkedin_page`
  bağlantısı gerekmez (B85). Bir kişi adına reklam veren hesap sunulmaz.
- **Kitle** yalnızca ülkelerdir (B87). LinkedIn ülkeyi kendi konum varlığı olarak ister ve onu koda
  göre değil ada göre verir: ad LinkedIn'in ülke kodu tablosundan alınır, arama yanıtında tam o adı
  taşıyan tek bir varlık yoksa kampanya kurulmaz (yer tahmin edilmez). Kampanyanın dili ilk ülkenin
  LinkedIn'de listelenen dilidir (yoksa İngilizce) ve kitleye de yazılır (`interfaceLocales`):
  LinkedIn'i başka dilde kullanan üyeler reklamı görmez.
- **En düşük bütçe.** LinkedIn en düşük ömür boyu bütçeyi süreye göre belirler ve yalnızca reddederken
  söyler. Bu yüzden LinkedIn'de `below_the_accounts_minimum` bulgusu yoktur: bütçe küçükse kurulum
  kampanya adımında LinkedIn'in kendi cümlesiyle durur, hiçbir şey harcanmaz, kampanya bir insanı
  bekler (B86).
- **İncelemedeki reklam.** LinkedIn incelemedeki bir kreatifin duraklatılmasını reddeder; tutma yine
  kaydedilir ve izleme, reklam çalışmaya başladığında onu duraklatır (B77).
- **Bildirim.** LinkedIn, hedefleme yapan uygulamaların arayüzünde "LinkedIn araçları kişisel
  özelliklere göre ayrımcılık yapmak için kullanılamaz" bildirimini göstermesini ister: panel bunu
  kampanya açılırken LinkedIn hesabı seçildiğinde ve LinkedIn kampanyasının sayfasında gösterir; ajan
  aracının açıklaması da söyler.

**TikTok reklam bağlayıcısı (`jt_tiktok`, B69, B88–B90).** `tiktok_ads` hesabı TikTok'un paylaşım
uygulamasıyla değil, ayrı bir uygulamayla bağlanır: TikTok for Business
(`JEETA_TIKTOK_ADS_APP_ID` / `JEETA_TIKTOK_ADS_SECRET`). Reklamveren uygulamayı TikTok'un sayfasında
yetkilendirir; yetkilendirmenin kapsadığı, etkin her reklam hesabı para birimi ve saat dilimiyle
seçime sunulur. Belirtecin süresi dolmaz. Hiçbir çağrı TikTok'a karşı çalıştırılmadı; ilk gerçek
kampanya sahibin kendi hesabında, küçük bütçeyle ve o anki onayıyladır (B38). Çağrıların tamamı,
hata kodlarının karşılığı ve ilk gerçek çalıştırmanın göstereceği noktalar `jt_tiktok`'un crate
belgesindedir; özeti:

- **Tek görselli kaydırmalı reklam.** TikTok'un kendi yerleşiminde tek görselli reklam biçimi
  yoktur; görsel oraya kaydırmalı reklam olarak gider ve müzik zorunludur (B69).
- **Müzik.** TikTok müzik önerisini en az iki görsel için verir; buradaki reklam tek görsellidir.
  Bu yüzden parça sırayla şuradan alınır: reklamverenin TikTok'un kendi araçlarında beğendiği ilk
  parça (müziği seçmek isteyen bunu orada yapar), yoksa reklam hesabının daha önce kullandığı ilk
  parça, o da yoksa TikTok'un `background` araması için bulduğu ilk parça. Üçü de boşsa reklam
  kurulmaz. Ajan parça seçmez (B91).
- **Kimin adına.** Reklam, reklam hesabına bağlı gerçek TikTok hesabı adına konuşur (TikTok kendi
  yerleşiminde ad ve avatardan oluşan kimliği artık kabul etmiyor). Bağlı ve kullanılabilir tek bir
  hesap olmalıdır; hiç yoksa ya da birden fazlaysa reklam kurulmaz (hesap tahmin edilmez). Plan
  hesap taşımaz (B88).
- **Bütçe.** Kampanyanın bütçesi hem kampanyanın hem reklam grubunun ömür boyu bütçesidir
  (`BUDGET_MODE_TOTAL`), başlangıç ve bitişle. TikTok'un alt sınırları önceden bilinir: reklam grubu
  için günde 20 ABD doları (ömür boyu bütçede bunun gün sayısı katı), kampanya için 50 ABD doları;
  her biri para biriminin TikTok tablosundaki katsayısıyla çarpılır (Türk lirasında 200 ve 500).
  Bunlar hesabın sınırlarıdır: küçük bütçe plan bulgusudur (`below_the_accounts_minimum`, B89).
- **Kitle.** Planın ülkeleri, 18 yaş ve üstü herkes, yalnızca TikTok'un kendisi. TikTok'un o reklam
  hesabına sunmadığı ülke reddedilir.
- **Metin** en çok 100 karakterdir ve emoji taşıyamaz; **görsel** JPG ya da PNG olmalıdır. İkisi de
  plan aşamasında denetlenir.
- **Yapay zekâ etiketi.** TikTok'un "yapay zekâ ile üretildi" anahtarı yalnızca özel kimlikli
  reklamda vardır; bağlı hesap adına konuşan reklam bu etiketi API'den taşıyamaz (TikTok kendisi
  etiketleyebilir) (B90).
- **Belirsizlik (önemli).** TikTok'un belgesi şunu söylüyor: "After December 31, 2026, you will no
  longer have the ability to create Manual Campaigns using the /campaign/create/ endpoint." Yerine
  gelen Smart+ kampanyaları trafik amacını desteklemiyor. Yani bu bağlayıcının kurduğu kampanya
  türü 2026 sonundan sonra API'den oluşturulamayabilir. Trafik amacının durumu TikTok'a sorulmalıdır
  (tasarım A6); yanıt olumsuzsa TikTok adımı başka bir amaçla yeniden tasarlanır.

**X reklam bağlayıcısı (`jt_x`, B67, B92–B97).** `x_ads` hesabı X girişiyle bağlanır; bunun için
platformun X uygulamasına X'in Ads API erişimi verilmiş ve `JEETA_X_AD_SCOPES` açık olmalıdır. Giriş
yapan kullanıcının kampanya kurabildiği (`ACCOUNT_ADMIN` ya da `AD_MANAGER`) ve tanıtılan gönderi
yazabildiği (hesabın adına reklam verdiği kullanıcı kendisidir ya da `TWEET_COMPOSER` izni vardır),
X'in onayladığı ve ödeyebilen tek bir ödeme aracı olan her reklam hesabı para birimi ve saat
dilimiyle seçime sunulur. Hiçbir çağrı X'e karşı çalıştırılmadı; ilk
gerçek kampanya sahibin kendi hesabında, küçük bütçeyle ve o anki onayıyladır (B38). Çağrıların
tamamı ve ilk gerçek çalıştırmanın göstereceği noktalar `jt_x`'in crate belgesindedir; özeti:

- **Toplam bütçe kesin sınır değildir (önemli).** X, kampanyanın toplam bütçesinin hiç aşılmayacağını
  söylemiyor (belgeleri fazla harcamadan yalnızca bitiş saatinden sonra gösterilen reklamlar için söz
  ediyor ve onu iade ettiğini söylüyor). Bu yüzden X'te kuralların
  `hard_budget_cap` alanı `false`'tur ve Jeeta çalışan bir X kampanyasını saatte bir değil **15
  dakikada bir** okur (`watch_minutes`); bütçe dolduğu anda kampanyayı kendisi durdurur. İki okuma
  arasında bütçeden biraz fazlası harcanabilir; X'in bildirdiği harcamanın tamamı, bütçenin üstündeki
  kısım da, genel reklam bütçesine yazılır. Panel bunu X hesabı seçilirken ve X kampanyasının
  sayfasında söyler; ajanın araç açıklaması da söyler (B67, B97).
- **Durdurma iki düzeyi de kapatır.** Jeeta'nın durdurması X'te bütçenin tek sınırı olduğu için
  kampanyanın anahtarı satır öğelerini de taşır: durdururken önce kampanya, sonra her satır öğesi
  kapatılır ve ikisi de kapanmadan durdurma tamamlanmış sayılmaz (izleme yeniden dener); sürdürürken
  önce satır öğeleri, en son kampanya açılır (B97).
- **Üç düzey.** Kampanya (toplam bütçe; X çoğu hesapta günlük bütçe de ister, o da toplamın kendisi
  verilir ki tek sınır toplam olsun), satır öğesi (line item: süre, bütçe bir kez daha toplam bütçe
  olarak, web sitesi tıklamaları, yalnızca X'in kendisi, otomatik teklif) ve reklam.
- **Reklam** iki parçadır: reklam hesabının kendi X kullanıcısı adına yazılan, yalnızca tanıtım için
  olan bir gönderi (profilde görünmez, `nullcast`) ve onun satır öğesindeki tanıtımı. Gönderi bir
  web sitesi kartı taşır: görsel, başlık ve adres. Kartta düğme yoktur; bu yüzden X'te
  `call_to_action` alınmaz. Gönderinin metni yazıyla bağlantı taşıyamaz (`no_link`): adresi kart
  taşır. Görsel yüklendikten sonra hesabın medya kitaplığına eklenir. Plan hesap taşımaz (B92).
- **Reklam kapalı oluşturulur.** X'te duraklatılmış tanıtım yoktur (var olan tanıtım, satır öğesi ve
  kampanya açıksa hemen yayınlanır). Bu yüzden reklam adımı yalnızca gönderiyi yazar; tanıtım,
  reklam açıldığında oluşturulur. Çalışan bir kampanyaya eklenen reklam, kurulum onu açmadan yayına
  girmez (B94).
- **Ödeme aracı.** Kampanya, hesabın ödeyebilen tek ödeme aracına bağlanır. Hiç yoksa ya da birden
  fazlaysa hesap sunulmaz ve kampanya kurulmaz: hangisinin ödeyeceği tahmin edilmez (B93).
- **Önce duraklatılmış.** Kampanya ve satır öğesi `PAUSED` olarak oluşturulur; kurulum bitince satır
  öğesi ve kampanya etkinleştirilir. Satır öğesi duraklatılmışken tanıtım hiçbir şey göstermez.
- **İlk gerçek çalıştırmanın göstereceği noktalar** (tasarım A7, A10–A13): Ads API'nin OAuth 2.0
  belirtecini kabul etmesi, tek seferlik görsel yüklemenin kartın istediği `media_key` değerini
  vermesi, X'in hesap ile tanıtım durumlarını bildirdiği sözcükler, satır öğesinin tıklama başına mı
  gösterim başına mı ücretlendirildiği, ve açma çağrısının biçimi.
- **Bir reklamı duraklatmak.** X'te tek bir tanıtılan gönderinin açma/kapama anahtarı yoktur: reklam,
  tanıtımı silinerek duraklatılır ve yeniden oluşturularak sürdürülür (gönderinin kendisi kalır).
  Reklamın kimliği bu yüzden satır öğesi ile gönderidir, X'in tanıtım satırı değil; günlük sayılar bir
  reklamın bütün tanıtımlarının toplamıdır (B94, B96).
- **Kitle** yalnızca ülkelerdir. X'te konumu olmayan bir satır öğesi herkese, her yerde gösterilir:
  satır öğesi adımı, her ülke satır öğesine eklenmeden yanıt vermez; yarıda kalmış bir kurulumda
  eksik ülke tamamlanır. X'in tek bir konum olarak tanımadığı ülke, hiçbir şey oluşturulmadan
  reddedilir (B95).
- **Sayılar.** X analitiği en çok yedi günlük aralık ve çağrı başına yirmi kimlik alır; günler hesabın
  kendi günüdür. Jeeta'nın istediği günler UTC günleri olduğu için aralığın bir gün öncesi ve bir gün
  sonrası da okunur: UTC'nin doğusundaki bir hesapta (Türkiye) günün ilk saatlerinin harcaması
  böylece bir gün geç okunmaz. Sonuç, karttaki bağlantıya tıklamadır (`url_clicks`). Harcama, bir
  reklamın bütün tanıtımları toplandıktan sonra mikro birimden küçük birime en yakın değere
  yuvarlanır.
- **X Ads API Sözleşmesi.** X, Ads API'yi kullanan araçlara ücret, raporlama ve markalama konusunda
  yükümlülükler getiriyor (örneğin beyaz etiketli sürümler X'in onayını ister). Bunlar kod değil
  sözleşme konusudur: başvurmadan önce sahibin okuması gerekir (tasarım §7).

**Google bağlayıcısı (`jt_google`, B68, B76).** `google_ads` hesabı Google girişiyle bağlanır
(`JEETA_GOOGLE_CLIENT_ID` / `JEETA_GOOGLE_CLIENT_SECRET`; çevrimdışı erişim, kapsam `adwords`): girişin
doğrudan eriştiği, etkin ve yönetici olmayan her Google Ads hesabı para birimi ve saat dilimiyle
seçime sunulur. Yönetici (MCC) hesabı üzerinden erişilen hesaplar bu sürümde sunulmaz. Çağrıların
tamamı `jt_google`'ın crate belgesindedir; özeti:

- **Kampanya** tek işlemde iki nesnedir: toplam bütçe (`period: CUSTOM_PERIOD`, `totalAmountMicros`,
  paylaşılmayan) ve onun üstünde arama kampanyası (`SEARCH`, `PAUSED`, "tıklamaları en üst düzeye
  çıkar", yalnızca Google Arama: Görüntülü Reklam Ağı ve arama ortakları kapalı, ülkede *bulunanlar*,
  "AB siyasi reklamı içermez" beyanı). Bütçe kampanyasız, kampanya bütçesiz kalamaz.
- **Reklam grubu** yine tek işlemdir: reklam grubu, her ülke için konum ölçütü, her anahtar sözcük için
  sıralı eşlemeli (`PHRASE`) ölçüt. Reklam grubu ülkeleri olmadan var olamaz.
- **Reklam** duyarlı arama reklamıdır. Google'da reklamın adı olmadığından, oluşturmadan önce reklam
  grubunda aynı şeyi söyleyen bir reklam aranır ve varsa benimsenir: kaybolan bir yanıt ikinci bir
  reklam oluşturmaz. Bu yüzden bir kampanyanın iki reklamı aynı şeyi söyleyemez.
- **Günler.** Google başlangıç ve bitişi hesabın saat diliminde, gün ayrıntısında alır: kampanya
  başlangıç gününün 00:00:00'ından bitiş gününün 23:59:59'una kurulur. Tam bitiş anı Jeeta'nındır
  (izleme kampanyayı bitiş saatinde duraklatır); Google'ınki yedektir, toplam bütçe her durumda
  sınırdır. Gün sayımı bir gün fazla çıkabildiği için Google'da en uzun süre 89 gündür.
- **Erişim belirteci.** Google'ın erişim belirteci yaklaşık bir saat yaşar; bağlantının kendisi ise
  yenileme belirteci kadar. Saklanan kimlik bu yüzden bitiş zamanı taşımaz (taşısaydı bağlantı her
  saat bir süre "süresi dolmuş" görünürdü); bağlayıcı her çağrı için yenileme belirteciyle bir erişim
  belirteci alır ve bitimine yakın olana dek bellekte tutar (bağlantı başına saatte bir belirteç
  çağrısı).
- **Sayılar.** Maliyet mikro birimden hesabın para biriminin küçük birimine en yakın değere
  yuvarlanır; günler hesabın kendi günüdür (sorgu bir gün önce ve bir gün sonrasını da kapsar).
- **Hatalar.** Platformun Google Cloud projesinin erişim düzeyi yetmiyorsa
  (`CLOUD_PROJECT_NOT_APPROVED_FOR_PRODUCTION` gibi) hata kiracının değil platformundur ve öyle
  söylenir; yeniden bağlanmak onu düzeltmez.

- **Kota.** Google, API işlemlerini projenin erişim düzeyine göre günlük sayar ("Explorer": günde
  2.880, "Basic": 15.000; reddedilen istekler de sayılır). Çalışan bir kampanya saatte üç okuma
  yapar (durum iki, günlük sayılar bir: günde 72), bağlı her hesap saatte bir yoklanır (günde 24).
  "Explorer" düzeyi yaklaşık otuz çalışan kampanyaya yeter; daha fazlası için "Basic" gerekir. Kota
  dolduğunda çağrılar `throttle` olarak döner ve izleme sonraki turda yeniden dener.

**Hiçbir Google çağrısı gerçek platformda
çalıştırılmadı:** alan adları Google'ın kendi REST tanımından (v26) alındı, çağrılar süreç içi sahte
sunucuya karşı sınandı. İlk gerçek kampanya sahibinin kendi hesabında yapılır (B38).

**API sürümü.** Reklam hesabına giden çağrılar Marketing API `v27.0` ile gider (B54);
`JEETA_META_GRAPH_VERSION` daha yeni bir sürüm veriyorsa onunla. Meta her sürümü yaklaşık bir yıl
sunar: `v27.0` kapanmadan önce bu çağrılar yeni sürümün belgesiyle karşılaştırılıp `jt_meta`'daki
`ADS_API_VERSION` yükseltilmelidir. Kreatifler Meta'nın ürün vitrinini reddederek kurulur (B55):
kataloğu olan bir hesapta Meta, planlanmamış ürünleri reklamın yanında kendiliğinden gösteremez.

**Bu sürümde olmayanlar.** Kurulmuş kampanyanın bütçesi ve bitiş tarihi değiştirilemez (bitirip yenisi
açılır). Kampanya sonuçları stratejinin öğrenme kayıtlarına yazılmaz. Lead formu için ad araması
yoktur: kaybolan bir yanıttan sonra ikinci bir form oluşabilir (form para harcamaz). Gerçek Meta
çalıştırması yapılmadı: sağlayıcı çağrıları `jt_meta` içinde sahte Graph sunucusuna karşı sınandı;
ilk gerçek kampanya sahibinin kendi hesabında, küçük bütçeyle ve o anki açık onayıyla yapılır (B38).

## Tasarım modülü (2026-12-08)

Pazarlama dışındaki ilk modül: bir işletmenin (bir fabrikanın) mühendisi parçayı yazıyla tarif eder,
modülün ajanı parçayı **kendi CAD motoruyla** kurar, ölçer ve atölyenin yapabildikleriyle
karşılaştırır; Jeeta sonucu saklar, panelde gösterir ve tek bir kuralı kendisi tutar: **açık bir
kontrol varken sürüm atölyeye gitmez.** Jeeta parça kurmaz, ölçmez; geometri ajanın tarafındadır
(`usecases::design`).

**Kurulum.** Modül yerleşiktir ama hiçbir alanda kendiliğinden kurulu gelmez (modül kayıt
defterinden önce açılmış alanlarda da: `legacy` bayrağı onu kurmaz). `capabilities.manage` taşıyan biri Modüller sayfasından
ya da `jeeta_modules_install` ile kurar. Kurulana kadar `design.*` işlemlerinin hepsi
`MODULE_NOT_INSTALLED` (`details.module = "design"`, HTTP 409) döner; kaldırılınca yine döner,
kayıtlar yerinde kalır. Modülün kabiliyet şartı yoktur ve strateji kapısının dışındadır: parça
tasarlamak pazarlama stratejisinin onayını beklemez. Atölyenin sınırları bir kabiliyet değil,
işletmenin bilgi bankasındaki bir karttır; ajan onu `jeeta_strategy_knowledge_get` ile okur.

**İşlemler.** Hepsi `design.work` ister (sahip ve yönetici taşır; temsilci taşımaz, özel bir role
verilebilir). Panel ikizleri aynı JSON'u döner.

| İşlem | Rota / araç | Ne yapar |
|---|---|---|
| `design.list` | `GET /api/designs`, `jeeta_design_list` | Alanın parçaları, son değişen başta (`limit` 1-200) |
| `design.get` | `GET /api/designs/{key}?version=`, `jeeta_design_get` | Parça, sürüm geçmişi ve bir sürüm (verilmezse sonuncusu): kayıt, açık maddeler, dosyalar, iş emri |
| `design.version_save` | `POST /api/designs/{key}/versions`, `jeeta_design_version_save` | Yeni sürüm; o anahtarda parça yoksa parçayı da açar. Kayıt: ölçümler, ölçü kontrolleri, atölye kontrolü, varsayımlar, yeniden kontrol için girdiler |
| `design.recheck` | `POST /api/designs/{key}/recheck`, `jeeta_design_recheck` | Son sürümün kontrollerini geometri değişmeden yeniden yazar (atölye değişince); yerini aldığı atölye kontrolü sürümün geçmişinde kalır (son 20) |
| `design.file_upload` | `POST /api/designs/{key}/files`, `jeeta_design_file_upload` | Son sürüme dosya: `step`, `glb`, `image` (PNG), `drawing` (PDF), `flat_pattern` (metin DXF), `source` (metin, en çok 10). Rol başına bir dosya; yenisi eskisinin yerini alır |
| `design.file` | `GET /api/design-files/{file_id}`, yalnızca panel | Dosyanın baytları: sayfanın 3B görünümü ve indirmeler için |
| `design.send` | `POST /api/designs/{key}/send`, `jeeta_design_send` | Son sürümü iş emri olarak atölyeye gönderir: `quantity`, `due_date`, `note`, `manual_checks_confirmed_by` |

Parçanın anahtarı küçük harfle başlar; küçük harf, rakam ve tire içerir (`motor-braketi`, 2-64
karakter). Her yazma deftere düşer (`design.version_saved`, `design.rechecked`,
`design.file_uploaded`, `design.sent`).

**Üç değerli sonuç ve açık maddeler.** Her ölçü kontrolü `passed`, `failed` ya da `unchecked` olur;
`unchecked` hiçbir yerde `passed` sayılmaz. Açık maddeleri ajan bildirmez, sunucu kontrollerden
kendisi türetir (`usecases::design::open_items`):

- kalan ölçü (`dimension_failed`) ve bakılmamış ölçü (`dimension_unchecked`),
- hiç ölçü tablosu olmaması (`no_dimension_table`),
- atölye kontrolünde kalan ya da bakılmamış madde (`workshop_failed`, `workshop_unchecked`),
- atölyeyle hiç karşılaştırılmamış olması (`workshop_not_checked`).

Uyarı (`warning`) bir şey tutmaz. Parçanın durumu buradan gelir: açık madde varsa `open_items`,
yoksa `ready`, gönderildiyse `sent`.

**Atölyeye gönderme.** Açık madde varken `CONFLICT` (`details.reason = "open_items"`, maddeler
`details.open_items` içinde) ve hiçbir şey yazılmaz. Kalan bir ölçü ya da atölye maddesi burada
kapatılamaz: ya parça değişir (yeni sürüm) ya atölyenin kartı değişir ve yeniden kontrol edilir.
Yalnızca bir aracın ölçemediği, bir kişinin yaptığı kontroller (`manual: true`) bir kişinin adıyla
(`manual_checks_confirmed_by`) kapanır; ad başka hiçbir maddeyi kapatmaz ve iş emrine kimin hangi
kontrolleri onayladığı yazılır. İş emrinin numarası `IE-{anahtar}-v{sürüm}` olur; bir sürüm en çok
bir kez gönderilir (`CONFLICT` `already_sent`) ve gönderilen sürüm bir daha yazılmaz: ne yeniden
kontrol ne dosya. Değişiklik yeni sürümdür; yeni sürüm gönderilmemiş başlar.

**Dosyalar.** En çok 20 MiB (kaynak dosyası 1 MiB); yükleme rotasının gövde sınırı 30 MB'tır.
Baytlar rolün söylediği şey olmalıdır (STEP başlığı, GLB imzası, PNG imzası, `%PDF-`, DXF'in ilk
grubu, kaynak için metin); değilse `VALIDATION`. Dosya adının söylediği türle değil rolünün türüyle
sunulur, her zaman indirme olarak (`Content-Disposition: attachment`, `nosniff`,
`Content-Security-Policy: default-src 'none'; sandbox`), önbelleğe alınmaz. Baytlar öteki dosyalarla
aynı dosya deposundadır; hiçbir satırın göstermediği dosyayı deponun temizlik işi alır, bir sürümün
gösterdiğini bırakır.

**Panel.** `/designs` parçaları, `/designs/{key}` bir parçayı gösterir: sürümler, GLB varsa
döndürülebilen 3B görünüm (three.js, ayrı yüklenen bir parça; yoksa PNG), ölçüler, ölçü ve atölye
kontrolleri, açık maddeler, dosyalar, iş emri ve gönderme formu. Sayfa birkaç saniyede bir yenilenir:
ajanın kaydettiği sürüm sayfada kendiliğinden belirir. Sayfayı yalnızca `design.work` taşıyan görür.

**Bu sürümde olmayanlar.** Jeeta'nın içinde CAD motoru yoktur; parçayı kuran ajan kendi motorunu
getirir. Montaj, dayanım analizi ve makine programı (G kodu, büküm sırası) yoktur. İş emri bir
kayıttır: atölyede bir sisteme ya da makineye gönderilmez. Sürümler silinmez.

## Fikir kaydı ve iş izi (2026-12-19)

Fikir modülünün kendi kaydı (`usecases::ideas`, göç `0079_ideas`): fikir, bir içeriğin ne
söyleyeceğidir; hiçbir şey üretilmeden önce yazılır. **Her üretim bir fikirden açılır**: ajan ya
da kişi fikri önerir ve üretimini başlatır (`ideas.start`); planlayıcının kendi tetikleriyle
(hesap sessiz kaldı, yeni materyal, özel gün) açtığı, elle ya da `studio.project_create` ile
açılan her üretim kendi fikrini hedefinden yazar (`project_create` bir `idea_id` de alır). Fikrin
**izi** saklanmaz, okunur: üretimin durumu, çıkan paylaşımlar ve ölçülen sonuçlar
(`stage`: idea, production, posted, measured). Aynı konuda aynı başlıklı fikir 30 gün içinde ikinci
kez yazılamaz (`idea_repeats`); park ve ret gerekçe ister. Her fikir `idea` kaydı olarak akışa çıkar.

| İşlem | Rota / araç | Ne yapar |
|---|---|---|
| `ideas.list` | `GET /api/ideas`, `jeeta_ideas_list` | Fikirler, en yenisi önce, her biri iziyle (`status`, `limit`, `after`), toplam, sonraki sayfa (`next_after`) ve durum sayıları |
| `ideas.get` | `GET /api/ideas/{idea_id}`, `jeeta_ideas_get` | Bir fikir ve izi |
| `ideas.propose` | `POST /api/ideas`, `jeeta_ideas_propose` | Yeni fikir (`new`); tekrar ise `idea_repeats` |
| `ideas.decide` | `POST /api/ideas/{idea_id}/decide`, `jeeta_ideas_decide` | Kabul, park, ret (gerekçeli) ya da parktan geri |
| `ideas.start` | `POST /api/ideas/{idea_id}/start`, `jeeta_ideas_start` | Fikrin üretimini açar (`content.manage`); fikir `in_production` olur |
| `ideas.hook_score` (yalnızca MCP) | `jeeta_ideas_hook_score` | Fikrin açılış cümlesini (hook), türünü ve 100 üzerinden puanını yazar; cümle değişirse eski puan düşer |
| `ideas.hooks` (yalnızca MCP) | `jeeta_ideas_hooks` | Hook kütüphanesi: her hook, türü, puanı ve paylaşımlarının ölçülen sayıları; tür başına ortalamalar |
| `ideas.hook_rule_set` (yalnızca MCP) | `jeeta_ideas_hook_rule_set` | İşletmenin en düşük hook puanı (`content.manage`); konursa puansız ya da düşük puanlı fikirden üretim açılmaz (`hook_score_missing`, `hook_score_below_minimum`). Varsayılan: kural yok |
| `ideas.board` | `GET /api/ideas/board`, `jeeta_ideas_board` | Fikirlerin dayandığı kayıtlar (`usecases::board`, göç `0092_board`): rakip, akım, kampanya, seri, etiket kümesi, aranan kelime, örnek, kanıt, yazım kuralları, hesap profili; tür verilirse alanları da |
| `ideas.board_put` | `POST /api/ideas/board`, `jeeta_ideas_board_put` | Kayıt ekler ya da değiştirir; ajanın yazdığı rakip, yazım kuralı ve indirimli ya da bütçeli kampanya kişinin onayını bekler, kişinin yazdığını ajan değiştiremez |
| `ideas.board_decide` | `POST /api/ideas/board/decide`, `jeeta_ideas_board_decide` | Onaylar ya da gerekçesiyle kapatır |

## Satış ve sipariş modülü (2026-12-19)

Satıştan sonrası: kazanılan satış bir **sipariş** olur ve işletmenin kendi aşamalarından geçer
(`usecases::sales`, göç `0078_sales`). Tek aşama listesi vardır: gelen kutusunun satışa kadarki
dokuz aşaması (etiketleri gelen kutusunun kendi sözlüğünden) ve ardından işletmenin satış sonrası
aşamaları. Hazır listeler: kişiye özel ürün, hizmet, mağaza siparişi, işletmeye satış; işletme
birini seçip değiştirir. Modül yerleşiktir ama kendiliğinden kurulu gelmez; alan kenar çubuğundan
ekler.

**Kurallar araçlardadır, ajanın talimatında değil.** Araçlar kuralı bozanı reddeder:
tutar bilgi bankasının fiyat aralığı (en büyük indirim düşülerek) dışındaysa `out_of_range`;
aşama atlanırsa `skipped_stage`; onay isteyen aşamadan siparişin son onayı `approved` olmadan
çıkılmaz (`needs_approval`), kapora isteyenden bir ödeme olmadan (`needs_payment`), tam ödeme
isteyenden tutar ödenmeden (`needs_full_payment`); tutardan fazlası ödenmez (`overpaid`). Sipariş
açılınca yolculuk gelen kutusunun kendi yoluyla kazanıldı olur, böylece müşterinin nereden geldiği
(kaynak izi) ile birlikte tek satış kaydı gelen kutusununkidir. Her adım `order` kaydı olarak akışa
çıkar. Onay kaydı (`approvals.*`) tektir: sipariş önizlemesi, tasarım, içerik, her modül aynı kaydı
kullanır (konu türü ve kimliğiyle).

| İşlem | Rota / araç | Ne yapar |
|---|---|---|
| `sales.stages_get` | `GET /api/sales/stages`, `jeeta_sales_stages_get` | Tüm aşama listesi ve hazır listeler |
| `sales.stages_set` | `PUT /api/sales/stages`, `jeeta_sales_stages_set` | Satış sonrası aşamaları bütün olarak yazar (`stages` ya da `template`); açık siparişin durduğu aşama düşerse `stage_in_use` (`inbox.manage`) |
| `sales.orders_list` | `GET /api/sales/orders`, `jeeta_sales_orders_list` | Siparişler, her biri neyi beklediğiyle (`all`, `journey_id`, `limit`) |
| `sales.order_get` | `GET /api/sales/orders/{order_id}`, `jeeta_sales_order_get` | Bir sipariş: geçmişi, onayları, sonraki aşama ve onu tutan kural |
| `sales.order_open` | `POST /api/sales/orders`, `jeeta_sales_order_open` | Sipariş açar: `journey_id`, `person_id` ya da `customer {name, phone, email}` alanlarından tam biri alıcıyı söyler, bir konuşma gerekmez; aynı `request_key` aynı siparişi döner |
| `sales.order_move` | `POST /api/sales/orders/{order_id}/move`, `jeeta_sales_order_move` | Bir sonraki aşamaya geçirir; son aşama siparişi kapatır |
| `sales.order_pay` | `POST /api/sales/orders/{order_id}/payments`, `jeeta_sales_order_pay` | Alınan ödemeyi yazar |
| `sales.order_thanks` | `PUT /api/sales/orders/{order_id}/thanks`, `jeeta_sales_order_thanks` | Biten siparişin müşterisinden video ve yorum istendiğini ya da cevabını yazar (`inbox.work`); dosya verildiyse izni 12 ay için dosyanın yanına koyar |
| `sales.order_cancel` | `POST /api/sales/orders/{order_id}/cancel`, `jeeta_sales_order_cancel` | Siparişi nedeniyle iptal eder (`inbox.manage`); satış kaydı kalır |
| `approvals.ask` | `POST /api/approvals`, `jeeta_approvals_ask` | Gösterilen sürümü onaya sunar |
| `approvals.answer` | `POST /api/approvals/{approval_id}/answer`, `jeeta_approvals_answer` | Cevabı bir kez yazar: `approved`, `changes`, `rejected`; `member` yalnızca kişidir |
| `approvals.list` | `GET /api/approvals`, `jeeta_approvals_list` | Bir konunun onayları |

## Telegram kanalı (2026-12-20)

`jt_telegram` (Bot API), `usecases::inbox::telegram`, migrasyon `0081_telegram`. İşletme BotFather'dan
aldığı bot jetonunu Bağlantılar'da girer (`telegram_bot` kimlik bilgisi, `telegram` kabiliyeti; dış
kimlik botun kimliği). Jeeta botun webhook'unu kendisi kurar (`setWebhook`, yalnız `message`), bağlantı
kaldırılınca siler (`deleteWebhook`). Bota özel sohbetten yazan müşteri gelen kutusuna düşer: kimliği
`telegram` ad alanında `<bot>:<kullanıcı>`; metin, fotoğraf, video, ses, sesli mesaj, belge, konum,
kişi kartı, çıkartma. Dosyalar `getFile` ile indirilir. Yanıt kuralları değişmeden geçerlidir (müşteri
önce yazmalı, ticari mesaj izin ister); metin en çok 4096, dosya altı yazı 1024 karakter; bir mesajda
bir dosya (fotoğraf 5 MB, diğerleri 20 MB). Otomatik yanıt da Telegram'da açılabilir. Grup sohbetleri
alınmaz. Silme hakkı Telegram olaylarını da bulur ve maskeler (`inbox_event_person`).

## Geçmiş sonuçlar modülü (2026-12-19)

`usecases::results`, migrasyon `0080_results`. Modül, bağlantılarının getirdiği `result` (reklamın günlük
harcaması, gösterim, tıklama, platformun kendi sonuç sayısı; paylaşımın ölçümü) ve `sale` (müşterinin
nereden geldiğiyle, `first_touch`) kayıtlarını kaynak başına yan yana koyar. Kaynak: `ad:<id>`,
`post:<id>`, `channel:<ad>` ya da `unknown`. Kod içinde modül adı yok: dışarıdan bağlanan bir modülün
sonuç ve satış kayıtları da aynı karşılaştırmaya girer.

Kural araçtadır: lider yalnızca hedefin örneğine (`min_sample`) ulaşan, harcaması olan en az iki kaynak
arasından seçilir; örneği az bir kaynak için öğrenme yazılmaz (`small_sample`). Öğrenilen `learning`
kaydı olarak Fikir ve kampanyaya akar. Gelen kutusu → Geçmiş sonuçlar çizgisi (satışlar) haritada
kesilebilir.

| Kullanım | Panel ve MCP | Ne yapar |
|---|---|---|
| `results.goal_get` | `GET /api/results/goal`, `jeeta_results_goal_get` | Hedef (ciro, satış, form, konuşma), en az örnek, gün |
| `results.goal_set` | `PUT /api/results/goal`, `jeeta_results_goal_set` | Hedefi değiştirir; verilmeyen aynı kalır |
| `results.pending` | `GET /api/results/pending`, `jeeta_results_pending` | Bekleyen sonuç/satış kayıtları ve son öğrenme zamanı |
| `results.compare` | `GET /api/results/compare`, `jeeta_results_compare` | Kaynaklar yan yana, toplamlar, lider ya da neden lider yok |
| `results.insight_write` | `POST /api/results/insights`, `jeeta_results_insight_write` | Öğrenileni yazar; `small_sample`, `unknown_source` reddi |

## Modül grafiği: akış (2026-12-11)

Jeeta modüllerden oluşan bir grafiktir: her modül başka modüllerin ürettiğini alır, işler ve
sonucunu bir sonrakine verir (`usecases::flow`). Bir modülün blueprint'i ne aldığını
(`consumes`) ve ne ürettiğini (`produces`) ortak bir kayıt türü listesinden seçer: `knowledge`,
`trend`, `idea`, `olay`, `material`, `content_package`, `post`, `result`, `engagement`, `lead`,
`person`, `sale`, `design` (`flow::KINDS`). Kenarlar elle çizilmez: ekli A'nın ürettiği bir tür ekli
B'nin aldığı türse A'dan B'ye bir kenar vardır.

**Hazır modüller.** Hazır modüllerin yeri kodlarıyla sabittir (`modules::builtin_flow`) ve
saklanmaz; aralarındaki akış kendi yollarından geçer (bekleyen işleri `work.pending`'ten sayılır).
Alanın kendi modülü yerini blueprint'inde taşır ve yalnızca `consumes`/`produces` değişikliğiyle
aynı kimlikle yeniden kurularak (`jeeta_modules_install`) yerini değiştirebilir.

**Konular, türler, giriş ve çıkış ekleme (2026-12-29, `usecases::topics`, ADR-0005).** Bir kayıt türü
bir konudur: türü (alanları) belli bir ad. Hazır türler `formats.rs`'tedir; alan kendi konusunu açar
(`flow.topic_save`), kendi alanlarıyla ya da var olan bir türün aynısıyla. Hazır modüller dahil her modüle
giriş ya da çıkış eklenir ve sökülür (`flow.port_set`); `waiting` şimdiye kadar yazılanları da
getirir. Hazır modül bildiği türü kendisi işler, kimin yazdığına bakmaz (`usecases::intake`): Aday
havuzu adayı kendi tekrar ve arama yasağı denetimiyle havuza alır, Gelen kutusu adaya kişi, yolculuk ve
takip görevi açar, Satış satıştan sipariş açar; Stüdyo fikirden içerik açar, Materyal kütüphanesi fikrin
çekim isteğini listesine alır, Takvim hazır paylaşımı (`post_draft`) teslimlerin denetiminden geçirip saat
bekletir, Kampanyalar ve Aramalar adayı seçilebilir kişi yapar. Hiçbir modülün kodu öbürünü adıyla aramaz:
kendi girişindeki türü sorar (`flow::hears`), bunu `jt_archtest/tests/modules_by_topic.rs` denetler. Reddettiğini nedeniyle `skipped` işaretler; bilmediği tür
modülün başında oturanı bekler. İşleme, kayıt yazıldıktan hemen sonra, kalanlar `flow_run` işinde
yapılır; modülün kendi girişinde 30 günden eskisi, eklenen girişte ise istenen bütün geçmiş işlenir.

**Modülsüz yazan ve dinleyen (`usecases::outside`).** Bir ajan (anahtarıyla) ya da bağlı bir araç, araya
modül koymadan bir konuya kendi adıyla yazar ve dinler: `flow.emit`, `flow.records`, `flow.ack` ve
`flow.port_set` araçlarında `module_id` boş bırakılınca çağıran ajanın kendisidir. İlk yazış çıkışı açar;
Akış'ta kendi kutusu ve çizgileri görünür. Kişinin söktüğü ucu ajan kendisi geri açamaz
(`capabilities.manage` ister). MCP konuşmayan bir program aynısını API anahtarıyla düz HTTP'den yapar:

| İstek | Ne yapar |
|---|---|
| `POST /mcp/topics/{konu}` | Kayıt yazar: `title`, `request_key`, `data`, `summary`, `link`, `inputs` |
| `PUT /mcp/topics/{konu}` | Bundan sonra yazılanı dinler; `DELETE` bırakır |
| `GET /mcp/topics/{konu}?limit=` | O konuda kendisini bekleyen kayıtlar, en eskisi önce |
| `POST /mcp/topics/{konu}/taken` | Kayıtları işaretler: `record_ids`, `outcome` (`used`, `skipped`), `note` |

```bash
curl -X POST https://<alan>/mcp/topics/raw_lead -H "Authorization: Bearer $JEETA_KEY" \
  -H 'Content-Type: application/json' \
  -d '{"title":"Örnek Kafe","request_key":"kart-1","data":{"name":"Örnek Kafe","city":"İzmir"}}'
```

**Servisler ve işler (`usecases::services`, `0101_service_calls`).** Servis, istek ve cevap türü belli bir
sorudur (`flow.service_save`). Soran (`flow.service_ask`) yalnız servisin adını bilir; cevaplayanı
(`flow.service_provide`) bir modül, bir ajan ya da bir kişinin seçtiği bağlı bir araçtır ve değişince bekleyen
sorular yenisine geçer. Cevaplayan yoksa `CONFLICT no_provider`, süre dolarsa `timed_out` döner. Uzun iş
(`long`) `accepted`, `progress`, `done`, `refused`, `failed` diye yürür (`flow.service_answer`); her ilerleme
süresini yeniler. `flow.jobs` servis işlerini, elle istenen araştırmaları ve materyal üretimlerini tek biçimde
listeler, `flow.job_cancel` üçünü de durdurur: başlanmış servis işi, yapan `stopped` diyene kadar `cancelling`
kalır. Üçünde de yapan ajan bıraktığını söyleyene ya da işteki süresi dolana kadar bağlı kaynak çağrıları ve
yeni soruları `called_off` ile reddedilir; araştırma ve üretimde bıraktığını aynı işi `flow.job_cancel` ile
kendisi kapatarak söyler. Bağlı aracın cevap veremediği soruda `note` nedeni söyler (`tool_unreachable` gibi,
`services::TOOL_ENDS`). Düz HTTP'den:

| İstek | Ne yapar |
|---|---|
| `POST /mcp/services/{servis}` | Sorar: `request`, `request_key`, `wait_s` |
| `PUT /mcp/services/{servis}` | Bundan sonra cevaplayan olur; `DELETE` bırakır |
| `GET /mcp/services/{servis}` | Kendisini bekleyen açık sorular |
| `GET /mcp/calls/{id}?wait_s=` | Bir sorunun durumu; `POST` ne olduğunu söyler, `DELETE` durdurur |

**Ortak kayıtlar.** Alanın kendi modülü (bir MCP aracı ya da ajanın yürüttüğü bir iş) kaydını ortak
depoya bırakır (`flow_records`); onu alan her modülün gelen kutusunda, o modül işaretleyene
(`flow_receipts`: `used` ya da `skipped`) kadar bekler. Hazır modüller alanın kendi modülünün
ürettiği kayıtları ve kendilerine eklenen girişlere gelenleri gelen kutusunda görür; ürettiklerinden bilgi bankası çerçevesi, materyal,
olay, satış (kazanılan yolculuk), aday (müşteriye dönen aday), içerik paketi (teslim edilen
içerik) ve tasarım (atölyeye giden sürüm) ortak depoya da düşer (`flow::RECORDED`). Harita her
okun üstünde üreticisinin son 7 günde bıraktığı kayıt sayısını (`moved`) gösterir; sayılmayan
hazır yol `null`, hiçbir şey geçmeyen ok kırık olarak çizilir. Bekleyen kayıtlar
`work.pending`'te `flow_inbox` olarak, modüle atanmış ajana sunulur.

| İşlem | Rota / araç | Ne yapar |
|---|---|---|
| `flow.graph` | `GET /api/flow`, `jeeta_flow_graph` | Düğümler (ne aldığı, ne ürettiği, bekleyen), kenarlar ve kimsenin beslemediği girdiler |
| `flow.records` | `GET /api/flow/modules/{module_id}/records?view=inbox\|produced\|received`, `jeeta_flow_records` | Bir modülün bekleyen, ürettiği ya da işaretlediği kayıtlar |
| `flow.emit` | `POST /api/flow/records`, `jeeta_flow_emit` | Modülün ürettiği türden bir kayıt bırakır: `title`, `summary`, `link`, `data` (en çok 32 KiB), `inputs`, `request_key` (aynı anahtar aynı kaydı döner) |
| `flow.give` | `POST /api/flow/inbox`, `jeeta_flow_give` | Bir modüle, aldığı türden bir kaydı elle verir (alanlar `flow.emit` ile aynı): yanında onu üreten bir modül olmadan da çalışır. Kayıt `given-<modül>` adına bırakılır ve modülün bekleyen işine girer |
| `flow.topic_save` | `POST /api/flow/topics`, `jeeta_flow_topic_save` | Bir konu açar ya da alanlarına isteğe bağlı alan ekler |
| `flow.pieces` | `GET /api/flow/pieces`, `jeeta_flow_pieces` | Akıştan geçen parçalar: her birinin geçtiği yol, bulunduğu yer, kimi beklediği |
| `flow.live` | `GET /api/flow/live`, `jeeta_flow_live` | Akış şu an: konular (yazan, dinleyen, hız, bekleyen), yazılıp alınanlar, çalışan ajanlar, süren işler |
| `flow.view_save` | `POST /api/flow/views`, `jeeta_flow_view_save` | Haritanın bir görünümünü saklar, adını ya da modüllerini değiştirir, kaldırır |
| `flow.port_set` | `POST /api/flow/ports`, `jeeta_flow_port_set` | Bir modüle bir konuda giriş ya da çıkış ekler, eklenmişi söker |
| `flow.service_save` | `POST /api/flow/services`, `jeeta_flow_service_save` | Bir servis açar, sözlerini değiştirir ya da kaldırır |
| `flow.service_provide` | `POST /api/flow/services/provider`, `jeeta_flow_service_provide` | Servisi kimin cevapladığını değiştirir |
| `flow.service_ask` | `POST /api/flow/calls`, `jeeta_flow_service_ask` | Servise sorar ve cevabı en çok 25 saniye bekler |
| `flow.service_answer` | `POST /api/flow/calls/answer`, `jeeta_flow_service_answer` | Sorulanın ne olduğunu söyler: kabul, ilerleme, cevap, ret |
| `flow.jobs` | `GET /api/flow/jobs`, `jeeta_flow_jobs` | Süren ve biten işler, tek biçimde |
| `flow.job_cancel` | `POST /api/flow/jobs/cancel`, `jeeta_flow_job_cancel` | Bir işi durdurur |
| `flow.ack` | `POST /api/flow/receipts`, `jeeta_flow_ack` | Bekleyen kayıtları `used` ya da `skipped` işaretler |
| `flow.runner_set` | `POST /api/flow/runners`, `jeeta_flow_runner_set` | Bir `tool_mcp` bağlantısının çalıştırıcısını kurar ya da kapatır (yalnız bir kişi): hangi modülün gelen kutusu, hangi araç, hangi argümanlar, cevabın hangi tür olarak bırakılacağı |

Okumak yetki istemez; bırakmak ve işaretlemek `flow.work` ister (sahip ve yönetici taşır). Bir
ajan yalnızca atandığı modül adına bırakır ve işaretler. Panelde **Akış** ekranı grafiği çizer;
bir modüle tıklamak yan paneli, çift tıklamak modülün kendi ekranını açar. Modül sayfasındaki
"Gelen ve giden kayıtlar" sekmesi gelen kutusunu, işaretlemeyi ve kayıt göndermeyi taşır.

**Hazır modüllerin kendi kayıtları.** Yayınlanan her gönderi (`post`, `social`), tamamlanan her
ölçüm (`result`, reklam bağlıysa `ads`, değilse `social`), gelen her mesaj ve yorum
(`engagement`, e-posta `outreach`'ten, ötekiler `social`'dan; o modül kurulu değilse `inbox`'tan) ve biten her arama (`engagement`,
`calls`) de ortak depoya düşer. İçerik ajanı
bir alanı üstlenirken (`content.area_claim`) cevabında `inputs` gelir: son 14 günün trendleri
(en çok 10) ve içeriğe gönderilip henüz işaretlenmemiş kayıtlar.

**Hazır zincir (2026-12-11).** Hazır modüller şu zinciri kurar: bilgi bankası (`strategy`) ve
geçmiş sonuçlar ile etkileşim → **Fikir ve kampanya** (`ideas`, `idea` üretir) → materyal
(`materials`, fikri alır; `material` ve `olay` üretir) → içerik stüdyosu (`content`, fikir, olay
ve materyali alır; `content_package` üretir) → takvim ve yayın (`social`; `post`, `result`,
`engagement` üretir) → reklam (`ads`; `post`, `engagement`, `result` ve `material` alır). `ideas`
modülü içerik, sosyal ya da reklam kurulunca materyal modülüyle birlikte kendiliğinden kurulur.
Planlayıcının her planladığı yuva (ücretli ya da organik gönderi) `ideas` modülünün bir `idea`
kaydı olur (anahtar `slot:{id}`, `data`'da yuva, hipotez, zaman ve kanal). Reklam ajanı bir
kampanyayı üstlenirken (`ads.campaign_claim`) cevabında `inputs` gelir: son 14 günün yayınlanan
gönderileri (en çok 10) ve sonuçları, en çok etkileşim alan önce. Trend üreten hazır bir modül
yoktur; trendler alanın kendi modülünden `ideas`'a akar.

**Çalıştırıcı: Jeeta bir MCP aracını kendisi çağırır.** Alan, kendi MCP sunucusunu `tool_mcp`
kabiliyeti olarak bağlar (https uç noktası ve bearer jetonu, dükkân MCP'si gibi
`connector.set_credentials` + `mcp_bearer`; yoklama araç listesini okuyabiliyorsa doğrular).
Bir kişi bu bağlantıya bir çalıştırıcı kurar (`flow.runner_set`, `connector_public.runner`'da
saklanır; ayrılmış anahtar). `flow_run` işi her beş dakikada, doğrulanmış her bağlantının açık
çalıştırıcısı için modülün gelen kutusunda bekleyen en çok 10 kaydı, en eskisinden başlayarak,
araca birer kez gönderir. Argümanlardaki tam `{{alan}}` dizgesi kaydın o alanıyla (JSON değeri
olarak), daha uzun bir dizgenin içindeki `{{alan}}` metniyle değiştirilir; argüman verilmezse
`title`, `summary`, `kind`, `data` gider. Cevap gelince kayıt `used` işaretlenir ve cevap,
çalıştırıcının `produces` türü verilmişse, modülün o türden kaydı olarak bırakılır (başlık ilk
satır, özet metin, `data` aracın `structuredContent`'i, `inputs` gelen kayıt). Aracın hata
bildirdiği ya da reddettiği kayıt `skipped` olur; cevabı bilinmeyen (zaman aşımı, kopan bağlantı)
kayıt da `skipped` olur ve bir daha gönderilmez, çünkü araç onu işlemiş olabilir. Araca
ulaşılamıyor ya da jetonu reddediliyorsa hiçbir şey işaretlenmez, sonraki çalışmada yeniden
denenir. Geri alma: çalıştırıcı bir göçle gelmez; eski sürüme dönmek yalnızca işin durması
demektir, saklanan `runner` alanı zararsız kalır.

## Zamanlanmış işler

`jeeta serve` bağlantıları canlı, kayıtları derli toplu tutan sabit aralıklı işler çalıştırır (yalnız
belirlenimci işler: içerik kararı vermezler). Her iş `jt_app::usecases::jobs` içinde bir fonksiyondur;
zamanlayıcı (`bin/jeeta/src/scheduler.rs`) onu aralığında, kilidinin altında çağırır.

| İş | Aralık | Ne yapar | Kilit |
|---|---|---|---|
| `refresh_tokens` | 1 saat | Süresi 7 gün içinde dolan (`connector_public.access.expires_at`; seçmek için hiçbir mühür açılmaz) her canlı bağlayıcı jetonunu ve her X jetonunu (yenileme jetonu her kullanımda döner) sağlayıcıda yeniler; yenisini eskisinin yerine mühürler, `access`'i (bitiş, kapsamlar) ondan yeniden yazar ve `reconnect_required`'ı temizler. Karşılaştır-ve-değiştir: sağlayıcıya sorulurken kabiliyetin mühürlü baytları değiştiyse (sahip yeniden bağladı, yeni kimlik bilgisi girdi, emekliye ayırdı) hiçbir şey yazılmaz. Yeni kimlik bilgisinin yazılması (veritabanı yüzünden) başarısız olursa bir kez daha denenir; yine olmazsa `error` düzeyinde günlüğe yazılır (sağlayıcı eskisini çoktan geçersiz kılmış olabilir). Sağlayıcı girişi artık kabul etmezse (`auth`) kabiliyet `unreachable` olur ve `reconnect_required` işaretlenir; günlüğe `connector.refresh_failed` (`{kind_key, error_kind}`) yalnız işaret ilk kez konduğunda yazılır. İşaretli bir Meta kabiliyeti sahibi yeniden bağlayana dek bir daha sorulmaz; işaretli bir X kabiliyeti ise her saat yeniden sorulur (iki saatlik erişim jetonu düşünce bir yoklama onu işaretler, oysa yenileme jetonu hâlâ geçerli olabilir) ve yenileme başarılı olunca hemen yoklanır, durumu olağan yoldan geri gelir. Başka bir hata hiçbir şeyi değiştirmez; olağan bir yenileme günlüğe yazılmaz | `jeeta.jobs.refresh_tokens` |
| `probe_all` | 15 dakika | Son yoklaması (`connector_public.health.at`) en az bir saatlik olan ya da hiç yoklanmamış her canlı bağlayıcı kabiliyetini (mühürlü kimlik bilgisi olan; kimlik bilgisi olmayan bir `declared` kabiliyet asla) `connector.probe`'un yaptığının aynısıyla yoklar; en çok dördü aynı anda (yoklama sağlayıcıyı beklerken kabiliyetin satır kilidini ve bir veritabanı bağlantısını tutar) | `jeeta.jobs.probe_all` |
| `netgsm_dlr_poll` | 1 dakika | İletimi kesinleşmemiş gönderilerin iş kimliklerini (en çok 50) alanın doğrulanmış SMS hatlarının kimlik bilgisiyle NetGSM iletim raporuna sorar ve duyduğu durumları kaydeder. Gönderiler M2'nin tablosundadır; o gelene dek bekleyen iş yoktur ve sağlayıcıya hiç gidilmez | `jeeta.jobs.netgsm_dlr_poll` |
| `netgsm_inbox_poll` | 1 saat | Her doğrulanmış SMS hattının NetGSM gelen kutusunu son iki saat için okur (başlangıç ve bitiş tarihi her zaman verilir) ve webhook'un kaçırdığı mesajları o hatta bağlı gelen olay olarak saklar. Kimlik webhook'unkiyle aynıdır (`netgsm-mo:<gorevid>`): webhook'un ya da önceki yoklamanın sakladığı mesaj ikinci kez yazılmaz. Yoklamanın ham gövdesi yoktur | `jeeta.jobs.netgsm_inbox_poll` |
| `rep_calls_follow` | 1 dakika | Hatta temsilci araması olan her `netgsm_pbx` için santralin görüşme kayıtlarını okur (hatta arama yoksa santrale sormaz), böylece olay göndermeyen santralde de arama bitince kapanır; iki saat sonra hâlâ kaydı olmayan arama `failed` biter | `jeeta.jobs.rep_calls_follow` |
| `netgsm_cdr_poll` | 1 saat | Her doğrulanmış `netgsm_pbx` için santralin görüşme kayıtlarını (CDR, `/netsantral/report`) son iki saat için okur ve `cdr` çağrı olayı olarak saklar; kimlik webhook'unkiyle aynıdır (`netgsm-call:<id>:cdr`), itilen kayıt ikinci kez yazılmaz. Tüketici, Jeeta'dan yapılmış bir aramanın oturumunu süre, kayıt bağlantısı ve maliyetle tamamlar. Sunucunun IP'si NetGSM hesabının izinli listesinde olmalıdır | `jeeta.jobs.netgsm_cdr_poll` |
| `iys_sync` | 1 saat | İYS izin kararlarını eşitler; beş hatadan sonra insan takip görevi açar | `jeeta.jobs.iys_sync` |
| `refresh_tenant_hosts` | 1 dakika | Active/pending_payment çalışma alanlarının canlı connector host listesinden bu instance'ın tenant egress katmanını yeniler | `jeeta.jobs.refresh_tenant_hosts` |
| `mail_inbox_poll` | 2 dakika | Doğrulanmış posta kutularında INBOX/Sent UID imleçlerini okur; olaylarla imleçleri aynı işlemde kaydeder ve gelen kutusu tüketicisini çalıştırır | `jeeta.jobs.mail_inbox_poll` |
| `purge_raw_bodies` | 1 gün | 30 günden eski gelen olayların ham gövdesini her alanda ayrı ayrı siler (`webhook::purge_raw_in`; silinemeyen alan sayılır, ötekiler yine silinir); olaylar kalır | `jeeta.jobs.purge_raw_bodies` |
| `module_snapshots` | 1 saat | Her `active` alanda, son 24 saatte bakılmamış ve değişmiş her yerleşik modülün geri konabilir kayıtlarını saklar (`records::nightly`, `module_snapshots`), 30 günü dolanları siler. Modüller tek tek işlenir: birinin hatası ötekileri durdurmaz. Günlüğe kayıt yazmaz | `jeeta.jobs.module_snapshots` |
| `purge_oauth_pending` | 1 saat | Süresi geçmiş bekleyen OAuth akışlarını siler | `jeeta.jobs.purge_oauth_pending` |
| `purge_probe_runs` | 1 gün | 30 günden eski prob kayıtlarını siler; `probe_runs` tetikleyicisi her değişikliği ve veritabanının saatine göre 30 günden genç bir kaydın silinmesini reddeder | `jeeta.jobs.purge_probe_runs` |
| `inbox_consume` | 10 saniye | Gelen olayları tek işlemde gelen kutusu kayıtlarına dönüştürür; active ve pending_payment alanlar. Ertelenen (`deferred`) bir olay, erteleme başına bir saat (en çok bir gün) sonra yeniden denenir; yedi günden eski olan bırakılır (`abandoned`, günlükte `inbox.event.abandoned`). Kaybedilmiş bir yolculuktaki arama yolculuğa işlenmez ama konuşmayı yeniden açar: `work.pending` bunu yeniden açma sorusu olarak gösterir. Bağlayıcısı olmadan saklanmış bir NetGSM olayı, türünün tek canlı kabiliyeti olunca ona bağlanır. Sesli mesaj ve otomatik arama raporları `inbox.netgsm_report` ile tüketilir | `jeeta.jobs.inbox_consume` |
| `outbox_recover` | 1 dakika | 2 dakikadan eski `sending` → `unknown` (yeniden göndermez); 5 dakikadan eski `queued` kayıtlarını iki çitli gönderim adımına verir | `jeeta.jobs.outbox_recover` |
| `call_timers` | 1 saniye | Hatta ajan araması olan alanlarda (tek bir platform okumasıyla bulunur) her aramanın zamanlayıcılarını işletir: yavaş ajana 4. ve 10. saniyede planın bekleme cümlesi, sessiz ajana her 20 saniyede planın sıradaki yedek cümlesi, yedekler bitince kapanış cümlesi ve kapatma (`agent_timeout`); en uzun süreyi aşan, arayanı sessiz kalan, 90 saniye cevapsız çalan ve köprüsü susmuş arama da senaryoyla biter. Sunucu hiçbir cümle yazmaz | `jeeta.jobs.call_timers` |
| `purge_call_commands` | 1 gün | Ses köprüsü için 7 günden önce kuyruğa alınmış komutları (onaylanmış olsun olmasın) siler; aramalar ve konuşma kayıtları kalır | `jeeta.jobs.purge_call_commands` |
| `device_bridge_health` | 1 dakika | Her alanda, on dakikadır hiçbir kaydın listelemediği (köprüsü kayıt göndermeyen ya da onu artık listelemeyen) ama hâlâ doğrulanmış görünen her telefonu `unreachable` yapar ve telefon başına bir kez `devices.bridge.offline` yazar; onu listeleyen bir sonraki kayıt telefonu yeniden doğrular. Son listelenmesinden bir dakika sonra telefon bu iş olmadan da bayattır ve komut almaz | `jeeta.jobs.device_bridge_health` |
| `device_command_expiry` | 1 dakika | Her alanda, süresi dolmuş, hâlâ `queued` ya da `leased` her telefon komutunu `expired` yapar ve her biri için `devices.command.finished` (`status: expired`) yazar, işlem başına en çok 200 komut; komut satırları hiç silinmez. Kiralanmış bir komutun geç gelen sonucu `expired`'ın yerine geçer ve ikinci bir `devices.command.finished` yazar | `jeeta.jobs.device_command_expiry` |
| `device_file_purge` | 1 saat | Her alanda, yedi günlük saklama süresi dolan cihaz dosyalarını (ekran görüntüleri, telefondan çekilen dosyalar) önce dosya deposundan, sonra kaydından siler; silinemeyen bir dosyayı geçip sonrakilere devam eder, yarıda kalan bir silme bir sonraki çalışmada tamamlanır. Günlüğe kayıt yazmaz; dosyayı anan komutlar kalır | `jeeta.jobs.device_file_purge` |
| `prospects_purge` | 1 gün | Her alanda (durumu ne olursa olsun), alanın **güncel** saklama sürelerine göre zamanı gelen adayları 500'lük partiler hâlinde (her parti kendi işleminde, çalışma başına en çok 20 parti) siler: reddedilen bir adayın sert anahtarları (telefon, e-posta, Instagram, TikTok) önce `rejected_memory_days` (365 gün) boyunca anahtarlı özet olarak hatırlanır; silinen adayın istek anahtarları da silinir; ardından süresi dolmuş red özetlerini siler. Bir şey silen her parti için bir `prospects.purged {count}` sistem kaydı yazar; hiçbir değer ya da kimlik günlüğe geçmez | `jeeta.jobs.prospects_purge` |
| `research_plan` | 1 saat | Onaylı stratejisi olan her `active` alanda, onaylı sürümün her ICP girdisine açık bir sürekli araştırma görevi açar (`Recorder::System { job: "research_plan" }`); eski sürümlerin açık sürekli görevlerinden, girdisi yeni sürümde aynı sürekli brief ile duranı yeni sürüme taşır (kimliği, sahiplenmesi ve günün sayısı kalır; `research.task_carried`, tasarım 2026-11-19 K5), ötekileri `superseded` yapar; anlık (ad-hoc) görevlere dokunmaz. Yürütme çerçevesinin kilidini alıp onun döndürdüğü sürümle çalışır, böylece bir çerçeve uygulamasıyla sırayla çalışır. Aynı iş strateji onayında ve her çerçeve uygulamasında da o işlemde çalışır. Görev başına bir `research.task_created` ya da `research.task_closed {outcome}` sistem kaydı yazar; brief metni günlüğe geçmez | `jeeta.jobs.research_plan` |
| `whatsapp_app_sync` | 5 dakika | WhatsApp Business uygulamasının yanında bağlanan her numara için (`connector_public.business_app`), active ve pending_payment alanlarda, uygulamanın kişilerini sonra sohbet geçmişini Meta'dan bir kez ister (`POST /{phone_number_id}/smb_app_data`), bağlanmadan sonraki 24 saat içinde. Her istek bir karşılaştır-ve-değiştir adımıdır: `requesting` işlenir, sağlayıcı işlem açıkken çağrılmaz; yanıt `requested` (istek kimliğiyle) ya da `refused` (nedeniyle) yazılır, meşgul ya da ulaşılamayan sağlayıcı bir sonraki çalışmada yeniden sorulur, kaybolmuş bir yanıt (`unknown`) asla yeniden sorulmaz, süresi dolan `expired` olur (doğrulanmamış bir kabiliyet sorulmaz, süresi yine dolar). Her yerleşen adım `connector.app_sync` yazar | `jeeta.jobs.whatsapp_app_sync` |
| `purge_request_keys` | 1 gün | Her alanda (durumu ne olursa olsun) süresi dolmuş istek anahtarlarını siler: 24 saatten (`REQUEST_KEY_TTL`) önce saklanmış, hiçbir tekrarın artık okuyamadığı anahtarlar (`RequestKeyRepo::purge_expired`); her alan kendi işleminde, ulaşılamayan alan sayılır, ötekiler yine silinir. Günlüğe kayıt yazmaz (anahtar yanıtı değil, yalnız bir kimliği tutar) | `jeeta.jobs.purge_request_keys` |
| `tiktok_dm_poll` | 10 dakika | TikTok mesajlarının yedeği (`usecases::inbox::tiktok`): `active` ve `pending_payment` alanlarda her doğrulanmış `tiktok_dm` kabiliyeti için TikTok'un son bir saatte etkin listelediği konuşmaları (iki türün birer sayfası) okur, en yeniden en çok onunu hesabın kendi jetonuyla geri okur ve mesajlarını gelen olay olarak saklar (`tiktok-dm:<mesaj kimliği>`: webhook'un okuduğu mesaj ikinci kez yazılmaz; ham gövde yoktur). Sağlayıcı işlem açıkken çağrılmaz | `jeeta.jobs.tiktok_dm_poll` |
| `flow_run` | 5 dakika | Modül grafiğinin çalıştırıcıları (`usecases::flow_run`): `active` alanlarda her doğrulanmış `tool_mcp` kabiliyetinin açık çalıştırıcısı, modülünün gelen kutusunda bekleyen en çok 10 kaydı araca gönderir; cevabı modülün kaydı olarak bırakır, kaydı `used` ya da `skipped` işaretler. Araç işlem açıkken çağrılmaz | `jeeta.jobs.flow_run` |
| `own_code` | 1 dakika | İşletmelerin kendi modülleri (`usecases::own_code`, `docs/adr/0004`): aynı anda en çok iki alanda, bir alan için en çok bir dakika, yeni kayıtları `on` alan modüle verir, on dakikada bir `does` adımlarını çalıştırır, `watch` uyarılarını yeniler ve kapanan sunucunun yarım bıraktığı işin sonucunu modüle söyler. Kapalı kutunun kurulamadığı sunucuda hiç çalışmaz | `jeeta.jobs.own_code` |
| `sale_report` | 30 dakika | Kazanılan satışları müşteriyi getiren reklam platformuna bildirir (`usecases::ads::conversions`): Reklam modülü kurulu `active` alanlarda, gelen kutusundan Reklam'a çizgiyle gelen ve müşterisi ilk mesajını bir reklamdan yazmış her satış, son yedi gün içindeyse bir kez Meta'ya gider (Conversions API, `business_messaging`: WhatsApp'ta reklamın tıklama kimliği, Messenger ve Instagram'da konuşmanın kişi kimliği; müşterinin sözü asla). Alınan satış `used`, bildirilmeyen nedeniyle `skipped` işaretlenir (`not_from_ad`, `too_old`, `no_click_id`, …); bağlantının izni yoksa ya da Meta meşgulse satış işaretsiz kalır ve sonraki çalışmada yeniden denenir. Messenger ya da Instagram bağlantısının kendi izni yoksa satış, izni olan Facebook sayfası bağlantısıyla gider: Messenger'da aynı sayfanın, Instagram'da Meta'nın o hesaba bağlı olduğunu söylediği sayfanın. Alınıp alınmadığı belirsiz bir gönderim asla yinelenmez. Sağlayıcı işlem açıkken çağrılmaz; `ads.sale.reported` / `ads.sale.not_reported` yazar | `jeeta.jobs.sale_report` |
| `results_watch` | 30 dakika | Geçmiş sonuçlar kurulu `active` alanlarda işletmeyi yönetenlerin aynı gün bilmesi gerekeni arar (`usecases::results::watch`): gelmeyen ölçüm, yeniden giriş isteyen ya da iki gündür okunamayan hesap, ani düşüş ya da sıçrama, yedi günden uzun bekleyen iş, her zamanki saatinde gelmeyen ajan. Bulduğunu bildirim olarak saklar, geçince kapatır; günde en çok bir e-postada toplar ve yeni yazılan raporları bağlantısıyla gönderir (`usecases::results::mail`, yerel saatle 08.00-21.00, haftalık e-postanın anahtarına uyar) | `jeeta.jobs.results_watch` |
| `knowledge_settle` | 10 dakika | `active` ve `pending_payment` her alanda, alanın kendi işleminde (tasarım 2026-11-19 §4.10.6): bilgi bankası henüz tohumlanmadıysa tohumlar; çerçevesi olmayan ama kartında metin olan bir alanda (yalnız atlanmış bir ilk kurulumdan sonra) ilk çerçeveyi yazar; çerçevenin sistem alanları bilgi bankasının söylediğinden farklıysa (kanallar `[any]` değil, bir konu `any` dışında ya da organik kadansı yok, kanal karışımı var, bütçe hatları Kurallar'ın sınırlarından farklı) her konuyu koruyarak `normalize` nedenli yeni bir sürüm yazar; artık hiçbir paylaşımın, bağlamanın, bütçe hareketinin ya da reklamın anmadığı kapanan konuları emekliye ayırır (`close`); süresi geçmiş önerileri `expired` yapar. Hiçbir ajanı uyandırmaz. `strategy.frame_applied {cause}` ve gerektiğinde `research.task_carried` yazar | `jeeta.jobs.knowledge_settle` |

- **Kilit: üst üste binme yok.** Her tıkta iş kendi kilidini ister
  (`pg_try_advisory_lock(hashtext('<kilit>'))`); kilidi başka bir koşucu (aynı ya da başka bir örnek)
  tutuyorsa o tık atlanır, beklenmez. Böylece aynı işin iki çalışması hiçbir zaman üst üste binmez. Kilit
  örneklere sıra vermez ama: her örnek kendi takvimiyle tıklar, iki örnek bir işi (birbirini beklemeden,
  ayrı zamanlarda) iki kat sık çalıştırır (X jetonu saatte iki kez döner, NetGSM dakikada iki kez
  sorulur). Birden çok örnek çalıştırıyorsanız işleri **tek bir örnekte** çalıştırın:
  ötekilerde `JEETA_JOBS_ENABLED=false`. Kilit, işlere ayrılmış küçük bir havuzdaki
  (`application_name = jeeta-jobs`, en çok iş sayısı kadar bağlantı, ilk kilit istendiğinde açılır) bir
  bağlantının oturumuna aittir ve iş bitince bırakılır; süreç ölürse Postgres kilidi oturumla birlikte
  bırakır. Bu havuz sunucunun kendi havuzundan ayrıdır: kilit tutan bir iş panelin bağlantısını almaz.
  Bağlantı havuza ancak oturumunun bu kilitlerden hiçbirini tutmadığı bilinince döner: kilit
  alınırken ya da bırakılırken iş yarıda kesilirse (görev iptali, zaman aşımı, panik) bağlantı kapatılır,
  oturum biter ve Postgres kilidi bırakır; böylece havuzda sahipsiz bir kilit kalmaz.
- **İlk çalışma** açılıştan sonra 0–30 saniyelik rastgele bir gecikmeyle gelir (birlikte açılan örnekler
  kilidi aynı anda istemesin); sonraki tıklar aralığı izler, aralıktan uzun süren bir çalışma bir sonrakini
  erteler.
- **Hatalar.** Her çalışma kendi görevinde koşar: panik olursa günlüğe yazılır, kilit bırakılır, bir sonraki
  tık işi yeniden çalıştırır (bir işin döngüsü panik olursa bir aralık sonra yeniden başlatılır). Bir
  kabiliyetin, hattın ya da alanın başarısızlığı işi durdurmaz: sayılır ve nedeniyle günlüğe yazılır;
  temizlik işleri de ulaşılamayan bir alanı sayıp ötekilere devam eder. Her çalışma tek bir özet
  satırıyla biter (`job`, `touched`, `changed`, `skipped`, `failed`): bir şey yaptıysa `info`, yapacak
  bir şey bulmadıysa `debug` (her dakika çalışan yoklama günlüğü doldurmasın); hiçbir günlük satırı,
  günlük kaydı ya da rapor kimlik bilgisi taşımaz.
- **Hangi alanlar.** `probe_all` ve NetGSM teslim raporu yoklaması (`netgsm_dlr_poll`) yalnız etkin
  (`active`) alanlar için çalışır: ödeme bekleyen ya da askıya alınmış bir alan adına bu işler
  sağlayıcıları yoklamaz. Webhook girişleri etkin ve ödeme bekleyen alanların olaylarını saklar,
  askıdaki alanların olaylarını almaz; NetGSM gelen kutusu yedeği (`netgsm_inbox_poll`) de aynı alanlar
  için çalışır, böylece ödeme beklerken webhook'un kaçırdığı mesajlar da kaybolmaz.
  `refresh_tokens` etkin ve ödeme bekleyen (`pending_payment`) alanlar için çalışır: yenileme yalnız
  var olan bir izni canlı tutar, bir ödeme beklemesi bütün hesapların yeniden bağlanmasına dönüşmemeli; askıya alınmış alan dışarıda kalır. NetGSM yoklamaları
  yalnız doğrulanmış bir SMS hattı olan alanlara girer: bu alanlar platform genelinde tek bir okumayla
  bulunur, ötekilerde hiçbir işlem (transaction) açılmaz. Temizlik işleri bütün alanlar için çalışır.
  İşlerin yazdığı günlük kayıtlarının yazarı sistemdir (`system`, `scheduler:<iş>`).
- **Kapatma.** `JEETA_JOBS_ENABLED=false` iken hiçbir iş başlamaz ve açılış bunu günlüğe yazar (birden
  çok örnekte işler yalnız birinde açık kalsın). `jeeta mcp-stdio` iş çalıştırmaz.
- **Durdurma.** SIGINT ya da SIGTERM gelince yeni hiçbir iş çalışması başlamaz; açık HTTP bağlantıları
  en çok 10 saniye boşaltılır, ardından süren iş çalışmalarına bitmeleri için en çok 30 saniye verilir,
  sonra kesilirler (kilitleri yine bırakılır). Bir jeton yenilemesi, sağlayıcının yanıtı ile yeni kimlik
  bilgisinin yazılması arasında kesilirse (X eski yenileme jetonunu o anda geçersiz kılmıştır) hesap
  yeniden bağlanmak zorunda kalabilir; bu bekleme bunu önler.
- **Açılışta** her komut (`serve` ve `mcp-stdio`) istek almadan önce çıkış izin listesinin kiracı katmanını
  kabiliyet kayıtlarından yeniden kurar: yalnız canlı bağlayıcı kabiliyetlerinin adresleri girer, emekli bir
  kabiliyetin adresleri kaydında dursa da girmez (açılış günlüğündeki `rebuilt the tenant egress tier`
  satırı alan ve adres sayısını yazar).

## Sırada ne var

Ajanın giriş noktası `jeeta_work_pending`'dir (panelde `GET /api/work/pending`, ana sayfanın verisi): stratejinin
durumu, en acil olanı başta bekleyen işler ve ajanın son görülme uyarısı. Strateji kapısından muaftır, çalışma
alanı durumu denetiminden ise alan ödeme beklerken muaftır: ajan, strateji yokken ve alan ödeme beklerken de
neyin beklediğini sorabilir; askıya alınmış bir alanda `work.*` de `WORKSPACE_INACTIVE` alır. Yalnız alanın
durumunun yapılmasına izin verdiği işler listelenir: her iş onu bitiren kullanım durumunu bilir ve o
kullanım durumu `WORKSPACE_INACTIVE` alacaksa iş gösterilmez. Ödeme bekleyen bir alanda bu yalnız
stratejinin işleridir (`consult_strategy`, `approve_strategy`); kabiliyet, bağlantı ve gelen olay işleri
ödeme sonrasına kalır (webhook'lar bu arada olayları saklamayı sürdürür, alan etkinleşince listelenir).

- **`strategy`**: `"missing"` (ne onaylı sürüm ne taslak), `{"draft_open": {"gaps": […]}}` (taslak üzerinde
  çalışılıyor), `{"submitted": {"version_id": …, "submitted_at": …}}` (taslak onay bekliyor; onay bu iki
  değeri geri gönderir) ya da `{"approved": {"number": 2}}`. Açık ya da sunulmuş bir taslak, yürürlükte onaylı
  bir sürüm olsa bile gösterilir: bekleyen iş odur.
- **`items`**: her biri `kind`, `priority` (1 en acil) ve ajan için İngilizce bir `hint` taşır; panel kendi
  metnini gösterir.

| `kind` | Öncelik | Ne zaman |
|---|---|---|
| `consult_strategy` | 1 | strateji hiç yok ya da açık (sunulmamış) bir taslak var |
| `approve_strategy` | 1 | sunulmuş bir taslak var ve soran onaylayabilir (sahip ya da yönetici + `team.manage`) |
| `verify_capability` (`capability_id`, `name`, `stale`) | 2 | ajan ya da cihazla ulaşılan, `declared` ya da `stale` okunan her kabiliyet |
| `reconnect_connector` (`capability_id`, `name`) | 1 | bağlayıcıyla ulaşılan, sağlayıcısı girişini artık kabul etmediği için (yoklama `auth` hatası, `connector_public.reconnect_required`) `unreachable` okunan her kabiliyet |
| `connect_connector` (`capability_id`, `name`) | 2 | bağlayıcıyla ulaşılan, `declared` okunan her kabiliyet (bkz. [Bağlayıcılar](#bağlayıcılar)) |
| `inbound_events` (`count`) | 2 | işlenmemiş gelen olaylar var ve soran onları işaretleyebilir (`capabilities.manage`; işaretleyemeyen bu işi görmez); `count` en çok 1000'e kadar sayılır, 1000 "en az 1000" demektir (bkz. [Gelen olaylar](#gelen-olaylar)) |
| `declare_first_capability` | 3 | emekliye ayrılmamış hiçbir kabiliyet yok |

- **`agent`**: `last_seen_at` (alanın ajan bağlantılarından en son görüleni, hiç yoksa `null`),
  `interval_minutes` (yoklama aralığı) ve `overdue` (hiç bağlantı yok ya da en son görülen aralıktan eski).
  `GET /api/agents` ve `jeeta_agents_list` her bağlantı için aynı `overdue` bayrağını verir. Panelde ana
  sayfanın ajan kartı gecikmeyi kırmızı bir uyarıyla, **Ajanlar** sayfası her bağlantının satırında
  "Gecikti" ya da "Zamanında" olarak gösterir (anahtarı iptal edilmiş bir bağlantıda göstermez).

**Ajanın yoklaması.** Ajanı uyandırmak sistemin değil kiracının işidir: ajan kendi zamanlayıcısıyla en az
yoklama aralığında bir `jeeta_work_checkin` çağırır (yanıtı `jeeta_work_pending` ile aynıdır, ama yoklayan
bağlantı o an görülmüş sayılır: geç kalmış bir ajan yokladığında `agent.overdue` `false` okur); geç kaldığında
sistem yalnızca uyarır. Yoklama yalnızca bir ajanın çağrısıdır, panelde rotası yoktur (`mcp_only`); bir kişi
çağıramaz (`403 FORBIDDEN`, `details.reason = "agents_only"`). Ajanın her çağrısı bağlantısının
`last_seen_at` alanını zaten günceller; yoklama ise bağlantı başına en çok saatte bir `work.checkin` olarak
kaydedilir (bağlantının son yoklama kaydı, yalnız `work.checkin` satırlarını tutan kısmi
`ledger_entries_agent_connection_idx` dizininden okunur; sorgu eylemi dizinle aynı sabitle adlandırır).
Yoklamanın kayıt işlemi, bekleyen işler okunmadan önce biter: eşzamanlı yoklamalar havuzdaki bağlantıları
birbirini bekleyerek tüketmez. Aralık
çalışma alanı başınadır (`workspace_policies`), 15 dakika ile bir hafta arasıdır; varsayılanı bir gündür.

| Adım | Panel | MCP aracı | İzin |
|---|---|---|---|
| Bekleyen işler | `GET /api/work/pending` | `jeeta_work_pending` | `workspace.read` |
| Yoklama (yalnızca ajan) | — | `jeeta_work_checkin` | `workspace.read` |
| Yoklama aralığı (gövde `{"minutes": 15…10080}`, varsayılan 1440) | `PUT /api/work/checkin-interval` | `jeeta_work_set_checkin_interval` | `team.manage` |

## stdio kipi

Ajanın Jeeta'yı yerel bir süreç olarak çalıştırdığı istemciler için:

```sh
JEETA_STDIO_API_KEY=jt_live_… cargo run -q -p jeeta -- mcp-stdio
```

Codex örneği:

```toml
[mcp_servers.jeeta]
command = "/yol/jeeta"
args = ["mcp-stdio"]
env = { JEETA_DATABASE_URL = "postgres://…", JEETA_SECRET_KEY = "…", JEETA_STDIO_API_KEY = "jt_live_…" }
```

- Anahtar **yalnızca açılışta** doğrulanır; süreç, kapanana kadar anahtarın o anki izinleriyle çalışır.
  Anahtarı iptal etmek ya da sahibinin rolünü düşürmek ancak bir sonraki açılışta etkili olur (ertelenmiş
  sertleştirme: HTTP uç noktası ise anahtarı her istekte yeniden doğrular).
- stdout MCP akışıdır; günlükler stderr'e gider.
- Bu kip göç uygulamaz ve operatör açmaz: veritabanı önce `jeeta serve` ile hazırlanmış olmalıdır. Diğer
  değişkenler (`JEETA_DATABASE_URL`, `JEETA_SECRET_KEY` …) `serve` ile aynı kurallarla doğrulanır;
  sağlayıcı uygulamaları ve genel adres de (yarım bir uygulama burada da açılışı durdurur), bu yüzden
  burada başlatılan bir OAuth akışı sunucununkiyle aynı yönlendirme adresini kurar.

## Test veritabanı

Veritabanına dokunan testler, `JEETA_TEST_DATABASE_URL` ile verilen yönetici (admin) adresindeki sunucuda
kendi geçici veritabanlarını açar ve siler. Docker ile yerel bir sunucu:

```sh
docker run -d --name jeeta-pg -e POSTGRES_PASSWORD=postgres -p 5432:5432 postgres:16-alpine
export JEETA_TEST_DATABASE_URL=postgres://postgres:postgres@localhost:5432/postgres
```

Testler bu değeri `.env` dosyasından değil, ortam değişkeninden okur.

Panelin HTTP yüzeyini süreç içinde süren yardımcılar (`jt_testkit::panel`) `jt_testkit`'in `panel`
özelliğinin arkasındadır; onu yalnızca testleri paneli süren `jt_panel_http` ve `jeeta` açar. Böylece
`cargo test -p jt_app` paneli derlemez; `cargo test --workspace` ise özellikleri birleştirir ve bütün
testleri çalıştırır.

Bu adresin rolü süper kullanıcı olmalıdır, ama testler bu rolle çalışmaz: her test
`jt_test_<12 onaltılık>` adlı bir veritabanı ve aynı adlı, rastgele parolalı, sıradan bir oturum rolü
(`NOSUPERUSER NOBYPASSRLS NOCREATEDB NOCREATEROLE`) açar, veritabanını o role verir, göçleri ve sorguları o
rolle çalıştırır; test bitince ikisini de siler. Yönetici bağlantısı yalnızca açma ve silme içindir. Yeni
veritabanı `template0`'dan kopyalanır; bu yüzden adres `template1` dahil herhangi bir mevcut veritabanını
gösterebilir.

## Satır düzeyi güvenlik (RLS) ve veritabanı rolleri

Kiracı tabloları (`roles`, `memberships`, `api_keys`, `agent_connections`, `ledger_entries`,
`strategy_versions`, `strategy_hypotheses`, `consultation_entries`, `capabilities`,
`capability_groups`, `capability_group_members`, `budget_items`, `capability_budget_links`,
`budget_spend_entries`, `workspace_policies`) ve `workspaces`,
`ENABLE` + `FORCE ROW LEVEL SECURITY` ile korunur: bir satır yalnızca işlem içinde `app.workspace_id` o
çalışma alanını gösterdiğinde ya da `app.platform = 'on'` olduğunda görünür ve yazılabilir. Bu ayarları
yalnızca `jt_pg`'nin `TenantTx`, `PlatformTx` ve `UserTx` işlemleri koyar.

PostgreSQL, `FORCE` olsa bile süper kullanıcılara ve `BYPASSRLS` rollerine RLS uygulamaz. **Üretimde
uygulama, `JEETA_DATABASE_URL` içinde süper kullanıcı olmayan ve `BYPASSRLS` taşımayan sıradan bir rolle
bağlanmalıdır**; aksi halde çalışma alanları arasındaki yalıtım sessizce ortadan kalkar. Tabloların sahibi
bu rol olabilir (`FORCE` sahibi de bağlar).

Bu yüzden `jeeta serve` ve `jeeta mcp-stdio`, bağlandıktan hemen sonra ve göçlerden önce
`select rolsuper or rolbypassrls from pg_roles where rolname = current_user` sorar; sonuç doğruysa rolü
adıyla söyleyen tek satırı yazdırıp `1` koduyla çıkar:

```text
jeeta: the database role `postgres` in JEETA_DATABASE_URL is a superuser or has BYPASSRLS, so row-level security would not isolate workspaces; connect as an ordinary role (NOSUPERUSER NOBYPASSRLS, see rust/README.md), or set JEETA_ALLOW_SUPERUSER=true for local development only
```

`JEETA_ALLOW_SUPERUSER=true` bu denetimi yalnızca yerel geliştirme için geçer ve her açılışta yalıtımın
uygulanmadığını söyleyen bir `WARN` satırı yazar.

Hedef düzen iki roldür: şemanın sahibi olan ve göçleri uygulayan bir **göç rolü**, ve yalnızca veri
işlemleri (`select`/`insert`/`update`/`delete`) yetkisi olan ayrı bir **çalışma rolü**. M0'da `jeeta serve`
göçleri her açılışta `JEETA_DATABASE_URL` ile kendisi uyguladığından bu rol şimdilik şemanın sahibi
olmalıdır; göçleri ayrı bir adımda göç rolüyle çalıştırmak sonraki bir kilometre taşına kalmıştır.

## Sırların mühürlenmesi

`JEETA_SECRET_KEY` M1a'dan beri kullanılır: bağlayıcı sırları (bir hesabın parolası ya da erişim jetonu)
veritabanına (`capabilities.connector_sealed`) yalnızca onunla mühürlenmiş olarak yazılır; mühürlü baytları
ya da açılmış sırrı hiçbir kullanım durumu, günlük kaydı ya da panel yanıtı geri döndürmez (bir kabiliyet
yalnızca `has_sealed_config` bayrağını taşır). Mühürleme `jt_seal` içindedir ve uygulama ona `SecretBox`
kapısından (port) ulaşır:

- Her çalışma alanının anahtarı `JEETA_SECRET_KEY`'den HKDF-SHA256 ile türetilir (tuz `jeeta-seal-v1`,
  bilgi alanı çalışma alanı kimliğinin 16 baytı). Bellekte yalnızca ana anahtar durur; türetilen anahtar
  tek bir çağrı boyunca yaşar ve ardından silinir. HKDF'nin ara anahtarını (PRK) tutan HMAC-SHA-256
  durumları da: `sha2` `zeroize` özelliğiyle derlenir, her SHA-256 durumu düşerken kendini siler.
- Biçim `v1 || nonce || şifreli metin`: bir sürüm baytı (`0x01`), her mühürde yeniden çekilen rastgele
  96 bitlik bir nonce, ardından AES-256-GCM şifreli metni ve 128 bitlik etiketi. Çalışma alanı kimliği
  ayrıca ek doğrulanmış veridir (AAD): bir alanın mühürlü sırrı başka bir alanın satırına kopyalansa
  bile açılmaz.
- Başka bir alanın, başka bir anahtarın ya da değiştirilmiş veya kesilmiş bir mührün açılması
  nedenini söylemeden `INTERNAL` "sealed data cannot be opened" ile reddedilir.
- **Anahtarı değiştirmeyin.** `JEETA_SECRET_KEY` değişirse önceden mühürlenmiş bütün bağlayıcı
  yapılandırmaları açılamaz olur ve o bağlayıcılar yeniden bağlanmalıdır; anahtar döndürme (eski anahtarla
  açıp yenisiyle yeniden mühürleme) sonraki bir kilometre taşına kalmıştır. Anahtarı yedekleyin: veritabanı
  yedeği onsuz bu sırları geri getiremez.

## Üretim notları

- Yayın ikilisi yalnızca `cargo build --release --locked -p jeeta` ile derlenir. Bir crate
  `jt_outbound`'un `test-loopback` özelliğini `[dev-dependencies]` içinde açtığında, tüm çalışma alanını
  kapsayan bir test ya da `--all-targets` derlemesi özelliği `jt_outbound`'a da katar; o derlemenin ürettiği
  `jeeta` ikilisi dış isteklerle bu makineye düz `http` ile ulaşabilir. Böyle bir ikili (`serve` de
  `mcp-stdio` da) açılışta durur ve hatada özelliği ve bu derleme komutunu adıyla söyler;
  `JEETA_ALLOW_TEST_LOOPBACK=1` bu denetimi yalnızca yerel test için geçer.
- TLS'i bir ters vekil sonlandırır; `JEETA_COOKIE_SECURE=true` (varsayılan) kalır.
- Her yanıt (panel, API, `/healthz`, MCP) `X-Content-Type-Options: nosniff`, `Referrer-Policy: no-referrer`
  ve `Content-Security-Policy: frame-ancestors 'none'` taşır; ters vekil bunları silmemeli.
- Sunucuya ulaşılan genel ad `JEETA_ALLOWED_HOSTS` içinde olmalıdır; `JEETA_BIND` döngü adresi değilse
  (ör. `0.0.0.0:8080`) bu değişken boşken açılış durur.
- `JEETA_LOG_FORMAT=json` her olayı tek satırlık JSON olarak stderr'e yazar.
- Süreç yöneticisinin durdurma süresi 40 saniyeden uzun olmalıdır: 10 saniyelik HTTP boşaltması ve
  süren zamanlanmış işler için 30 saniye (bkz. [Zamanlanmış işler](#zamanlanmış-işler)).
- Birden çok örnek aynı veritabanını kullanıyorsa zamanlanmış işleri yalnız birinde açık bırakın
  (ötekilerde `JEETA_JOBS_ENABLED=false`).

## Denetimler

```sh
make check   # fmt + lint + doc + deny + test (JEETA_TEST_DATABASE_URL gerekli)
```

| Hedef | Komut |
|---|---|
| `make fmt` | `cargo fmt --all -- --check` |
| `make lint` | `cargo clippy --locked --workspace --all-targets -- -D warnings` |
| `make doc` | `RUSTDOCFLAGS="-D warnings" cargo doc --locked --workspace --no-deps` |
| `make deny` | `cargo deny --locked check` |
| `make test` | `cargo test --locked --workspace` |
| `make dev` | `cargo run --locked -p jeeta -- serve` |
| `make panel-install` / `panel-test` / `panel-build` | `panel/` içinde pnpm |
| `make sweep` | `cargo sweep --time 1` (bir günden eski `target/` çıktılarını siler) |

CI (`.github/workflows/rust.yml`) `rust/**` ya da iş akışı dosyası değiştiğinde, `main` ve `design/**`
dallarına gönderimde, her çekme isteğinde ve elle başlatıldığında çalışır: `rust-checks` (fmt, clippy, doc,
cargo-deny), `rust-test` (PostgreSQL 16 hizmetiyle `cargo nextest run --workspace`, testler üç koşucuya
bölünür; belge testleri için
`cargo test --workspace --doc` ve `make smoke-productisation`), `rust-production-build` (tek
`cargo test --locked -p jt_outbound --test production_build` çalıştırması) ve `panel` (`pnpm install
--frozen-lockfile`, `pnpm test`, `pnpm typecheck`, `pnpm build`). Paketlenmiş adayı çalıştıran tek test
(`m4_deployment`'ın `production_build_refuses_test_loopback`'i) `release-artifact`'in paketini bekleyen
`rust-release-binary`'de koşar. `release-artifact`, ses ve cihaz köprüleri ve `production-worker` her
gönderimde çalışır, bir çekme isteğinde ise yalnız kendilerini besleyen dosyalar değiştiğinde (`changes`
işi). Önbellekleri yalnız `main` ve `design/**` gönderimleri yazar, çekme istekleri taban dalınkini okur.
GitHub bir çekme isteğine yalnız taban dalın ve `main`'in önbelleğini açar: tabanı başka bir özellik dalı
olan (yığılmış) bir çekme isteği önbellek bulamaz ve soğuk derler (`main`'de bu iş akışı henüz yok), bu
yüzden çekme isteklerini `design/jeeta-refinement`'e açın.
`fmt` dışındaki her `cargo` komutu, CI'da da `make` ile de
(`make dev` dahil), `--locked` çalışır: `Cargo.lock` yeniden çözümlenmez, kilit dosyası güncel değilse iş
durur (bir bağımlılık değiştiğinde kilit dosyasını bir kez düz `cargo build` ile güncelleyip işleyin).

**Disk düzeni.** Her farklı `cargo` çağrı biçimi (paket kümesi, özellik kümesi, profil) bağımlılık
ağacının ve test ikililerinin kendi kopyasını `target/` altına üretir: bir `-p` alt kümesi ya da başka bir
özellik kümesi ağacı yeniden derler ve diskte ayrı yer tutar. Bu yüzden tam olarak Makefile'ın biçimlerini
kullanın: `cargo test --locked --workspace`, `cargo clippy --locked --workspace --all-targets -- -D warnings`
ve tek `cargo test --locked -p jt_outbound --test production_build` çalıştırması; `-p` alt kümeleri değil.
Kök `Cargo.toml`'daki `[profile.dev] debug = "line-tables-only"` test ikililerini küçük tutar. İş gününün
sonunda `make sweep` (bir kez `cargo install cargo-sweep` gerekir) ya da `cargo clean` çalıştırın.

## Sınırlar

Crate sınırları iki yerden denetlenir; ikisi de `make check` içinde çalışır:

- `crates/jt_archtest`: alan (domain) crate'leri (`jt_tenancy`, `jt_ledger`, `jt_strategy`, `jt_capability`)
  yalnızca `serde`, `serde_json`, `uuid`, `time`, `thiserror` ve birbirlerini (`jt_tenancy`, `jt_ledger`)
  kullanır; `jt_app` hiçbir adaptöre bağlı değildir; `reqwest` yalnızca `jt_outbound`'da (başka hiçbir
  paket, ikili dahil, ona bağlı değildir ve onu manifestinin bağımlılık bölümlerinde ya da herhangi bir Rust
  kaynağında anmaz; tek istisna `jt_mcp`'nin `[dev-dependencies]` içindeki MCP test istemcisidir), sağlayıcı
  bağdaştırıcıları (`jt_meta`, `jt_netgsm`, `jt_x`) yalnız `jt_outbound` üzerinden çıkar ve hiçbir HTTP
  istemcisi ya da soket adlandırmaz, sabit çıkış adresleri (`FIXED_HOSTS`) belgelenen kümenin birebir
  aynısıdır; `sqlx` yalnızca
  `jt_pg`'de (havuz kurmak için `jt_testkit` ve `jeeta`'da da), şifreleme ve anahtar türetme kütüphaneleri
  (`aes-gcm`, `hkdf`) yalnızca `jt_seal`'de bulunur; `jt_outbound`'un `test-loopback` özelliğini yalnız
  `[dev-dependencies]` bölümleri açar, `bin/jeeta` hiç açmaz. Aynı crate kapı kurallarını da sabitler: strateji
  kapısından yalnızca `auth.`, `workspace.`, `team.`, `roles.`, `api_keys.`, `agents.`, `platform.`,
  `strategy.`, `capability.`, `budget.`, `work.`, `connector.`, `events.` önekli kullanım durumları ve
  `ledger.list` muaf olabilir;
  çalışma alanı durumu denetiminden her durumda tam olarak `auth.`, `workspace.`, `platform.` önekliler,
  yalnız `pending_payment` iken de tam olarak `strategy.`, `work.` önekliler muaftır (her `connector.*` ve
  `events.*` kullanım durumu strateji kapısından muaf, durum denetimine tabidir); panel rotaları ve
  MCP araçları kataloğun tam karşılığıdır, MCP'ye özgü tek kullanım durumu `work.checkin`'dir ve kayıt
  60 araç tutar (M1a sonundaki 47'ye M1b'de `connector` 7, `events` 3, `capability` 1 ve `budget` 2
  eklendi). Webhook kapısı (`jt_webhook`) panel gibi bir axum adaptörüdür: izin listesi `jt_app`,
  alan crate'leri, sağlayıcı bağdaştırıcılarının ayrıştırıcıları, `axum`, `http-body-util`, `url` ve
  `tracing`'dir; hiçbir HTTP istemcisi ya da veritabanı crate'i adlandırmaz.
- `deny.toml`: aynı HTTP istemcisi ve `sqlx` kuralları (`reqwest` dışında hiçbir HTTP istemcisi, `ureq`,
  `isahc`, `surf`, `attohttpc`, `curl`, ağacın hiçbir yerinde bulunmaz) ile yapay zekâ, medya üretimi, ses
  tanıma ve ses sentezi sağlayıcı kütüphanelerinin bağımlılık ağacının hiçbir yerinde bulunmaması; lisans,
  güvenlik bildirimi ve kaynak denetimleri. Bir crate'in iki sürümü yalnızca `[bans] skip` listesinde
  nedeniyle yazılıysa kabul edilir (ör. `sqlx` 0.8'in kullandığı önceki RustCrypto kuşağı: `hkdf` 0.12,
  `hmac` 0.12, `sha2` 0.10, `digest` 0.10); `cargo deny check` uyarısız geçer.


## Gelen kutusu çekirdeği (M2a)

Aşağıdaki 30 işlem panel ve MCP üzerinde aynı JSON gövdesini döndürür. Hepsi etkin çalışma
alanı ister; `pending` ve `context` dışındakiler onaylı strateji de ister. Günlük çalışma `inbox.work`; sözlük, sahip atama ve
birleştirme işlemleri `inbox.manage` gerektirir.

| İşlem | Panel | MCP | Risk / izin |
|---|---|---|---|
| Kişi arama (`q`, `limit`) | `GET /api/inbox/people` | `jeeta_inbox_people_search` | READ / `inbox.work` |
| Kişi, kimlikler, açık yolculuk, konuşmalar | `GET /api/inbox/people/{person_id}` | `jeeta_inbox_people_get` | READ / `inbox.work` |
| Kişi eşleştir/oluştur | `POST /api/inbox/people` | `jeeta_inbox_people_create` | WRITE / `inbox.work` |
| Alıcı türü (işletme/bireysel) | `POST /api/inbox/people/{person_id}/kind` | `jeeta_inbox_people_set_kind` | WRITE / `inbox.work` |
| Kimlik ekle / birleştirme öner | `POST /api/inbox/people/{person_id}/identities` | `jeeta_inbox_identities_add` | WRITE / `inbox.work` |
| Yolculuk aç | `POST /api/inbox/people/{person_id}/journeys` | `jeeta_inbox_journeys_open` | WRITE / `inbox.work` |
| Yolculuk, son 50 olay, görevler, notlar | `GET /api/inbox/journeys/{journey_id}` | `jeeta_inbox_journeys_get` | READ / `inbox.work` |
| Yolculuk olayı | `POST /api/inbox/journeys/{journey_id}/events` | `jeeta_inbox_events_report` | WRITE / `inbox.work` |
| Süreç sahibi ata/kaldır | `POST /api/inbox/journeys/{journey_id}/owner` | `jeeta_inbox_journeys_assign_owner` | WRITE / `inbox.manage` |
| Kayıp nedenlerini oku | `GET /api/inbox/lost-reasons` | `jeeta_inbox_lost_reasons_list` | READ / `inbox.work` |
| Kayıp nedeni düzenle | `PUT /api/inbox/lost-reasons` | `jeeta_inbox_lost_reasons_set` | WRITE / `inbox.manage` |
| Durum etiketlerini düzenle | `PUT /api/inbox/status-labels` | `jeeta_inbox_status_labels_set` | WRITE / `inbox.manage` |
| Birleştirme önerilerini listele | `GET /api/inbox/merges` | `jeeta_inbox_merges_list` | READ / `inbox.manage` |
| Birleştir (`{keep}`) | `POST /api/inbox/merges/{merge_id}/apply` | `jeeta_inbox_merges_apply` | WRITE / `inbox.manage` |
| Birleştirmeyi geri al (`{confirm:true}`) | `POST /api/inbox/merges/{merge_id}/undo` | `jeeta_inbox_merges_undo` | DESTRUCTIVE / `inbox.manage` |
| Birleştirme önerisini reddet | `POST /api/inbox/merges/{merge_id}/refuse` | `jeeta_inbox_merges_refuse` | WRITE / `inbox.manage` |
| Görev oluştur (`{title,due_at,assignee?}`) | `POST /api/inbox/journeys/{journey_id}/tasks` | `jeeta_inbox_tasks_create` | WRITE / `inbox.work` |
| Görevi tamamla | `POST /api/inbox/tasks/{task_id}/complete` | `jeeta_inbox_tasks_complete` | WRITE / `inbox.work` |
| Görev kuyruğunu oku (`queue`, `assignee`) | `GET /api/inbox/tasks` | `jeeta_inbox_tasks_list` | READ / `inbox.work` |
| Not ekle (`{text}`) | `POST /api/inbox/journeys/{journey_id}/notes` | `jeeta_inbox_notes_add` | WRITE / `inbox.work` |
| `pending` | `GET /api/inbox/pending` | `jeeta_inbox_pending` | READ / `inbox.work` |
| `context` | `GET /api/inbox/conversations/{conversation_id}/context` | `jeeta_inbox_context` | READ / `inbox.work` |
| `conversations.list` | `GET /api/inbox/conversations` | `jeeta_inbox_conversations_list` | READ / `inbox.work` |
| `conversations.get` | `GET /api/inbox/conversations/{conversation_id}` | `jeeta_inbox_conversations_get` | READ / `inbox.work` |
| `messages.list` | `GET /api/inbox/conversations/{conversation_id}/messages` | `jeeta_inbox_messages_list` | READ / `inbox.work` |
| `message_media` | `GET /api/inbox/messages/{message_id}/media` | `jeeta_inbox_message_media` | READ / `inbox.work` |
| `message_original` | `GET /api/inbox/messages/{message_id}/original` | `jeeta_inbox_message_original` | READ / `inbox.work` |
| `take_over` | `POST /api/inbox/conversations/{conversation_id}/take-over` | `jeeta_inbox_take_over` | WRITE / `inbox.work` |
| `hand_to_agent` | `POST /api/inbox/conversations/{conversation_id}/hand-to-agent` | `jeeta_inbox_hand_to_agent` | WRITE / `inbox.work` |
| `snooze` | `POST /api/inbox/conversations/{conversation_id}/snooze` | `jeeta_inbox_snooze` | WRITE / `inbox.work` |
| `unsnooze` | `POST /api/inbox/conversations/{conversation_id}/unsnooze` | `jeeta_inbox_unsnooze` | WRITE / `inbox.work` |
| `close` | `POST /api/inbox/conversations/{conversation_id}/close` | `jeeta_inbox_close` | WRITE / `inbox.work` |
| `reply` | `POST /api/inbox/conversations/{conversation_id}/reply` | `jeeta_inbox_reply` | WRITE / `inbox.work` |

`reply`: `{text,intent:"reply"|"commercial",request_key?}`. Ticari gönderim güncel izin ve bastırma kayıtlarını iki çitte denetler.
Yanıt penceresi aynı konuşmadaki son gelen mesajdan itibaren 24 saattir. İki gönderim çiti
kayıp yolculuk, silinmiş/birleştirilmiş kişi, canlı kabiliyet ve yürütücü neslini denetler.
İnsan yanıtı yürütücüyü değiştirmez. Niyet, sağlayıcı çağrısından önce kalıcıdır; çağrı sırasında
veritabanı kilidi tutulmaz. Sonuç ve sistem `replied` olayı birlikte kaydedilir. Çağrı sırasında
terminal olan yolculuk değişmez; kabul edilmiş mesaj `sent` kalır ve `inbox.sent_after_terminal`
yazılır. Geç kabul, daha yeni gelen mesajı veya operatörün konuşma durumunu değiştirmez; gönderim
zamanı ilk denemenin zamanıdır. Kurtarma, göndermeden önce strateji onayını yeniden denetler.
Belirsiz gönderim `unknown` olur ve otomatik yeniden gönderilmez. Aynı çalışma alanındaki
`request_key` 24 saat boyunca kayıtlı yanıtı döndürür; sürmekte olan isteğin yanıtı `queued` olabilir.
`SendIntent` şimdilik uygulamanın `usecases::inbox::replies` modülündedir.

`people.create`: `{display_name, identities:[{channel,value,capability_id?}], source}`.
Başında `+` olmayan 10 haneli telefonlar Türkiye ulusal numarası sayılır: `532 123 45 67` → `+905321234567`; `0532…`, `90532…` ve `+90532…` aynı kimlikle eşleşir.
Telefonlar SMS/WhatsApp/arama arasında ortak, opak kimlikler kabiliyetin dış hesap kimliğiyle
kapsamlıdır. Çakışan kimlikler kişi verisini taşımaz; `identity_split` hatası iki kişi kimliğini ve
kalıcı birleştirme önerisini verir. İlk temas değişmez; kişi, ilk yolculuk ve kimlikleri tek işlemde
oluşturulur. Gelen mesajda kendi kanalının eşleşmesi önceliklidir.

`events.report`: `{kind,idempotency_key,payload}`. Dışarıdan yalnızca `call_made`,
`appointment_booked`, `meeting_held`, `quote_accepted`, `won`, `lost`, `snoozed`, `reopened`
raporlanır. `lost` yükü `{reason_key}`, `won` yükü `{product,amount_minor,currency}`,
`call_made` yükü `{connected}`, `snoozed` yükü `{until}`; ötekiler `{}` alır.
Kayıp nedeninin o andaki etiketi olayda korunur. Aynı çalışma alanında aynı anahtarın tekrarı
etkileri çalıştırmaz ve `inbox.event.duplicate` yazar; yeni anahtarla ikinci Won terminal
`CONFLICT` olur. Lost konuşmaları kapatır, açık görevleri iptal eder; Won açık görevleri tamamlar.
Değişiklik, etkiler ve günlük aynı veritabanı işlemindedir. Yeniden açma, insan sahip/yönetici ve
`inbox.manage` ister; Won yeniden açılmaz, yeni yolculuk `repeat` kaynağını alır.

`status_labels.set`: `{labels:{new:"Yeni",won:"Kazanıldı"}}`; yalnızca dokuz sabit durum
anahtarı kabul edilir. Etiketler çalışma alanı politika satırında saklanır; diğer politika alanları
korunur. Harita tamamen değiştirilir, boş harita varsayılan etiketlere döner. Bilinmeyen anahtarlar
ve boş etiketler `VALIDATION` verir; günlük yalnızca değiştirilen durum anahtarlarını içerir.

Birleştirmede `keep` kalan kişiyi seçer; iki kişinin de açık yolculuğu varsa işlem
`CONFLICT` / `two_open_journeys` döner. Kimlikler, yolculuklar, görevler ve notlar taşınır;
aynı kabiliyetteki konuşmaların eskisi kalır ve mesajlar korunur. Kalan kişinin ilk temas bilgisi
korunur. Geri alma en fazla 30 gün içinde ve `confirm: true` ile yapılır; birleşmeden sonra
kalan kişi, yolculuk veya konuşma değişmişse `CONFLICT` / `edited_after_merge` döner.
Aynı sağlayıcı mesaj kimliği iki konuşmada bulunursa her iki mesaj saklanır; çakışan kimliklerden
biri birleştirme süresince boş bırakılır, geri almada özgün kimliği yüklenir. Birleştirme zaman
damgası kilitlenen kayıtların son değişiklik zamanından ileridir; aynı zamanla gelen ikinci
bir birleştirme önceki geri alma korumasını silemez.

Görevlerde varsayılan `queue=due_24h`, şu andan 24 saat sonrasına kadar olanları (iki sınır dahil)
gösterir; `overdue` şu andan önceki görevleri, `all` zaman sınırı olmadan görevleri getirir.
`assignee` isteğe bağlı kullanıcı filtresidir. Not metni işlem defterine yazılmaz.

Conversation and message lists return `{items,next_cursor}` with stable keyset pagination (default 50, maximum 499). Pass `next_cursor` unchanged to continue. Conversation queues: `ours`, `unassigned` (human executor without a user, excluding closed), `snoozed`, `all`. Takeover requires a human principal and increments the executor generation; hand-to-agent also increments it. Snooze accepts a future RFC3339 `until`; unsnooze returns to `ours`. Reply accepts `{text,intent:"reply"|"commercial",request_key?,subject?,in_reply_to?,references?}`; commercial intent requires effective consent and no suppression. Human replies preserve the executor.

### Gelen olay tüketicisi (`inbox@1`)

`inbox_consume`, 10 saniyede bir `jeeta.jobs.inbox_consume` kilidi altında
`active` ve `pending_payment` alanlarda çalışır; strateji onayı gerektirmez.
`list_for_consumer("inbox@1", cursor, 100)` üzerinden sayfalar. Her olayın talebi
(`try_claim`), kişi/kimlik, konuşma, mesaj, yolculuk olayı ve tüketim sonucu tek
alan işleminde yazılır. Hata hepsini geri alır; yalnız hata kodu günlüğe yazılır,
sonraki olaylar devam eder, başarısız olay bir sonraki taramada yeniden denenir.
`events.ack` yalnız görülme bilgisidir; alan tüketimini atlatmaz.

WhatsApp, Messenger/Instagram ve NetGSM SMS mesajları gerçek adaptör payload'larından
okunur. Telefon kimliği SMS/WhatsApp/aramada ortaktır; opak kimlikler kabiliyetin
harici hesap kimliğiyle kapsamlanır. Her yeni inbound mesajdan sonra aynı işlemde
`MessageRepo::record_inbound_sender(message_id, sender_identity_id)` çağrılır;
normalleştirilmiş/hesapla kapsamlanmış kimlik, mesajın gönderenini kaydeder ve en son
gelen mesaja göre `last_inbound_identity_id` değerini günceller. Geç gelen eski mesaj
ve tekrar teslim, daha yeni göndereni değiştirmez; ayrı bir gönderen kaydı tutulmaz.
Etkinlik ve mesaj zamanı RFC3339 `payload.occurred_at` değerinden alınır; değer yoksa,
geçersizse veya `received_at` değerinden beş dakikadan fazla ilerideyse `received_at`
kullanılır. Yanıt kontrolü de kabul edilen beş dakikalık saat farkını tanır.
Gecikmiş eski mesaj, 24 saatlik yanıt penceresini yenilemez.
Page/Instagram profil kabiliyetine yönlenen Meta mesaj/echo/raporları, aynı çalışma
alanı ve harici hesaptaki emekliye ayrılmamış `messenger`/`instagram_dm` kardeşine
çözülür; kardeşi bulunmayan olay ertelenir.
Mesaj kimliği sağlayıcının mesaj kimliği,
yolculuk anahtarı `inbound:<event_id>` olur. Lost mesajı aynı yolculuğu korur ve
konuşmayı Ours/Human{None} yapıp executor neslini artırır; Won sonrası yeni Repeat
yolculuğu açılır, kişinin ilk kaynağı değişmez. Echo, mevcut gönderiyi eşler veya
bilinen konuşmaya System outbound yazar; teslim raporları eşleşen gönderiyi günceller.
Echo makbuzdan önce gelirse, aynı metinli ve henüz harici kimliği olmayan `sending`
gönderiye (veya son beş dakikada `sent` olmuş gönderiye) kimliği bağlar; yazarını korur.
Kaydedilmiş `fence_snapshot.send_at` echo'nun alınma zamanını geçemez; kuyruk zamanı
tek başına eşleşme kanıtı değildir. Teslim sonucu, sonradan dönen kabul makbuzu veya
belirsiz ağ hatası tarafından düşürülmez.
Birden fazla aday varsa tahmin etmek yerine erteler. Makbuz aynı kimliği tekrar
kaydedebilir. `MessageRepo::find_by_external_id` çalışma alanı/kabiliyet kapsamında
indeksli arar; rapor ve echo eşlemesi tüm konuşma/mesaj geçmişini taramaz.

NetGSM PBX olayları `unique_id` ile ilişkilendirilir. `inbound_call`/`answer`
konuşma etkinliğini günceller; Hangup, `call:<unique_id>` anahtarıyla tek `call_made`
yazar. Kısmi etkinlik, sürümler arasında sabit `inbox.pbx_activity` talebiyle
yalnız bir kez uygulanır. Aynı teslim zamanındaki kardeş olaylar, üretilen kimliklerin
sırasından bağımsız olarak çalışma alanı/sağlayıcı/`unique_id` ile ilişkilendirilir.
Bağlantı yalnız Hangup'a kadar saklanan Answer ile doğrulanır; Hangup'ın
durum/metin/süre alanı bağlantı kanıtı değildir. Sonradan gelen olay sonucu değiştirmez.

M2a `inbox@1`, LeadGen ve Consent olaylarını ertelerdi; M2b `inbox@2` bu türleri işler.
Unknown, yönlendirilmemiş/desteklenmeyen kabiliyet olayları, eşleşmeyen raporlar ve
henüz konuşması bulunmayan echo'lar `deferred` kaydedilir.
Önceki tüketicinin kayıtları `inbox@2` tarafından tekrar talep edilebilir; mesaj ve yolculuk anahtarları
sürümler arasında sabit kalır. Konuşmasız echo için gelen temas zamanı uydurulmaz.

T014 inceleme notu: Lost yolculuktaki PBX olayları şu anda yan etki olmadan ertelenir;
reducer `CallMade` olayını Lost üzerinde reddeder. Lost Hangup kararının kalıcı kaydı ve
konuşmasız echo için gelen temas oluşturmayan repository işlemi koordinatör kararı bekler.


### Inbox pending/context and timers

`inbox.pending` and `inbox.context` are exempt from the strategy gate (originally the only inbox
rows that were; since 2026-11-03 every inbox row but `inbox.send` is, see
[Inbox outside the strategy gate](#inbox-outside-the-strategy-gate-2026-11-03)); both still require
an active workspace and `inbox.work`. Pending queues follow the executor (unassigned human
queues are visible to all holders). Context includes at most ten recent conversations for the
same person, the last three messages each, ten journey events, open tasks, and live strategy
identity/segments/channel hypotheses plus prohibitions. No strategy produces null guidance.
`work.pending` derives ReplyDue/ReopenQuestion (priority 2; a ReplyDue whose channel takes no
answer now carries `closed` and stands at 3) and MergeSuggested/TaskDue (3), after
strategy work, and preserves workspace status filtering.

`response_sla` and `snooze_wake` run every minute under separate advisory locks. SLA hands stale
Ours/Agent conversations to the journey owner or unassigned humans, increments the executor
fence and records one ledger entry per handover. Snooze wake changes elapsed snoozes to Ours
once. Member removal unassigns their executor conversations and all owned open journeys in the
removal transaction, recording each change. `WorkspacePolicy.inbox` holds `max_response_s`
(whatsapp/instagram_dm/messenger 900; sms 3600), `unreachable_threshold` (3) and fixed-key
`status_labels`. Migration 0007 stores response settings and preserves existing label overrides;
its down migration removes only the added policy column.


### M2a inbox core: model, reducer and surfaces

The catalog contains **106 MCP tools: the M1b 60 plus 46 inbox tools**. Every inbox tool
has a panel HTTP twin and a shared strict input schema. Every inbox operation but `inbox.send`
is strategy-exempt (since 2026-11-03; at M2a only `inbox.pending` and `inbox.context` were). All
retain the workspace-status check. `inbox.work` covers normal work; `inbox.manage` covers owner assignment, dictionaries
and merges. Owner/manager have both, Rep has work; custom grants are preserved.
`jeeta_inbox_merges_undo` requires explicit confirmation. Agents cannot take over as a person.

A person owns active identities and conversations (one per capability), with at most one open
journey. SMS, WhatsApp and calls share the normalized `phone` identity; email is trimmed and
lowercased. Instagram DM, Messenger and webchat identifiers include the capability's external
account id before matching. Acquisition source/first touch is separate and a merge preserves
the keeper's first touch. Every person creation path shares `match_or_create`; conflicting
email/phone identities produce a merge suggestion, not a silent reassignment. Undo refuses
when the keeper has changed since the merge.

| Event | Journey and effects |
| --- | --- |
| `message_received` | Keep stage, conversation Ours; Lost stays Lost and becomes unassigned human work. |
| `replied`, connected `call_made` | New/Unreachable → Contacted; reset failed attempts. Reply also makes conversation Theirs. |
| Failed `call_made` | Count attempts; default third failure enters Unreachable only at rank ≤ 1. |
| `appointment_booked`, `meeting_held`, `quote_sent`, `quote_accepted` | Advance to Appointment, Met, Quoted, Pending respectively without regressing a later stage. |
| `won` | Close journey and open tasks. |
| `lost` | Snapshot active loss-reason label; close conversations and cancel open tasks. |
| `snoozed` | Snooze conversation until the given instant. |
| `reopened` | Human owner/manager with inbox.manage: Lost → Contacted; clear closure, loss and attempts. |
| `merged` | Preserve stage while moving ownership to the keeper person. |

Rank is New=0, Contacted=Unreachable=1, Appointment=2, Met=3, Quoted=4, Pending=5.
Won/Lost are terminal, outside this order. Won never reopens; later inbound opens a Repeat
journey. Lost inbound never creates another journey. System Replied after terminal closure is
a no-op transition. Events use a required workspace-wide idempotency key; duplicates suppress
effects and ledger `inbox.event.duplicate`. Different-key Won on Won conflicts.
`Transition` has private fields, no public constructor, Deserialize or Default; compile-fail
doctests protect those boundaries. Creation uses `begin_journey(id, workspace_id, person_id,
source, at) -> InitialJourney`, an equally unforgeable wrapper with an immutable journey accessor.
It fixes New, zero attempts, no owner/closure/loss, and both timestamps to `at`. The port only
accepts `insert_initial(InitialJourney)`; later status writes require `apply_transition(Transition)`.
Structural tests parse every PostgreSQL source file and distinguish INSERT from UPDATE. Merge
undo's single documented snapshot statement restores only an existing journey's person/time;
it neither creates a journey nor changes its status. Fixtures use the same domain creation path
and assign owners explicitly through the existing operation.

A conversation's executor defaults to Agent and is separate from the journey owner. Every
handover increments its generation; Human(None) is the unassigned queue. Human replies do not
change the executor and do not require holding it. Agent replies refuse human-held conversations.
`context` and `journeys.get` return all nine effective `status_labels`: fixed English defaults
with workspace policy overrides. Keys remain fixed. They also return `status_label_overrides`,
only the workspace's own labels: the panel renders an override when one exists and otherwise its
own name of the stage.

Reply uses a durable outbox: commit queued intent after the first fence, recheck under locks
immediately before sending and persist the fence snapshot, release all locks for provider I/O,
then atomically persist the receipt/message/event/effects. Both fences check loss, erased or
merged person, live capability, executor generation and agent ownership; reply intent also
requires inbound in the same conversation, within the channel's reply window
(`jt_inbox::reply_window`: 24 hours on WhatsApp, Instagram, Messenger, SMS and web chat; none on
email and Telegram; TikTok's own message limits). Lost/takeover before sending refuses.
The same rules are readable before anybody writes: `inbox.conversations.get` and `inbox.context`
carry `reply` (`open`, `reason`, `until`, and `ways` that still reach the customer, among them the
workspace's own phone), `inbox.conversations.list` its short form, and the work list's
`reply_due`, `approve_reply` and `follow_up` items `closed` (`usecases/inbox/reply_state.rs`).
Uncertain provider acceptance stays Unknown and is never blindly retried. A successful send
racing terminal closure remains Sent and records `inbox.sent_after_terminal`; it does not reopen
the journey. Optional `request_key` reuses responses for 24 hours within a workspace.

`inbox_consume` claims provider events separately from `events.ack`, with person/identity/message,
reducer effects and consumption completion in one transaction. It does not need a principal or
approved strategy; it consumes Active/PendingPayment workspaces and defers suspended ones.
The consumer namespace is `inbox@1`; provider/message/event keys remain stable across versions.
`response_sla` transfers overdue Ours/Agent conversations to the journey owner or Human(None),
bumps the fence and ledgers once; `snooze_wake` wakes elapsed snoozes once. Both run every minute.
Member departure unassigns human conversations and open journey ownership in the removal transaction.

The panel exposes conversations, tasks and people with the three-column inbox: queue/person,
conversation/reply, journey/events/tasks/notes. It shows actor and executor, supports takeover,
hand-back, snooze, events, loss/reopen and merge/undo confirmation; customer text is rendered as text.

Run `make smoke-inbox` from `rust/`: `cargo test --locked -p jt_app --test smoke_inbox`.
It parses a scripted WhatsApp fixture, consumes it into person/journey/conversation, reads agent
context, sends a scripted successful reply, checks the system Replied event and acknowledges
inbound events. Everything runs in process without PostgreSQL, network access or provider secrets.

Merging conversations refuses moved queued outbox entries with `conversation_merged`, completes
their request-key responses and records refusals in the ledger. Moved sending/unknown entries keep
their state and gain a durable `conversation_merged` flag: provider outcomes, request-key responses
and journey Replied events reconcile normally, but never change conversation state or activity.
Undo preserves both refusals and the flag. Sending entries older than two minutes still recover to
Unknown without resending. Replies, context and pending queues
prefer the open journey over newer closed history. A successful receipt still establishes contact
when inbound or other events leave the journey rank unchanged; newer milestones or any intervening
closure keep historical-only bookkeeping. Closure is retained in the outbox fence across reopening;
the separate conversation activity revision preserves newer inbound/Ours activity.

PBX calls use the workspace's `inbox.unreachable_threshold`. Correlation uses
`InboundEventRepo::call_events(unique_id, until)`, including same-receipt-time siblings and processed
rows, scoped to Netgsm call events in the tenant. Migration 0006 adds stored generated
`inbound_events.call_unique_id` and the `inbound_events_call_lookup` composite index: PostgreSQL can
use the call key as an index condition under forced RLS. The BEFORE append-only guard excludes only
the database-generated key; rollback drops the key/index and restores the original guard. Shared
fake/PostgreSQL contracts cover time/tenant/provider/kind boundaries and processing updates; a tenant
EXPLAIN regression verifies the indexed lookup and a schema test checks up → down → up.


### M2b connector port prerequisites

`SmsSender::send` takes `filter: SmsConsentFilter` (a `commercial: bool` until 2026-11-10): NetGSM
sends `iysfilter="0"` for `None` (informational messages and replies), `"11"` for `Individual` (a
commercial SMS resting on the recipient's consent) and `"12"` for `Business` (a commercial SMS to
a merchant, resting on the business-recipient basis). The outbox row decides it at claim time from
its intent and the basis in its fence snapshot (`replies::sms_filter`); a caller never names it.

`MailSender` accepts a typed `MailMessage` with recipient, subject, text, stable Message-ID,
thread headers and `Attachment` values. Credentials remain a separate argument. Attachment
`Debug` includes only filename, MIME type and byte count; attachment bytes are never logged or
written to the ledger. The message and attachment types deliberately do not implement serde.
`MailboxPoller` returns inbound drafts and a `MailboxCursor` with a `MailboxPosition`
(`uidvalidity`, `last_uid`) for each mailbox name (INBOX/Sent). The caller must persist the cursor
atomically with drafts. The `mail_sender` and
`mailbox_poller` registry getters offer the [mail adapter](crates/adapters/jt_mail/README.md) for
`Provider::Mail` in production and scripted registries. Both ports take a workspace per call and
use tenant-authorized SMTP/IMAP sockets with mandatory TLS. Probe and connection hooks receive
the capability's authoritative `workspace_id` through public metadata. Scripted connectors
record workspaces, arguments and queued outcomes for tests.

`OutboundJobRepo::pending_job_ids` and `record_status` both require a capability ID. The NetGSM
DLR job reads pending jobs, polls and records statuses separately for each verified SMS capability;
provider job IDs shared by different capabilities cannot update one another. PostgreSQL and the
in-memory adapter persist jobs and poll only queued/sent rows younger than 72 hours, with a known
provider job ID. Unknown submissions are not automatically polled or resent.

Compliance repository getters on `TenantRepos` share the transaction with inbound event inserts,
mailbox cursor updates, journey changes and ledger writes. `consents` preserves effective history
while updating only synchronization state; suppression inserts are idempotent.
`erasure` records first requests and channel-scoped identity hashes for replay protection.

`attribution().insert_once` preserves the first acquisition record on replay or later touches.
`Deps::attribution()` supplies the application-owned `AttributionReader` over the configured Pg or
in-memory unit of work. Reads establish the workspace context, use the half-open acquisition window
`[from,to)` and order by `(acquired_at,journey_id)`. No update or delete API exists.

### Mailbox connection and email replies (M2b Task 4)

The existing `connector.set_credentials` operation accepts a `mailbox` credential on both
`POST /api/connectors/credentials` and `jeeta_connector_set_credentials`:
`smtp_host`, `smtp_port`, `imap_host`, `imap_port`, `username`, `password`, `from_address`,
`tls` (`implicit`: 465/993; `start_tls`: 587/143). The panel Connect page offers the same form.
Credentials are sealed; committed public hosts authorize the initial
probe, which verifies the IMAP account and SMTP sender. Connection, declaration, rebind and
retirement serialize host changes per workspace, preserving shared live connector hosts and
excluding agent/device metadata. Rebinding removes old hosts and resets mailbox cursors;
credential replacement also resets cursors before polling the new server.

Mail polling runs every two minutes for active/pending-payment workspaces. Network I/O runs
outside the cursor transaction; the account, credential and previous cursor are rechecked
before drafts and both mailbox positions commit atomically. The normal inbox consumer matches
normalized email identities, including MIME senders with display names.

`inbox.reply` / `POST /api/inbox/conversations/{id}/reply` / `jeeta_inbox_reply` accept optional
`subject`, `in_reply_to`, `references` and `request_key`. Email replies persist the full typed
mail and stable `<outbox-uuid@public-base-host>` Message-ID before sending through MailSender;
they require the configured public base URL, an inbound message (of any age) and both normal
outbox fences. If omitted, threading uses the latest inbound Message-ID; the default subject is
`Re:`. Account/host or recipient changes refuse a queued email instead of sending stale bindings.

Sent evidence is correlated by exact persisted Message-ID and capability, in the consumer's
claim transaction. It resolves an unknown send once, reuses the request-key response, and
records `inbox.sent_after_terminal` without reopening a terminal journey. DSNs record failure.
Unknown SMS without a provider job ID stays unknown: no reference lookup or automatic resend.
Mailbox flows add no catalog rows. The completed M2b release has 106 tools, including the five
compliance tools below.
Commercial sending/consent ingestion remain Task 5; calendar integration, archive, HTML mail
composition and webchat remain M2c.


## M2b consent, suppression and commercial sending

Five compliance operations are included in the 46 inbox tools (106 total); since 2026-11-03 only
`inbox.send` among them needs an approved strategy:

| Row | Panel route | MCP tool | Permission |
|---|---|---|---|
| `inbox.consent.record` | POST `/api/inbox/people/{person_id}/consents` | `jeeta_inbox_consent_record` | InboxWork |
| `inbox.consent.list` | GET `/api/inbox/people/{person_id}/consents` | `jeeta_inbox_consent_list` | InboxWork |
| `inbox.suppressions.add` | POST `/api/inbox/people/{person_id}/suppressions` | `jeeta_inbox_suppressions_add` | InboxManage |
| `inbox.suppressions.remove` | DELETE `/api/inbox/people/{person_id}/suppressions/{channel}/{reason}` | `jeeta_inbox_suppressions_remove` | InboxManage |
| `inbox.send` | POST `/api/inbox/people/{person_id}/send` | `jeeta_inbox_send` | InboxWork |
| `inbox.email_settings_get` | GET `/api/inbox/email-settings` | `jeeta_inbox_email_settings_get` | InboxWork |
| `inbox.email_settings_set` | PUT `/api/inbox/email-settings` | `jeeta_inbox_email_settings_set` | a person only (an agent: `FORBIDDEN human_only`); InboxWork fills an empty sender field, InboxManage changes or empties one and sets the business basis keys; opening the basis a human owner with `legal_ack` |

The email settings are the sender identity (footer) and the business-recipient basis every
commercial email needs, the same stored facts `outreach.settings_*` reads and writes, without
the campaigns module or an outreach permission.

Consent input is `{channel,kind,source,at}`; `at` is RFC3339 and cannot be future dated.
The latest effective decision wins, with withdrawal winning equal-time ties. SMS and call
consent are separate. Lists include both consent history and active suppressions. Manual
suppression insertion is idempotent; removal removes only the selected reason/channel.
Applied merge aliases contribute their immutable consent/suppression history to the survivor.
Undo excludes that alias again; compliance mutations advance the person edit guard.

`send` takes `{channel,text,intent:"commercial",request_key?,subject?}` and selects the single verified,
configured capability for that channel; ambiguous capability or recipient selection is refused.
`subject` (at most 998 bytes, one line) is the subject of an email that starts a thread; without it
the mail reads "Re:", and on every other channel it is refused (`VALIDATION`, `field: "subject"`).
It creates an outbound conversation without manufacturing inbound activity. Both enqueue and
provider fences read current consent and suppression; missing permission or suppression returns
FORBIDDEN `IZIN_YOK`, ledgered without message/identity text. Reply intent keeps its same-conversation
reply window (`jt_inbox::reply_window`). Commercial sends require consent, or the business-recipient basis on a
channel the owner opened (see "Email outreach" below); WhatsApp, Messenger and Instagram
also require an open provider 24-hour window at enqueue and send time, otherwise returning
VALIDATION `provider_window_closed`, whatever the basis. On WhatsApp an approved `template` goes
without the window (see "WhatsApp message templates" below). Message-tag sends are not built, so a
first message on Messenger and Instagram is written by a person in the provider's own app (the
panel's hand-off, see "The prospect pool"). SMS and email commercial sends have no
inbound-window requirement. A commercial SMS goes out with `iysfilter=11` on consent and `12` on
the business-recipient basis; Reply uses 0. Both send/reply share the 24-hour workspace request-key response cache
and existing outbox recovery, including never automatically retrying unknown sends.

The `inbox@2` consumer reclaims deferred consent callbacks. NetGSM adapter decisions use the
provider's effective timestamp; undated, invalid or future grants are deferred instead of
using arrival time. Incoming mail withdrawals suppress the matched person.
Correlated mail bounces and ARF abuse/fraud/virus complaints add email suppression and refuse subsequent queued commercial
mail at its provider fence. Unknown identities are deferred without creating a person.

Mail sends, polls and probes refresh the instance's tenant egress registry from the workspace's
committed live connector host declarations before provider I/O, including on instances with jobs
disabled. `refresh_tenant_hosts` also runs every minute for active/pending_payment workspaces under
the scheduler advisory lock. Both refresh paths use the workspace host-mutation guard, replace the
whole tenant tier, preserve hosts shared by live connectors, and remove obsolete hosts. This keeps
a mailbox connected on one instance usable on the next mail call on another instance.

The hourly `iys_sync` job uses the existing advisory-lock scheduler. It submits pending/failed
SMS (`MESAJ`), telephone (`ARAMA`) and email (`EPOSTA`) decisions. Withdrawals send `granted=false`.
Submissions batch up to 500 rows; throttling does not spend the retry budget. Unsupported
channels and erased people are excluded before pagination. Merged aliases synchronize through
the survivor’s identities, retaining the original decision and effective time. Missing or ambiguous recipients
consume bounded validation retries so they cannot permanently block later withdrawals.
An acknowledgement marks sent; errors increment attempts, and attempt five marks failed_final
and creates a human follow-up task. Sent/failed_final rows are not retried. Provider I/O holds
no tenant transaction. Lost acknowledgements may repeat submissions: there is no exactly-once
provider guarantee. As with other jobs, enable scheduling on one server instance.

Provision İYS through `POST /api/connectors/credentials` or `jeeta_connector_set_credentials`:
`{"capability_id":"<existing SMS line>","credential":{"kind":"netgsm_iys","usercode":"<same SMS usercode>","password":"<IYS password>","brand_code":"<brand>"}}`.
The line must be live and hold SMS credentials; a mismatched usercode returns `VALIDATION`
with reason `iys_usercode_mismatch`. İYS credentials are sealed in the line's separate
`iys_sealed` slot; SMS credentials, probe state and account binding are preserved. The public
brand is `connector_public.iys.brand_code`; `iys` is reserved against ordinary capability edits.
Migration 0008 adds the nullable slot and its down removes only that added column.
The optional İYS section on ConnectPage attaches to an existing SMS line, including immediately
after saving a new line. Its password is cleared after success and excluded from query caches.
Sync reads each candidate capability and both sealed slots in one row-locked snapshot, rechecks
liveness, and takes the brand from inside the sealed İYS credential; the public brand is display only.
It checks the usercode against the SMS credential and leaves consent pending when none or multiple
are usable. The row lock is released before provider I/O.
One open owner task asks for provisioning; repeated hourly runs do not duplicate it or spend
consent retry attempts. Provisioning can be retried without replacing the SMS credential.
The capabilities page offers İYS setup for live SMS lines with credentials, including verified
lines; verified lines show only the İYS form. Retirement clears both sealed slots, and rebinding
a line clears its İYS slot and brand metadata along with the old account credentials.

## M2b quotes and internal appointments

Six `InboxWork` operations handle quotes and appointments (strategy-gated until 2026-11-03,
exempt since). Each operation uses the same input, output and permission on HTTP and MCP:

| Use case | MCP tool | HTTP route |
|---|---|---|
| `inbox.quotes.send` | `jeeta_inbox_quotes_send` | POST `/api/inbox/journeys/{journey_id}/quotes` |
| `inbox.quotes.list` | `jeeta_inbox_quotes_list` | GET `/api/inbox/journeys/{journey_id}/quotes` |
| `inbox.quotes.accept` | `jeeta_inbox_quotes_accept` | POST `/api/inbox/quotes/{id}/accept` |
| `inbox.appointments.book` | `jeeta_inbox_appointments_book` | POST `/api/inbox/journeys/{journey_id}/appointments` |
| `inbox.appointments.cancel` | `jeeta_inbox_appointments_cancel` | POST `/api/inbox/appointments/{id}/cancel` |
| `inbox.appointments.held` | `jeeta_inbox_appointments_held` | POST `/api/inbox/appointments/{id}/held` |

MCP uses `journey_id`, `quote_id` or `appointment_id` for the corresponding path identifier.
Quote send accepts `{amount_minor,currency,valid_until,file_ref?,channel,text,intent,request_key?}`.
Business event key prefixes `quote:` and `appointment:` are reserved; client `events.report`
cannot manufacture delivery or booking evidence. Amounts must be nonnegative, currency must be
an assigned uppercase ISO 4217 code, and validity
must end in the future. The quote, message, outbox and optional 24-hour workspace request-key
response commit together. The response is `{quote,delivery:{message_id,state}}`; `delivery.state`
is authoritative for delivery, separately from the quote's business lifecycle. Reusing a key
returns the stored quote and response without another send. Unknown delivery is never resent;
provider acceptance or later evidence records `quote_sent` once. Late receipts after Won/Lost
remain historical, including after a Lost journey is reopened: the persisted closure fence
prevents old receipts from advancing its new lifecycle. Accept requires confirmed
delivery, refuses an expired quote, and atomically records `quote_accepted` (Pending).
`file_ref` is opaque and agent-owned: the platform does not fetch, host or delete its asset.

Book accepts `{starts_at,ends_at,location,intent}` with RFC3339 times and `ends_at > starts_at`.
It atomically records `appointment_booked` and an automatic task due **one hour before** start,
assigned to the journey owner (or unassigned). The reminder uses the appointment UUID in the
separate task table. Held records `meeting_held` and completes the reminder; cancel cancels only
that booking's reminder. Cancellation also works on Won/Lost journeys without a journey
transition; it cancels the reminder even if closure already completed it. Repeating the same final state is idempotent; a different final state
conflicts. The result contains `{appointment,reminder,notification:{state,message_id}}`.

When a verified mailbox and active email identity are available, booking includes an
`appointment.ics` attachment in the ordinary durable mail outbox. The explicit Reply/Commercial
intent obeys both enqueue and provider fences, including the reply window and commercial consent/
suppression checks. A missing mailbox or email identity gives notification `unavailable`;
an enqueue fence refusal gives `refused` and a ledger entry while retaining the internal booking.
Unknown mail is ledgered and reconciled through the same Message-ID recovery, without resending.
Cancelling or holding a booking before its mail is claimed refuses the pending confirmation.
Attachment bytes and personal location/text are excluded from ledger entries. These are internal
appointments; external calendar availability, OAuth, events and public booking remain deferred.


## M2b commissions (removed) and person erasure

M2b shipped human commissions (four use cases, MCP tools and routes, a `CommissionDue` effect on
Won and the panel page `/inbox/commissions`). They were removed on 2026-11-10 by owner decision:
the use cases, tools, routes, port, repository and page are gone, Won now only closes the journey
and its open tasks, and `0033_drop_commissions` drops the three tables. The journey owner remains
(assignment and distribution use it). A later commissions feature would be a separate module.

### Person erasure and replay protection

`POST /api/inbox/people/{person_id}/erase` and `jeeta_inbox_people_erase` require
`inbox.manage`, an active workspace and explicit `{ "confirm": true }`, no strategy (since
2026-11-03; the strategy gate applied before). The panel provides
this action on the selected person's page and conversation, with a typed confirmation dialog:
`ERASE`. Dismissal/reopening clears the typed confirmation.
The operation is atomic and repeatable: it keeps the person as `deleted person` with
`erased_at`, keeps journey/event IDs and financial amounts, and removes identities
while retaining tenant-scoped hashes of their normalized, account-scoped values.

Erasure clears personal message/note/event text, task titles, quote file references,
appointment locations, merge restoration snapshots, queued mail bodies/recipients/attachments,
matching request-key responses and person-linked probe facts. Provider delivery jobs enter terminal
`erased` state; polling skips them and late delivery reports cannot restore recipient numbers.
Queued sends are refused and
conversation generations advance to invalidate outstanding send claims. The non-personal stable
mail Message-ID remains available for late Sent-folder evidence to reconcile unknown sends. An already submitted
provider request cannot be recalled. File references are forgotten; agent-owned assets are
not fetched or deleted by the platform.

Inbound events match by person reference, normalized adapter identity, or the original outbound
mail Message-ID within the same capability (including bounce and complaint reports). Matching payloads are
scrubbed, and every copy of their raw delivery batch in that workspace is nulled; unrelated
parsed payloads and other tenants remain unchanged. PostgreSQL's non-ledger history guards
permit only person-scoped erasure using transaction-local settings, with ordinary append-only
protection restored when the transaction ends. Migration 0008 remains an up/down pair.

Ledger rows remain physically append-only. All ledger reads recursively mask personal keys
when `payload.person_id` appears in that tenant's erasure log. Webhook and IMAP intake check
tombstones under the same workspace lock as erasure, before storing payloads or raw batches.
A batch containing an erased identity retains no raw body, even on an unrelated sibling event.
Consumer identity checks also run before person matching; each dropped event is durably
counted by its `event_consumption.outcome = 'erased_identity_drop'`, without recreating a person.
Manual creation and identity attachment reject these hashes as well. Erased journeys reject
new tasks, notes and reports with `CONFLICT` / `person_erased`; repeat erasure scrubs any late
legacy writes. Scrubbed mail status evidence still reconciles uncertain sends.

## M2b lead-gen intake and attribution

The `inbox@2` system consumer now processes Meta Page lead-form webhooks, including events
previously deferred by `inbox@1` or earlier `inbox@2` builds. Only deferred Meta LeadGen
claims are reclaimable within `inbox@2`; other kinds, providers, outcomes, and consumers stay
final. Reclaiming a claim and applying effects share the same transaction. Page webhooks routed to either `facebook_page` or `messenger`
fetch the submission with that capability's bound `PageToken` credential,
then matches all `LeadGenRecord.fields` email/phone values in one identity operation. The
provider read holds no transaction or domain locks; intake locks and rechecks the Page binding
before applying the fetched data. Provider errors leave the event unclaimed for retry.

New people have `first_touch.source = meta_ads`. Existing people retain their original first
touch and gain a `lead_received` journey event. An open journey is reused; a Won journey leads
to a new Repeat journey; a Lost journey stays Lost and receives a review follow-up. Each accepted
submission creates one task due one hour after intake, assigned to the journey owner or the
unassigned queue. Forms create no conversation, inbound message, consent, or reply window.

Person/identity changes, the journey event, initial attribution, task, ledger, and consumer claim
commit together. Replays cannot duplicate their effects. An email/phone split returns
`CONFLICT` with `reason: identity_split`, both person IDs, and a durable merge suggestion. This conflict commits only its review
suggestion and ledger entry, leaves the event unclaimed, and creates no intake effects. Repeated
unresolved attempts reuse the suggestion; a caller can resolve the split and retry with one identity.

`journey_attribution` records only the submission that opens a journey. Existing-journey later
touches never fill or replace its original attribution. `acquired_at` is the provider's form
acquisition time (fetched `created_time`, or the webhook's acquisition timestamp), never the
processing time. Missing ad, campaign, and form IDs remain null; `adset_id` stays null rather
than inferring it from `adgroup_id`. PostgreSQL and the fake preserve the first row; PostgreSQL
also rejects direct updates/deletes. Anonymous provenance survives raw-event retention and
person erasure. Erased email/phone hashes prevent later forms from recreating the person.

The existing people-get and journeys-get panel/MCP operations expose the results; journeys-get
includes `attribution` (or null), touch events, and follow-up tasks. This system consumer adds
no public catalog row, route, permission, or tool, so release counts remain unchanged.
`Deps::attribution()` provides tenant-scoped journey reads and half-open `[from,to)` ad reads,
ordered by acquisition time and journey ID. The historical Task 9 migration-test name mentions
0007; the compliance schema lives in unreleased **0008**, whose reversible round trip retains
unrelated inbox rows.


## Comments: the five `inbox.public` rows

Spec `docs/superpowers/specs/2026-10-30-inbox-comments-marketplace-design.md` §7.1. Six rows came
with it (the inbox at 52 tools then, 146 in all); the sixth, `inbox.public.report`, left with the
marketplace module (owner decision 2026-11-12: no comment surface takes reports), which leaves
these five. None needs an approved strategy: answering customers is not
planned growth work (owner decision 2026-11-03). Each still needs an `active` workspace.

| Row | Panel route | MCP tool | Risk / permission |
|---|---|---|---|
| `inbox.public.hide` | POST `/api/inbox/items/{item_id}/hide` `{hidden}` | `jeeta_inbox_public_hide` | WRITE / `inbox.work` |
| `inbox.public.delete` | POST `/api/inbox/items/{item_id}/delete` `{confirm}` | `jeeta_inbox_public_delete` | DESTRUCTIVE / `inbox.manage`, humans only |
| `inbox.public.mark_handled` | POST `/api/inbox/items/handled` `{item_ids, reason}` | `jeeta_inbox_public_mark_handled` | WRITE / `inbox.work` |
| `inbox.public.approve` | POST `/api/inbox/replies/{outbox_id}/approve` `{text?}` | `jeeta_inbox_public_approve` | WRITE / `inbox.work`, humans only |
| `inbox.public.discard` | POST `/api/inbox/replies/{outbox_id}/discard` | `jeeta_inbox_public_discard` | WRITE / `inbox.work`, the drafter or a human |

Moderation calls the provider with no transaction open: the item is checked, the call made, and
the result written on the item as it then is; a moderation another one beat is `skipped`, an
item already so is `unchanged`. Marking handled (1 to 100 items, all or none) tells no provider.

### Comment rules (2026-12-20)

"Yoruma KELİME yaz, link mesajına gelsin": a rule is a record of the inbox (in the workspace's
inbox policy; no table): keywords, the account and the post it is for (or any), the private text,
an optional public line. Jeeta matches (folded, whole words; the first active rule wins);
whoever sits in the inbox sends with `jeeta_inbox_reply` (`item_id`, `visibility: private`), so
every reply fence holds. MCP only, no panel form yet.

| Row | MCP tool | Risk / permission |
|---|---|---|
| `inbox.comment_rules.list` | `jeeta_inbox_comment_rules_list` | READ / `inbox.work`: the rules, each with its funnel over the last 7 days (matched, private_sent, waiting) |
| `inbox.comment_rules.set` | `jeeta_inbox_comment_rules_set` | WRITE / `inbox.manage`: replaces the whole list (50 at most) |
| `inbox.comment_rules.due` | `jeeta_inbox_comment_rules_due` | READ / `inbox.work`: comments owed a rule's private reply, window still open |
| `inbox.ad_share.record` | `jeeta_inbox_ad_share_record` | WRITE / `inbox.work`: a person's yes or withdrawal on being shared with ad platforms; only a standing yes puts them in a customer-list audience (`jeeta_ads_audience_create`, `customer_list`) |

### WhatsApp message templates

Meta delivers only a template it approved once 24 hours passed since the customer last wrote. Meta
is the one record of templates: no table, each list is read live, and an account that cannot be
read is listed with `error` beside the others.

| Row | MCP tool | Risk / permission |
|---|---|---|
| `inbox.whatsapp_templates.list` | `jeeta_inbox_whatsapp_templates_list` | READ / `inbox.work`: each WhatsApp account's templates, their state at Meta and whether they can be sent here (`usable`, `reason`) |
| `inbox.whatsapp_templates.create` | `jeeta_inbox_whatsapp_templates_create` | WRITE / `inbox.manage`: sends a text for approval, with an example for every `{{variable}}` |
| `inbox.whatsapp_templates.delete` | `jeeta_inbox_whatsapp_templates_delete` | DESTRUCTIVE / `inbox.manage`: removes one language; Meta blocks an approved name for 30 days |

`inbox.reply` and `inbox.send` take `template: {name, language, values}` in place of `text`. It is
read and filled before anything is queued, and the filled text is what the conversation keeps. A
closed conversation names it in `reply.ways`, each category with the intent it goes under now: a
utility template is an answer however long ago the person wrote; a marketing one is an answer for
7 days, and after that `commercial`, with a consent (or the business basis) and a strategy. A
template that takes a picture, a code or a link's variable is listed but not `usable`. An agent's
values and the text around them keep the inbox's rule on money and links (`price_not_in_cards`,
`link_not_in_cards`), as every text an agent writes; a person's do not. A number connected with a
pasted token has no known WhatsApp Business account, so its list says to sign in with Meta.
Meta charges each template it delivers.

## M2b panel and architecture completion

The inbox has **46 tools**, of which **16** are new in M2b: consent/suppression/commercial send
(5), quotes/internal appointments (6), commissions/rates (4, removed 2026-11-10), and person
erasure (1).
Together with M1b's 60 tools, the release has **106**. Catalog rows, panel HTTP routes, MCP
registry entries and shared input schemas have exact-set parity checks. Every inbox row but
`inbox.send` bypasses the strategy gate (since 2026-11-03; at M2b only `inbox.pending` and
`inbox.context` did); workspace-status checks remain on every inbox row.
Both `inbox.merges.undo` and `inbox.people.erase` require explicit confirmation.

The panel exposes consent history, effective time/source, İYS synchronization status and active
suppressions in the person's or conversation's **Consent and suppressions** disclosure.
`inbox.work` records consent and sends commercial messages; `inbox.manage` adds manual blocks,
removes a specific reason/channel, and erases personal data. Commercial sends always declare
Commercial intent; neither changing a form nor removing one suppression substitutes for consent.
Quote and appointment forms use the same fields validated by the HTTP/MCP shared schemas.
Quote sends retain the request key across transport retries and report delivery state separately
from business state. An unknown delivery must not be resent. File references are opaque text,
never fetched or rendered as asset links.

Journey disclosures list quotes and internal bookings, accept a quote, book an appointment,
cancel a booking or mark it held. `journeys.get` now includes persisted `appointments` on both
surfaces so those actions remain available after reloading. A booking remains recorded when its
ICS notification is refused or unavailable; the panel shows that outcome explicitly. Cancellation
remains available on a closed journey. Input times use the browser's local timezone and are sent
as RFC3339 instants. The mailbox/optional İYS connection forms retain their
existing permission checks and secret-clearing lifecycle. Panel strings and forms have TR/EN parity.

`mail_crate_has_no_direct_dns_or_connect` is a **supplementary source scan**, backed by the mail
adapter's real socket tests (including a public hostname resolving into private space and DNS
timeouts). Dependency allowlists keep domain/application code independent of mail libraries;
only `jt_mail` uses the mail protocol libraries and its sockets come from authorized outbound
egress. Tests also cover commercial consent at both fences, identity replay after erasure,
and duplicate Won events.

Q4 retention keeps a `deleted person` tombstone and accounting IDs/amounts; it scrubs personal
content and masks append-only ledger payloads at read time. Migration 0008's conditional CHECK
downgrade retains the widened provider constraint if mail rows exist. Unknown SMS without a
provider job ID stays unknown, without correlation or automatic resend; İYS synchronization has
bounded retries and no exactly-once guarantee. External calendar OAuth/availability/events,
HTML mail, webchat and an inbox archive command remain **M2c**. Erasure, Lost and archive are
not interchangeable operations; no erase/lost/archive parity is claimed.

Task verification (from `rust/`, with `JEETA_TEST_DATABASE_URL` configured):

```sh
cargo test --locked --workspace --test inbox_rules --test twin_rule --test gate_rule
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
cd panel && pnpm test && pnpm build
```

The wider `make check`/CI checks documented above remain the release checks.

### Inbox outside the strategy gate (2026-11-03)

Owner decision: reading and answering the workspace's own customers never depends on a marketing
strategy. The strategy gates automated growth work only: the Growth Studio, calls, and the one
inbox row that starts commercial contact. Ingestion never depended on it (the background
consumer turns inbound events into conversations either way); before this change the panel and
MCP surfaces simply hid what it had brought in.

- **Gated:** `inbox.send`. It writes to a person rather than in a conversation, takes
  `intent: commercial` only, and may open a conversation no customer started: outreach.
- **Exempt:** the other 45 inbox rows: conversations, messages, reply, snooze, close, take over
  and hand to agent, people (create, get, search, erase), identities, journeys and their events,
  notes, tasks, consent, suppressions, merges, quotes, appointments, status
  labels, lost reasons, pending and context.
- **Unchanged:** the workspace-status check. Every inbox row, erasure and suppressions included,
  answers `WORKSPACE_INACTIVE` unless the workspace is active.
- **Sends.** An exempt row may still send something that is outreach, so the send fence decides
  per send, at enqueue and again at every claim (recovery included). Without an approved strategy
  it refuses (`strategy_required`, before anything is queued or any conversation is opened):
  - a send held to the gate: queued by a gated use case (`intent.use_case`: `inbox.reply`,
    `inbox.send`, `inbox.quotes.send` or `inbox.appointments.book`), queued before the use case
    was recorded (all of those were queued behind the gate), or one that **opens a conversation**
    (`intent.opens_conversation`): a quote or a booking mailed on a channel the customer never
    wrote on is contact nobody asked for;
  - a **commercial** message to a customer who is no longer talking: their last message is older
    than `ANSWERING_WINDOW` (**7 days**, `replies.rs`), or the conversation is closed. Meta's
    channels refuse it outside their 24-hour window anyway; email and SMS have none of their own;
  - a **metered** send (an SMS line, or any line with a budget item or a spend cap): its spend is
    reserved in the approved strategy's budget frame.

  A reply-intent message stays bound to its channel's reply window (`jt_inbox::reply_window`); a commercial reply
  within seven days of the customer's last message, in a conversation that is not closed, needs no
  strategy.
- **New rows** (for example `inbox.public.*`) default to `Gated`. A row is exempt only once it is
  named in `EXEMPT_INBOX` in `crates/jt_archtest/tests/gate_rule.rs`, which pins the rule: name
  there a row that reads or answers customer conversations; leave out one that starts contact
  nobody asked for.

The panel's inbox screens have no strategy check of their own: they show whatever the server
answers, and a gate refusal becomes the "approve a strategy" next step (`QueryState`).

### M3 Task 0 — controller contracts and baseline

The integrated M2b baseline is **106 tools, 48 tables, migrations 0001–0008**.
`journey_attribution` is in **0008** (0007 is inbox policy); `Deps::attribution()`
already supplies the tenant-scoped `AttributionReader`. `jt_inbox::sms_segments`
already supplies the Q2 fixtures: ASCII 160/161 → 1/2 and ş/ğ 70/71 → 1/2;
a segment price of 3 therefore reserves 3/6/3/6 minor units.

Task 0 adds **zero tools**. Existing strategy and budget HTTP/MCP twins carry
strict per-hypothesis/lane cadence and nullable `unit_cost_minor`. An absent lane
has no slots; exploration defaults to zero; weekly scheduling uses Europe/Istanbul.
Editable `prior_confidence` replaces legacy `confidence`; read-only
`derived_confidence` is projected from stable tenant/hypothesis evidence. The panel
shows derived confidence when present, otherwise the prior, and draft edits keep
cadence and authoritative learning. Explicit null clears a price to unknown; zero
is a known price, and negative prices refuse. Manual historical spend is unchanged.

`0009_studio` is the unreleased M3 migration. T0 introduced cadence/prior/price
columns and learning evidence; T2 completes all **14 Studio tables**, giving **62
current tables**. Up/down/up is exercised as a non-bypass-RLS role; down is safe to
repeat and removes Studio schema/data and M3 fields while preserving baseline
strategy, budget, inbox and ledger rows. Migrations 0001–0008 are unchanged.
New and existing owner/manager roles have `studio.work` and `studio.manage`; rep
receives neither, and authenticated agents retain only their issuer's current
permissions. The backfill records only migration-added role UUID/permission pairs
in `studio_control.seed_grants`, so down preserves preexisting grants. Startup does
not change grants. At the T0 boundary **106 tools were implemented**; M3 now has 124.

Strategy approval/archive lock the draft before acquiring `lock_execution_frame`,
including when there is no approved version, then invoke `StrategyTransitionHook`
inside their transaction. The workspace frame uses `FOR NO KEY UPDATE` to serialize
frame users while allowing the `FOR KEY SHARE` checks taken by ledger foreign keys.
Any frame user that also needs the draft must take the draft lock first; Studio
control locks follow the frame. Hook failure rolls back the transition and its writes.
The existing post-commit archive hook is preserved. T3 supplies Studio cancellation;
T0's default hook has no queue to cancel. Studio repositories are implemented in PostgreSQL and the transactional fake.
FileStore remains unavailable until T5 wires its byte-storage adapter.
Shared contract rows now live in `jt_studio` and are re-exported from
`jt_app::ports::studio` (T1). No public Studio routes were added at the T0/T1 boundary.

Meta adds pause/active status writes, verified account currency/timezone context,
ad-set/day insights, and account-checked ad→ad-set resolution. Missing ad-set
counters remain `None`; malformed money and unsupported currencies refuse.
Supported currency exponents are explicit: JPY/KRW/VND/CLP/PYG (0) and
TRY/EUR/USD/GBP/CAD/AUD/CHF (2). See Meta's
[account field definitions](https://github.com/facebook/facebook-python-business-sdk/blob/main/facebook_business/adobjects/adaccount.py).
There is no ad creation API and no zero-budget pause. `BUDGET_CAP` maps to HTTP 409
with the same MCP structured code and details. Atomic reservations and connector
spend enforcement remain T8's implementation task; this baseline does not claim
that enforcement has shipped.


### M3 Task 1 — pure Studio domain

`crates/domain/jt_studio` defines the typed chain, arms, slots, pieces, publication
snapshots/outcomes, measurements, learning deltas, trends, external ad-set bindings,
budget moves and controls. Its dependencies are pure domain types, serialization,
UUID/time/error types and the URL parser; it performs no I/O. Existing application
port paths re-export the shared records, including connector `MediaUpload` and
`PublishReceipt`, without changing repository or provider method signatures.

### Calls (voice V0, V1)

`crates/domain/jt_calls` holds the call session and its state machine, the plan and the policy,
the fence and the timers (spec `docs/superpowers/specs/2026-10-27-agent-voice-calls-design.md`).
V0 places a rep's call through the NetGSM PBX (`Telephony::click_to_call`: the rep's extension
rings, then the person) and keeps the call log. V1 lets the connected agent talk on the call
itself through the workspace's voice bridge: `calls.place{mode: "agent", plan}`, then
`calls.listen` → think → `calls.say` until `calls.end` (or `calls.transfer` to a rep). Every
placed call passes the fence twice, the second time in the transaction that dials (right before
the PBX is asked; for an agent's call, the one that queues the bridge's `dial`); numbers are
masked in every output and ledger payload (`calls.get` shows a person holding `calls.manage` the
number; the bridge is handed the number it dials).

The server never composes a sentence: the bridge plays only the plan's opening, holding phrases,
fallback lines and closing, the policy's recording announcement, and the agent's own `say`
texts. The `call_timers` job (every second, only for workspaces with an agent's call on the
line) covers a slow agent with a holding phrase after 4 s and 10 s, a silent one with the next
fallback line every 20 s, and then plays the closing and hangs up (`agent_timeout`); it also
ends a call at its maximum duration, a caller who stays silent (`caller_silent`), a line left
ringing for 90 s (`no_answer`), and a call whose bridge stopped reporting (`bridge_offline`; a
closing never reported played is taken for done after 60 s). Every end of an agent's call (the
caller's hangup, the timers, a transfer) is settled once: the journey's `CallMade{connected}`,
the spend at the policy's tariff on the bridge's budget item, `calls.ended`; `calls.end` then
records the outcome (`calls.outcome_recorded`). The long-polls (`calls.listen`, the bridge's
commands) are woken at once by an in-process signal (`BridgeSignals`, on the calls' key) and
read again at least every second, so a second server instance only adds up to a second. The
bridge's commands are purged after 7 days (`purge_call_commands`, daily); erasing a person
removes their calls' commands and the bridge's event notes, and empties their calls' plans.

| Use case | Panel | MCP | Risk | Permission |
|---|---|---|---|---|
| `calls.policy_get` | `GET /api/calls/policy` | `jeeta_calls_policy_get` | READ | `calls.work` |
| `calls.policy_set` | `PUT /api/calls/policy` | `jeeta_calls_policy_set` | WRITE | `calls.manage` (only a person turns the disclosure off) |
| `calls.outcomes_set` | `PUT /api/calls/outcomes` | `jeeta_calls_outcomes_set` | WRITE | `calls.manage`; the workspace's own outcome list and topics |
| `calls.scenario_set` | `PUT /api/calls/scenarios` | `jeeta_calls_scenario_set` | WRITE | `calls.manage`; one scenario by key, its version kept by the core |
| `calls.queue_set` | `PUT /api/calls/queues` | `jeeta_calls_queue_set` | WRITE | `calls.manage`; one queue by key (purpose, scenario, skill, priority, attempts, retry time) |
| `calls.queue_add` | `POST /api/calls/queue-items` | `jeeta_calls_queue_add` | WRITE | `calls.work`; people onto a queue, a callback's time, a note |
| `calls.queue_items` | `GET /api/calls/queue-items` | `jeeta_calls_queue_items` | READ | `calls.work`; the queues' counts and their items |
| `calls.next` | `POST /api/calls/next` | `jeeta_calls_next` | WRITE | `calls.work`; the next due item with its scenario, person and last calls; never dials |
| `calls.item_release` | `POST /api/calls/queue-items/{item_id}/release` | `jeeta_calls_item_release` | WRITE | `calls.work`; an item put back or closed without a call |
| `calls.worker_set` | `PUT /api/calls/worker` | `jeeta_calls_worker_set` | WRITE | `calls.work`; a worker's state and extension (skills: `calls.manage`) |
| `calls.workers_list` | `GET /api/calls/workers` | `jeeta_calls_workers_list` | READ | `calls.work`; the call workers, people and agents |
| `calls.inbound_set` | `PUT /api/calls/inbound` | `jeeta_calls_inbound_set` | WRITE | `calls.manage`; the rules for calls that come in (hours, closed days, blocked numbers, menu, overflow, missed-call queue) |
| `calls.inbound_route` | `POST /api/calls/inbound/route` | `jeeta_calls_inbound_route` | WRITE | `calls.work`; where one incoming call goes by the rules; recorded unless `dry_run` |
| `calls.inbound_list` | `GET /api/calls/inbound` | `jeeta_calls_inbound_list` | READ | `calls.work`; the rules, whether open now, and the calls that came in |
| `calls.check` | `GET /api/calls/check` | `jeeta_calls_check` | READ | `calls.work`; what `calls.place` would refuse with now, by purpose: nothing is written |
| `calls.place` | `POST /api/calls` | `jeeta_calls_place` | SPEND | `calls.work`; refusals are `409` with `details.reason` and one `calls.refused` |
| `calls.get` | `GET /api/calls/{call_id}` | `jeeta_calls_get` | READ | `calls.work` |
| `calls.list` | `GET /api/calls` | `jeeta_calls_list` | READ | `calls.work` |
| `calls.end` | `POST /api/calls/{call_id}/end` | `jeeta_calls_end` | WRITE | `calls.work`; journey `CallMade`, note, task, spend once |
| `calls.listen` | `GET /api/calls/{call_id}/events?after_seq&wait_s` | `jeeta_calls_listen` | READ | `calls.work`; long-poll of at most 25 s: `{call_id, state, events, timed_out}` |
| `calls.say` | `POST /api/calls/{call_id}/say` | `jeeta_calls_say` | WRITE | `calls.work`; `{text ≤ 600, expect_reply, allow_barge_in}`; `409 not_live` off the line |
| `calls.transfer` | `POST /api/calls/{call_id}/transfer` | `jeeta_calls_transfer` | WRITE | `calls.work`; to `to_extension` or the policy's `handoff_extension`; ends the agent's part |

#### The prospect pool (`jeeta_prospects_*`, leads L1)

Businesses that agents research with their own tools and record with evidence (spec
`docs/superpowers/specs/2026-10-30-leads-pool-outreach-design.md`). Jeeta never researches and calls
no data service; it stores, validates, dedupes and fences what is recorded. A prospect is never in
the inbox, and is never contacted, until it is promoted (L3). Every contact field carries its source
URL, `captured_at` and the recorder, which Jeeta takes from the caller (an agent's connection and
issuer, or the person); input never names it. Only hard keys (phone, email, Instagram, TikTok)
refuse, in order: `erased_identity`, `do_not_contact`, `previously_rejected`, `in_inbox`,
`duplicate`; soft keys (the website's domain, name and city) come back as non-blocking `flags`
(`possible_duplicate`, `previously_rejected_soft`; `distinct_from` silences a candidate). A website
on a platform host (social profiles, marketplaces, maps, link-in-bio pages, short links) is refused
with its kind's reason. Daily caps count in the workspace's time zone (500 a day, and each research
task's own cap). Retention, evaluated against the current policy at each purge: rejected 30 days
after the decision, unpromoted 180 days after the last update, a purged rejection's hard keys
remembered 365 days; the do-not-contact list is per-workspace keyed hashes of hard keys (HMAC under
the `prospects.blocklist` key, each entry with its key's fingerprint) and survives every purge.
Request keys store the prospect id only. Ledger payloads carry ids, kinds, reasons and field names,
never values. Gated by the strategy, except do-not-contact and erasure, which run in any workspace
status (an objection is always recordable); `prospects.work` (`prospects.manage` where noted),
which the rep role does not hold.

A prospect is classified by its segment (`segment_key`, what kind of business) and its **purpose**
(`icp_key`, since `0057`: the ICP entry, the "sales door", it was sought for). `prospects.create`
takes the purpose from the research task (a standing task's entry, the entry an ad-hoc task names;
an `icp_key` given with such a task must be it: `not_the_tasks_entry`), or outside a task from the
`icp_key` given, which must be an entry of the approved ICP (`unknown_icp_entry`); a person may set
or clear it with `prospects.update`. Nothing is guessed: a prospect nobody gave a purpose has none.
`prospects.list` filters by it and, with `counts: true`, answers how many prospects each value of
every filter holds (status, segment, purpose, score bucket, city, research task), each counted under
the other filters; `prospects.get` answers the research task the prospect was recorded for and the
rubric its latest score was computed under (`scored_under`: criteria, descriptions, weights,
`qualify_at`), so a reader sees where it came from and what it advanced on.

In the panel (since 2026-11-10) the pool is one screen, the list on the left and the open prospect
beside it (`/prospects/{id}`), and a prospect's first contact is one action, "Mesaj gönder", built
from the rows below and adding no use case: it qualifies a new prospect, promotes it
(`prospects.promote`), then either sends through the workspace's own account (`inbox.send` with
`intent: "commercial"`, email with a subject or SMS, fenced as any commercial send) or, for
WhatsApp and Instagram, where no API may start a conversation, records a journey note that begins
`↗ WhatsApp: ` or `↗ Instagram: ` with the text and opens `wa.me` / `ig.me` for the person to
send it there. The prospect page reads its stage and its timeline from the pool's ledger, the
journey's events and those notes; such a note counts as contact. The bulk "promote" action is gone
from the panel; `prospects.promote` itself is unchanged for agents and keys.

| Use case | Panel | MCP | Risk | Notes |
|---|---|---|---|---|
| `prospects.playbook` | `GET /api/prospects/playbook` | `jeeta_prospects_playbook` | READ | the playbook (Appendix A, versioned) and the workspace's ICP, rubric digest, caps, remaining per task, retention and blocklist rules |
| `prospects.check` | `POST /api/prospects/check` | `jeeta_prospects_check` | READ | `{ok, flags}` or the refusal create would meet; writes nothing |
| `prospects.create` | `POST /api/prospects` | `jeeta_prospects_create` | WRITE | one business with evidence per field; `{prospect, flags}`; `request_key` replays the recorded prospect 24 h |
| `prospects.update` | `PATCH /api/prospects/{prospect_id}` | `jeeta_prospects_update` | WRITE | `{expected_revision, set, clear, distinct_from}`; new keys re-checked |
| `prospects.list` | `GET /api/prospects` | `jeeta_prospects_list` | READ | filters (status, task, city, segment, purpose `icp_key`, bucket), newest first, no contact values; `counts=true` adds each filter's values with their counts |
| `prospects.get` | `GET /api/prospects/{prospect_id}` | `jeeta_prospects_get` | READ | evidence, latest 20 scores and the rubric of the latest (`scored_under`), its research task, duplicate candidates, history |
| `prospects.score` | `POST /api/prospects/{prospect_id}/scores` | `jeeta_prospects_score` | WRITE | under the approved rubric's digest; `qualify_at` qualifies |
| `prospects.decide` | `POST /api/prospects/{prospect_id}/decision` | `jeeta_prospects_decide` | WRITE | qualify, reject (fixed reasons), reopen (a person with `prospects.manage`) |
| `prospects.do_not_contact` | `POST /api/prospects/do-not-contact` | `jeeta_prospects_do_not_contact` | DESTRUCTIVE | `confirm`; a prospect (scrubbed, scores deleted) or raw hard keys (their holders marked too); agents too; any workspace status |
| `prospects.dnc_lift` | `POST /api/prospects/do-not-contact/lift` | `jeeta_prospects_dnc_lift` | WRITE | a person with `prospects.manage`; an erasure never lifts |
| `prospects.erase` | `POST /api/prospects/{prospect_id}/erase` | `jeeta_prospects_erase` | DESTRUCTIVE | `confirm`; a person with `prospects.manage`; hard keys kept as erased hashes; any workspace status |
| `prospects.settings_get` | `GET /api/prospects/settings` | `jeeta_prospects_settings_get` | READ | time zone, retention, promotion cap |
| `prospects.settings_set` | `PUT /api/prospects/settings` | `jeeta_prospects_settings_set` | WRITE | `prospects.manage`; bounded; stores only the keys given |
| `prospects.promote` | `POST /api/prospects/promote` | `jeeta_prospects_promote` | WRITE | 1 to 50, each in its own transaction; also `inbox.work`; a person, an identity per deliverable phone and email, a business recipient, a journey of source `prospect`, no consent; distributed at once; one outcome per prospect; `prospects_to_promote` in `work.pending` |
| `prospects.report` | `GET /api/prospects/report` | `jeeta_prospects_report` | READ | `?from&to&group_by` (`[from, to)`, RFC 3339, at most 366 days); computed at read time; per group the prospects created in the range (created, scored, qualified, rejected by reason) and those promoted in it (contacted, replied, meetings, quoted, won, lost by reason, won revenue per currency, never summed across currencies, and the funnel's rates); grouped by the record at promotion (source, research task, segment, purpose, sector, city, score bucket, rubric digest) |

#### Research tasks (`jeeta_research_*`, leads L2)

The briefs agents fill the pool from (spec §3.7). Approving a strategy whose `prospecting` section
has ICP entries plans one open **standing** task per entry (in the approval's transaction, and
hourly with `research_plan`); a newer version supersedes the older versions' standing tasks, and
nobody closes a standing task by hand. **Ad-hoc** tasks are a person's or an agent's brief and
target, while prospecting is on; one closes itself once its target is recorded. A task's
`remaining_today` is its daily cap less today's records, never past the workspace's ceiling (500)
or an ad-hoc task's target, and zero for a standing task while its segment's backlog is at the ICP
entry's `backlog_target` (0 sets no limit). The claim is a two-hour advisory lease. `work.pending`
lists `research_due` (each task with something left today) and `prospects_to_score` (new prospects
without a score under the approved rubric) to keys with `prospects.work`. Gated by the strategy;
`prospects.work`.

| Use case | Panel | MCP | Risk | Notes |
|---|---|---|---|---|
| `research.tasks_list` | `GET /api/research/tasks` | `jeeta_research_tasks_list` | READ | `?status&limit&before_at&before_id`; each `{task, remaining_today}` |
| `research.tasks_get` | `GET /api/research/tasks/{task_id}` | `jeeta_research_tasks_get` | READ | the task, `remaining_today`, `found` and its 20 newest prospects (rows) |
| `research.tasks_create` | `POST /api/research/tasks` | `jeeta_research_tasks_create` | WRITE | an ad-hoc `{brief, target_count, daily_cap, icp_key?}` (the ICP entry it serves; its prospects take it as their purpose); `prospecting_off` without ICP; `request_key` replays 24 h |
| `research.tasks_claim` | `POST /api/research/tasks/{task_id}/claim` | `jeeta_research_tasks_claim` | WRITE | two hours; another recorder's live claim is answered (`held_by_other`), never taken |
| `research.tasks_close` | `POST /api/research/tasks/{task_id}/close` | `jeeta_research_tasks_close` | WRITE | an ad-hoc task, `done` or `canceled`; a standing one is `standing_task` |

#### Lead distribution (`jeeta_distribution_*`, leads L3)

Who owns a new journey (spec §3.9). The ordered rules (`when`: sources, cities, sectors,
languages, segments, minimum score; `to`: listed members or every eligible one; round robin or
least loaded; an optional SLA in working minutes), then the implicit default rule (every
eligible member, round robin) unless the mode is `manual`. A member is eligible while active
with `inbox.work`, accepting, not away and under their `max_open`; members on shift come first.
It runs inline at promotion and every minute (`lead_distribution`) for each open journey without
an owner that no decision settled; a v1-imported journey waits for a manager's backfill. Every
decision is a row of the assignment log (`rule`, `default`, `manual`, `sla_reassign`,
`member_left`, `import`, `no_eligible`), so no open journey is ever silently ownerless:
`work.pending` lists `ownerless_journeys` and `assignment_stalled` to `inbox.manage`. An
assignment past its SLA moves to the next member of its rule (earlier owners excluded), at most
`max_reassignments` times. A person's reply, journey event, note, completed task or call marks
it acted on; an agent's does not. `inbox.journeys.assign_owner` writes a `manual` decision.

| Use case | Panel | MCP | Risk | Notes |
|---|---|---|---|---|
| `distribution.get` | `GET /api/distribution` | `jeeta_distribution_get` | READ | mode, rules, members with load and eligibility, ownerless and stalled counts |
| `distribution.rules_set` | `PUT /api/distribution/rules` | `jeeta_distribution_rules_set` | WRITE | `inbox.manage`; replaces every rule; optional `mode`, `max_reassignments` |
| `distribution.rep_set` | `PUT /api/distribution/reps/{user_id}` | `jeeta_distribution_rep_set` | WRITE | own profile with `inbox.work`, another's with `inbox.manage`; replaced whole |
| `distribution.assignments_list` | `GET /api/distribution/assignments` | `jeeta_distribution_assignments_list` | READ | the log, newest first; `?journey_id&user_id&limit&before_at&before_id` |
| `distribution.backfill` | `POST /api/distribution/backfill` | `jeeta_distribution_backfill` | WRITE | `inbox.manage`; up to 200 ownerless journeys, whatever their decision |

#### Email outreach (`jeeta_outreach_*`, leads L4)

Plain-text email campaigns from the workspace's own mailbox (spec §3.10–§3.17). **Cold email is
locked**: campaigns can be prepared, but a launch, a resume, an approval that starts one, the
dispatcher (`outreach_dispatch`, every minute) and a test email refuse while
`JEETA_OUTREACH_ENABLED` is off (`403 outreach_disabled_on_platform`), and every send is fenced
again at claim. Outreach reaches consented people only, unless a human owner turned on the
business-recipient basis with the counsel's confirmation recorded, and it counts
only while the switch is on. The basis is opened channel by channel (`b2b_basis`: `email`, `sms`,
`whats_app`, `instagram_dm`, `messenger` since 2026-11-10; before that email only; any other
channel is refused `channel_not_allowed`). A campaign itself still sends email only; the other
channels serve `inbox.send`, which is what the pool's "Mesaj gönder" calls.
Every email carries the opt-out footer and an RFC 8058 one-click
unsubscribe (one place, `replies::enqueue_in`), honoured by the public routes `/u/…` (the
suppression, a withdrawal, the sequence stopped `unsubscribed`, whatever the workspace's status) and
by an emailed `unsubscribe` to the mailbox; a campaign with click tracking on gets `/c/…` redirects
to its own links (see the webhook gate's table). A campaign is 1 to 6 steps; its audience is
frozen into enrollments at launch, one active enrollment per person; approval is revision-bound
and needed when the outreach settings or the mailbox require it. A reply, a bounce, a
complaint, withdrawn consent, a meeting, a won or lost journey, an erasure and a merge stop the
person's enrollment at once (and the dispatcher checks each again). `work.pending` lists
`personalization_due`, `campaign_blocked`, `campaign_approval` (people with `outreach.manage`)
and `promoted_not_contacted` to keys with `outreach.work`. Gated by the strategy;
`outreach.work` (`outreach.manage` where noted), which the rep role does not hold.

| Use case | Panel | MCP | Risk | Notes |
|---|---|---|---|---|
| `outreach.templates_list` | `GET /api/outreach/templates` | `jeeta_outreach_templates_list` | READ | `?include_archived&limit&before_at&before_id`; each template with its variables and links |
| `outreach.templates_save` | `POST /api/outreach/templates` | `jeeta_outreach_templates_save` | WRITE | new, or the next revision (`template_id`, `expected_revision`); fixed variables and `custom.<key>`; `http(s)` links only |
| `outreach.templates_archive` | `POST /api/outreach/templates/{template_id}/archive` | `jeeta_outreach_templates_archive` | WRITE | hidden from new campaigns; snapshots keep sending |
| `outreach.campaigns_list` | `GET /api/outreach/campaigns` | `jeeta_outreach_campaigns_list` | READ | `?status&limit&before_at&before_id`, newest first |
| `outreach.campaigns_get` | `GET /api/outreach/campaigns/{campaign_id}` | `jeeta_outreach_campaigns_get` | READ | definition, status, revision, approval, active enrollments |
| `outreach.campaigns_save` | `POST /api/outreach/campaigns` | `jeeta_outreach_campaigns_save` | WRITE | draft or paused only; each save the next revision, the approval voided |
| `outreach.audience_preview` | `POST /api/outreach/audience-preview` | `jeeta_outreach_audience_preview` | READ | eligible, by skip reason, by basis, promotions needed; writes nothing |
| `outreach.campaigns_launch` | `POST /api/outreach/campaigns/{campaign_id}/launch` | `jeeta_outreach_campaigns_launch` | WRITE | the switch, then the sender identity; awaits approval or runs; snapshots and enrolls |
| `outreach.campaigns_approve` | `POST /api/outreach/campaigns/{campaign_id}/approve` | `jeeta_outreach_campaigns_approve` | WRITE | a person with `outreach.manage`; bound to `expected_revision` |
| `outreach.campaigns_control` | `POST /api/outreach/campaigns/{campaign_id}/control` | `jeeta_outreach_campaigns_control` | WRITE | `pause`, `resume` (approval again), `cancel` (`outreach.manage`; stops every enrollment) |
| `outreach.enroll` | `POST /api/outreach/campaigns/{campaign_id}/enrollments` | `jeeta_outreach_enroll` | WRITE | `audience: true`, `person_ids` or `prospect_ids` (promoted first); skips with reasons |
| `outreach.enrollments_list` | `GET /api/outreach/campaigns/{campaign_id}/enrollments` | `jeeta_outreach_enrollments_list` | READ | `?status&limit&after`; `{items, next}` |
| `outreach.enrollments_stop` | `POST /api/outreach/enrollments/{enrollment_id}/stop` | `jeeta_outreach_enrollments_stop` | WRITE | body `{}`; stops an active enrollment (`manual`), `409 not_active` otherwise |
| `outreach.personalize` | `POST /api/outreach/enrollments/personalization` | `jeeta_outreach_personalize` | WRITE | 1 to 100 enrollments' `custom.*` values; the whole personalization replaced |
| `outreach.test_send` | `POST /api/outreach/campaigns/{campaign_id}/test` | `jeeta_outreach_test_send` | WRITE | body `{}` (or `{step, to}`); one step to the caller's own login address only (`403 not_a_members_login_address` for any other), through the outbox with the footer; locked like every send |
| `outreach.report` | `GET /api/outreach/report` | `jeeta_outreach_report` | READ | `?campaign_id&from&to&group_by` (`campaign`, `step`, `template`); computed at read time over `[from, to)` |
| `outreach.settings_get` | `GET /api/outreach/settings` | `jeeta_outreach_settings_get` | READ | the policy, `sender_identity_complete`, `platform_enabled`, `b2b_channels_in_force` |
| `outreach.settings_set` | `PUT /api/outreach/settings` | `jeeta_outreach_settings_set` | WRITE | `outreach.manage`; the business basis (a list of messaging channels) and the İYS lookup's waiver need a human owner and `legal_ack` |

#### The voice bridge (voice V1)

The voice bridge (`docs/operations/voice-bridge.md`) is the sidecar that is a workspace's phone
line for agent calls. Its three use cases are panel-only rows served under `/api/voice/bridge/*`
to its bearer API key alone, a key issued with `calls.bridge` and nothing else (any other key,
and every session cookie, is refused); no MCP tool reaches them. Its registration every 15
seconds verifies its `voice_bridge` capability (reached like a device, verified only by this
heartbeat): stale after 60 seconds, unreachable after 10 minutes (the `voice_bridge_health` job,
every minute), listed as `voice_bridge_offline` pending work meanwhile. The key check, the
heartbeat, the health job's marking and the long-poll are the bridge kernel's
(`jt_app::usecases::bridges::kernel`), which every bridge shares; the voice bridge is its first.

| Use case | Panel | Risk | Notes |
|---|---|---|---|
| `calls.bridge.register` | `POST /api/voice/bridge/register` | WRITE | declares the extension's bridge on its first registration; `calls.bridge.online` when it comes back |
| `calls.bridge.commands` | `GET /api/voice/bridge/commands?wait_s&extension` | READ | long-poll of at most 25 s; a command not acknowledged within 10 s is handed out again |
| `calls.bridge.events` | `POST /api/voice/bridge/events` | WRITE | at most 100 events, each applied once by `(bridge_call_id, bridge_seq)` |

#### The device bridge (device bridge D1)

The device bridge (`jeeta-device-bridge`, spec `docs/superpowers/specs/2026-10-28-device-bridge-design.md`)
runs on the PC a workspace's phones are plugged into, on the same kernel as the voice bridge. Its
four use cases are panel-only rows served under `/api/devices/bridge/*` to its bearer API key
alone, a key issued with `devices.bridge` and nothing else; no MCP tool reaches them. The key is
also which bridge calls, so each bridge program holds a key of its own. The bodies are
`jt_device_protocol`'s; a body that breaks a limit is a `422` whose `details.field` names the
field.

| Use case | Panel | Risk | Notes |
|---|---|---|---|
| `devices.bridge.register` | `POST /api/devices/bridge/register` | WRITE | a `phone` capability per phone (`{platform}:{serial}`), facts merged key by key under `connector_public.device` (only the bridge writes it); a phone that fails its checks, is retired (`phone_retired`) or is held by another bridge that registered it within 60 s (`phone_held_by_another_bridge`) is listed in `refused`, never the registration |
| `devices.bridge.commands` | `GET /api/devices/bridge/commands?wait_s&limit` | READ | long-poll of at most 25 s, at most 20 commands, for the phones the bridge's latest registration lists; a command the phone's bridge no longer lists is failed `unsupported_by_bridge`; `push_file` carries a 10-minute signed `download_url` |
| `devices.bridge.results` | `POST /api/devices/bridge/results` | WRITE | at most 100 results, 2 MiB; each applied once, from the bridge the command was leased to (or the one that holds its phone now), else counted `unknown`; a file id that is not a device file this bridge uploaded refuses the batch |
| `devices.bridge.files` | `POST /api/devices/bridge/files` | WRITE | the body is the file itself, streamed (`image/png` up to 25 MB, `application/octet-stream` up to 95 MiB, under Cloudflare's 100 MB); each workspace uploads two screenshots and two pulled files at a time, a wait over 10 s is a retryable `503`; a device file kept seven days; `{"file_id"}` |

A phone (`phone`, like `voice_bridge`, a kind with a heartbeat) is verified only by the
registrations that list it: `capability.verify` refuses it (`409`, `details.reason =
"verified_by_heartbeat"`, `details.cleared_by = "devices.bridge.register"`). It reads stale a
minute after the last registration that listed it,
and the `device_bridge_health` job (every minute) marks it unreachable after ten minutes, writing
`devices.bridge.offline`; meanwhile `work.pending` lists it as `phone_offline` (never as a voice
bridge). The `device_command_expiry` job (every minute) ends the commands past their time limit as
`expired`, 200 per transaction, with a `devices.command.finished` each (`leased_by` the bridge
last handed it, `result_sha256` `null`); a leased command's late result still replaces `expired`,
with a second entry. The `device_file_purge` job (hourly) deletes the device files past their seven
days, bytes then record, reading on past a file it cannot delete; it writes no ledger entry.
Command rows are never deleted (an archtest refuses `delete from device_commands`).

**Deploy note (device bridge D1-T7).** A `phone` verified by evidence before this release reads
stale at once and, unless a device bridge lists it, goes unreachable within about 11 minutes (the
`device_bridge_health` job) and stays listed as `phone_offline`: retire it. Phones are now declared
and kept alive by their device bridge.

#### Phones for agents (device bridge D1-T6)

An agent, or a person holding `devices.work` (the owner and the manager; a rep does not), drives a
phone through these (`jt_app::usecases::devices::agent`). `act` is the one way a command is queued:
it checks the command's bounds, that a `push_file`'s file is stored, that the phone is online
(it reads verified: registered within its heartbeat's minute by the bridge that holds it, and
listed in that bridge's latest registration) and that its bridge lists what the command needs,
then queues it
(it expires after five minutes), writes `devices.command.queued` with the whole command (typed
text and shell arguments included) and waits up to 20 seconds for its result. A queued command is
not a done one: the answer is the command as it then stands (`queued`, `leased`, `done`,
`failed`, `expired`, the last also for one past its expiry that the sweep has not ended yet), and
`command_get` waits on it again. Once a command is queued, `act` answers it, never an error (a
wait that fails answers it as queued): an error means nothing was queued.
`devices.command.finished` carries `result_sha256`, the hash of the result kept on the command. There is no allowlist, rate cap,
approval or address filter (owner, spec §1); `tracing` carries ids, kinds and statuses only.
Exempt from the strategy gate, not from the status check.

| Use case | Panel | MCP | Risk | Notes |
|---|---|---|---|---|
| `devices.list` | `GET /api/devices` | `jeeta_devices_list` | READ | the phones that are not retired: `online`, status, platform, serial, model, OS, screen, features, `unicode`, bridge, last seen |
| `devices.observe` | `POST /api/devices/{capability_id}/observe` | `jeeta_devices_observe` | WRITE | `act` with `observe {screenshot}`: the observation, and a 10-minute `file_url` for the screenshot |
| `devices.act` | `POST /api/devices/{capability_id}/act` | `jeeta_devices_act` | WRITE | `{command, wait_s ≤ 20}`; `422` `unsupported_by_bridge` (`details.kind`) or `unicode_unsupported` (install and enable ADBKeyBoard), `409` `device_offline` or `phone_retired` |
| `devices.command_get` | `GET /api/devices/commands/{command_id}?wait_s` | `jeeta_devices_command_get` | READ | waits up to 20 s for the command to end; at once once it has |
| `devices.commands` | `GET /api/devices/{capability_id}/commands?limit` | `jeeta_devices_commands` | READ | the phone's log, newest first, 1 to 200 (50), with arguments, without results (`command_get` reads one) |

The signed file address (`GET /files/{id}`, which a `push_file` download and a `file_url` use) is
served as a stream: 64 KiB read at a time, hashed as it is read, its length announced and its last
chunk sent only once the hash is the stored one, so a large file, or many reads of one at once,
are never held in memory whole. The first chunk is read before anything is answered, so a
tampered file that fits in it is a `404`; a larger one is cut off short of its length. Reads take
turns: at most 3 at once of one file, 8 of one workspace's provider fetches (studio's media) and 8
of its devices' reads (`push_file` downloads and `file_url`s, addresses signed with
`purpose=device`), and 96 in all; a request waits up to 10 s for its turns, then `503`. A response
whose client takes nothing for 30 s, or that runs past 30 minutes, is cut off and lets go of its
turns, and the server closes any connection whose write its client has taken nothing of for 60 s.
A person's preview in the panel (`purpose=preview`, design 2026-11-29 §5.6) has turns of its own
at every level (12 at once per workspace, 3 of one file apart from the file's other reads, 96 in
all), so it never takes a provider's turn, and only it is served by byte range: one `bytes=a-b`,
`a-` or `-n` range is a `206` with `Content-Range` (the part sought on disk and read unchecked: a
part has no hash), one past the end a `416`, several ranges the whole file, every answer
`Accept-Ranges: bytes` and `Cache-Control: private, max-age=` what is left of the address's life
(at most an hour). Providers, devices and
attachments ignore `Range` and keep whole, checked, `no-store` answers.

`JEETA_LOG` is always followed by `rmcp=warn`: rmcp logs whole MCP requests at `debug`, tool
arguments (typed text, shell arguments) among them.

Every Studio timestamp (slots, approvals, attempts, publications, measurements and their
dates, trends, bindings, budget moves, spend reservations and their windows, stored files) goes
through `jt_studio::time_compat`: written as RFC 3339 text (a date as `YYYY-MM-DD`), so MCP
outputs and panel answers carry text; read as that text or as `time`'s compact tuple, which rows
and ledger payloads stored before it keep. See the deployment release note for the 24-hour
request-key replay effect.
The T0 application `PublishOutcome` still transports `AppError`; persistence must
map it to the domain's closed redacted outcome codes, never store diagnostic text.

`validate_chain` checks nonnil tenant/birth/hypothesis/arm identities against loaded
birth and current strategy versions, a live hypothesis, enabled lane cadence,
selected content type, supported concrete capability kind and the target account's
`ChannelChoice.group_id` memberships. Its context must come from tenant-scoped
repositories and the operation's connector registry. Birth identity is retained
when a newer approved strategy authorizes execution. Arms start at Beta(1,1),
weight 0.5, independently of hypothesis prior confidence; kept arms retain learning.
Nonfinite/invalid arm parameters refuse, including on deserialization. Learning
updates validate finite deltas and confidence; there is no public confidence setter.

The reducer follows Planned → Ready → Published → Measured → Retired. Editing
Ready creates a new revision. Cancellation, hypothesis retirement and archive retire
only unstarted work; week-end cleanup retires only Planned work. Consent is optional
revision-bound metadata, with lane and capability requirements composed by OR.
Budget moves carry their own revision so changing the amount invalidates consent.
Human identity/permission checks and fresh brake/spend authorization remain T3/T8
responsibilities; a domain transition is not an execution permit.

Publication claims freeze the piece revision, actor, capability, strategy and control
fences. Failed/refused attempts never return to the queue; unknown outcomes may be
resolved by evidence without another publish. Retired slots remain retired when late
in-flight outcomes or historical measurements arrive. Measurements require exactly
one publication or ad-set/day target, preserve missing counters as `None`, and keep
24h/72h/7d windows separate. An unknown pause is never evidence that an ad set stopped.
Raw bytes cannot be serialized as persisted media; T5 must normalize them to File IDs.
HostedUrl references remain direct. DNS/egress checks, file ownership, durable evidence
immutability and transactional replay enforcement belong to the application/storage
tasks. Stored records must be validated before writes. T4/T7 add planning/reward math;
trends remain display context.

| Release boundary after T1 | Current state |
|---|---|
| MCP tools / Studio public operations | **106 / 0** (T1 specifies no public rows) |
| Tables / latest migration | **49 / 0009_studio**, unchanged by T1 |
| Studio domain verification | `cargo test --locked --workspace --test studio_domain` |

No migrations or new public surface schemas are introduced in T1. The later Studio
rows require catalog, HTTP, MCP and parity coverage together when implemented.


### M3 Task 2 — durable tenant storage

The fourteen Studio tables are `studio_arms`, `studio_slots`, `studio_pieces`,
`studio_files`, `studio_publications`, `studio_publish_attempts`,
`studio_measurements`, `studio_learning_applications`, `studio_trends`,
`studio_adset_bindings`, `studio_budget_moves`, `studio_spend_reservations`,
`studio_control` and `studio_request_keys`. All have forced RLS; relational
references include workspace identity. Birth chains retain their original strategy
version, while an arm's identity survives strategy replacement.

Repository writes participate in the caller's tenant transaction. Request keys are
scoped by workspace/action, store a SHA-256 payload digest and the original response,
and reject a changed payload. Slot reads use half-open schedule windows; edits and
retirement require the expected revision. File rows store metadata only. Bindings
reference externally created ad sets; no provider creation operations are added.

A claim freezes its piece, current strategy, control revision and system scheduler
actor as Sending. Commit the claim before provider I/O; rollback leaves the slot
unclaimed. Committed Sending/Unknown attempts are never automatically queued again.
Completion stores redacted outcome evidence, the unique successful publication and
an existing-ledger entry together; an identical completion is a no-op. A late
receipt preserves retirement. The control row serializes competing claims and
receipts; the strategy frame precedes that lock. Public execution authorization and
human/agent attribution are supplied by the later application tasks, not by treating
these storage operations as public execution permits.

Measurement uniqueness is publication/window or external binding/day/scope. Failed
and missing reads can be replaced; complete evidence is required for learning.
Evidence keys apply arm deltas and derived confidence once. Reservations serialize
lane and budget-item caps, include existing recorded item spend, retain uncertain
costs, and settle idempotently. Absolute daily budgets remain distinct from actual
spend. T8 supplies provider-specific cost calculations and reconciliation. The fake
holds a transaction lock and refreshes committed dependency state to exercise the
same claim, replay, rollback and cap contracts as PostgreSQL.

| Release boundary after T2 | Current state |
|---|---|
| MCP tools / Studio public operations | **106 / 0** (Task 2 adds repository contracts only) |
| Tables / latest migration | **62 / 0009_studio** |
| Fast verification | `cargo test --locked --workspace --test migrations --test studio_repos` |
| Plan-named contract targets | `studio_pg`, `studio_fakes` |

Tests cover real non-bypass-RLS migration up/down/up, double rollback, sentinel and
grant preservation, tenant/composite-FK refusal, version-stable arms, concurrent
claims/reservations, replay conflicts, learning dedupe, file/trend/budget records,
issuer-scope inheritance and price/cadence round trips. Task 2 adds no catalog row,
HTTP route or MCP tool; later public rows must ship all twins and parity tests.


## M3 Task 3 — strategy lifecycle, permissions and brakes

At the T3 boundary the release contained **109 MCP tools**, including **3 Studio operations**.
The T0–T2 tables above describe their historical boundaries; T3 keeps **62 tables**
and migration **0009**, with no new migration or permission seed.

| Use case / MCP tool after `jeeta_` (dots as `_`) | HTTP | Permission | Strategy gate |
|---|---|---|---|
| `studio.brake` | `POST /api/studio/brake` | `studio.manage` | Exempt |
| `studio.policy_set` | `PUT /api/studio/policy` | `studio.manage` | Required |
| `studio.approve` | `POST /api/studio/approvals` | `studio.manage`, owner/manager human | Required |

> 2026-11-10: `studio.policy_set` and the lane's `requires_human_approval` were removed (design
> S18, B35; migration `0038_lane_approval_to_connections`). The approval that remains is each
> connection's own `policy.requires_human_approval`; the text below describes the earlier state.

All three still require an **active workspace**, including direct application calls.
Owners and managers have `studio.work` and `studio.manage`; reps have neither.
Agent authority is the intersection of issuer permissions and connection scopes.
An agent can operate a brake or policy but cannot provide human consent.

Brake input is `{engaged, lane?: organic|paid|null, expected_revision}`. Omit the
lane for the workspace brake. Policy input is `{lane, requires_human_approval,
expected_revision}`. Approval input is `{target: {slot: UUID}|{budget_move: UUID},
expected_revision}`. Unknown fields are rejected on both surfaces. Control writes
use compare-and-swap revisions; approvals bind the immutable piece/move revision
and do not change the five-state slot lifecycle. Lane and capability requirements
compose with OR; both default to false. Consent never overrides a brake or cap.

Strategy approval/archive invokes `StudioTransition` inside the same transaction
as the frame change. Retired hypotheses and archive retire Planned/Ready slots
(including Ready work waiting for consent) and cancel queued budget moves. Kept
hypotheses retain their arms, learning and queue. Birth versions and published
history remain immutable; old-born execution uses the current approved frame.

`authorize_execution` checks the workspace, current strategy, hypothesis, channel,
group, capability health, access expiry/scopes, working hours, current payload
revision, consent and brake. `dispatch_execution` also checks registry support and
runs one freshly fenced provider call after releasing transaction locks. T6/T8
execution workers must use this boundary for **every call and every queue item**,
and T8 must atomically reserve connector cost before spend. A call already admitted
when a concurrent brake commits may finish and record its result; the next iteration
is held. There is no one-second timing guarantee and no automatic publication retry.

Brake flags commit before Meta status reconciliation. Queued work stays in place,
with no reset of attempts. The `studio_control` job runs every minute under its
scheduler advisory lock and a per-workspace status lock, and also runs immediately
after a control write. It reads bound external Meta sets, pauses active ones and
persists pending/applied/unknown status evidence. Safety pauses work while braked.
Release rechecks the current frame, capability, consent and budget caps, reserves
the remaining-period daily-budget liability, and resumes only sets this brake
paused. Manually paused sets remain paused. A failed/unknown provider operation
never clears the persisted brake; reconciliation reads provider status after restart.
No campaigns, ad sets or creatives are created.
OAuth-derived Page/Instagram assets retain the trusted parent grant scopes. Older or
manually pasted credentials without permission evidence fail closed and need an OAuth
reconnection; a successful identity probe alone does not prove publishing/read scopes.
Meta account comparisons accept both numeric and `act_`-prefixed identities. Resume
recovery reuses the durable reservation timestamp within its budget period, so a lost
status response cannot create a new payload under an existing request key.

`authorize_measurement` is a separate system-only read path: published/bound
immutable evidence, original capability/account and current healthy read credentials
are required. It remains usable after retirement/archive and under a brake, but
cannot authorize publishing, budget changes or ad resume. Publication attempts now
freeze the account identity; a later capability rebind cannot read old evidence
through the replacement account. Missing original account evidence fails closed.

Fast checks: `cargo test --locked --workspace --test studio_brakes --test studio_permissions`.
These include the PostgreSQL/fake control contract, two-worker admission and iteration
barriers, revision-bound consent, archive/retirement, historical reads, scoped restart,
Meta pause/resume and unknown-response reconciliation. `studio_http`, `studio_mcp`
and the `studio_controls_have_schema_error_effect_and_actor_parity` test exercise
catalog/routes, strict schema, live HTTP/MCP effects and the human-only consent rule.

The plan-named `studio_control` target also runs the control checks; permission checks
remain in `studio_permissions`.


## M3 Task 4 — weekly planning and suggestions

At the T4 boundary the release had **114 MCP tools**, including **8 Studio operations**;
the schema remains **62 tables** at migration **0009**. No provider or content
generation service was added.

| Use case / MCP tool after `jeeta_` (dots as `_`) | HTTP | Permission | Strategy gate |
|---|---|---|---|
| `studio.pending` | `GET /api/studio/pending` | `studio.work` | Required |
| `studio.slot_get` | `GET /api/studio/slots/{slot_id}` | `studio.work` | Required |
| `studio.slot_cancel` | `POST /api/studio/slots/{slot_id}/cancel` | `studio.work` | Required |
| `studio.trend_record` | `POST /api/studio/trends` | `studio.work` | Required |
| `studio.hypothesis_propose` | `POST /api/studio/hypotheses/proposals` | `studio.work` + `team.manage` | Required |

All five require an active workspace, including direct application calls.
`studio_plan` runs every 10 minutes under `jeeta.jobs.studio_plan`. Organic posts
are olay-driven (spec `2026-11-03-studio-materials-design.md` §14): the planner never
creates one; its triggers (an olay's new eligible materials, a calendar occasion within
its lead, a channel's floor) write package requests or çekim listesi items, an agent
answers a request with `studio.posts_propose`, and a post enters the pending work at
its preparation start and retires `missed_grace` after its grace. Once, it retires the
weekly quotas' planned and ready organic slots (`replanned`). The paid lane keeps the
weekly positions described next. Weeks start Monday
00:00 Europe/Istanbul; cadence positions are spaced evenly across the week and
only positions in the next seven days are materialized. Missed positions are not
caught up. Stable workspace/hypothesis/lane/week/ordinal IDs survive overlapping
runs, retries, cancellations and strategy replacement. Birth versions stay fixed.
At week-end, overdue Planned slots retire; Ready work and evidence remain.

Only connected, supported accounts in the strategy's selected channels/groups
are eligible, and brakes stop planning that lane. Paid planning also needs the
strategy's paid lane. Integer type minima use ceiling and maxima use floor;
infeasible quotas return validation details. Remaining positions use posterior
mean weights and bounded largest remainders, with type-key ties. Within a type,
injected Beta samples select the largest sample (stable arm-ID ties); exploration
uses a separate uniform draw. Trends never alter this selection or learning.

`pending` derives slots with overdue flags, revision consent, queued budget moves
and blockers. `slot_get` includes the piece, hypothesis, current brand identity
and prohibitions, arm learning, publication attempts and measurements. The same
slot/consent/budget summaries appear in `work.pending` and `work.checkin`, preserving
the existing last-seen and overdue calculation. The scheduler never wakes agents.
Cancellation takes `{expected_revision, reason}`; it retires Planned/Ready work
and records the reason without deleting content or evidence.

Trend input is `{hypothesis_id, channel, summary, source_url?, observed_at,
request_key}`. The agent supplies the observation; recording performs no research.
Retries preserve the stored identity; changed payloads conflict. URL query tokens
and fragments are removed before storage. A hypothesis proposal uses the strict
strategy hypothesis input, without an existing ID. It opens or locks a draft and
appends one new hypothesis, preserving approved/draft hypotheses and derived
learning. Concurrent first proposals share draft creation; suggestions never
activate themselves or alter the approved strategy.

Validation: `studio_planning` covers the pure planner, application flows and real
Postgres draft concurrency; `studio_work` covers absent-agent overdue projections;
`studio_http`, `studio_mcp` and `twin_parity` cover registration, schema and effects.


## M3 Task 5 — tenant files and agent content

At completion of Task 5, the release had **116 MCP tools / 10 Studio operations**, **62 tables**,
and migration **0009_studio**. T5 adds no migration.

| Operation / MCP suffix | HTTP | Permission / gate |
|---|---|---|
| `studio.file_upload` | `POST /api/studio/files` | `studio.work`, approved strategy and active workspace |
| `studio.piece_submit` | `POST /api/studio/slots/{slot_id}/piece` | `studio.work`, approved strategy and active workspace |

Both surfaces accept strict tagged media inputs. Upload content is
`{"kind":"bytes_base64","data":"..."}` or `{"kind":"source_url","url":"https://..."}`.
Piece media is `file` (id), `hosted_url` (url, mime, size_bytes), or `bytes`
(data in base64, mime, filename). Account adaptations are keyed by the slot
capability's external account ID. Raw bytes normalize to tenant file IDs before
persistence; HostedUrl references remain direct. X transport reloads file bytes or
uses the same bounded fetch: `https` from any public host name (or a host the workspace
declared), never a private address, an IP literal or a redirect; a refusal's `details.reason` says which. No content generation or provider
publication occurs during submission.

File startup requires **JEETA_FILES_DIR**, an existing absolute directory on a Linux
persistent volume, and a **public HTTPS JEETA_PUBLIC_BASE_URL** origin. Create the
storage directory owned by the service user with mode 0700; mount the same volume
on instances serving the same database. Keep JEETA_SECRET_KEY stable: it signs file
transport as well as sealing credentials. Tenant/file IDs choose paths; filenames
never do. Directory descriptors and no-follow opens prevent symlink escapes.
Atomic durable writes include a SHA-256 integrity envelope, survive restart, and
refuse corrupt assets. Abandoned temporary writes older than 24 hours are repaired
on the next write to that tenant root. Disk operations run on blocking workers.

Allowed MIME values are image/jpeg, image/png, image/webp, image/gif (25,000,000
bytes maximum) and video/mp4 (200,000,000 bytes maximum), checked against actual
bytes and signatures. URL ingestion uses the existing tenant egress allowlist and
DNS guard, bounds streamed bytes, and refuses redirects. The source host must
already be authorized for that tenant. HTTP upload/submission and MCP messages
have a 280,000,000-byte envelope limit to accommodate base64 video.

`GET /files/{id}` requires a signature bound to workspace, file and expiry. URLs
expire 24 hours after signing and responses use no-store/nosniff headers. Signed
queries, bytes and content are absent from application logs and mutation ledgers;
request receipts store a payload digest and original result. Same key/body replays
the original result even after a later edit. Different bodies conflict. Submission
commits content, Ready revision, ledger and receipt together, validates current
chain/account/file ownership, and leaves previous consent unable to authorize an
edited revision. In-flight or uncertain publication content cannot be replaced.

The daily `studio_files_cleanup` job uses `jeeta.jobs.studio_files_cleanup` and
runs independently of live strategy. It deletes bytes only 30 days after the last
successful publication using them, while retaining files referenced by current
pending work or Queued/Sending/Unknown attempts. Never-published assets are retained.
Deletion is idempotent across a crash before the metadata marker; hashes, piece,
publication, measurement and ledger evidence remain permanent. Hosted assets are
never deleted by Jeeta.

Failed writes are compensated before a commit is attempted. If the process stops
or commit acknowledgement is uncertain, daily cleanup reconciles physical files
older than 24 hours that have no tenant metadata, under the same control lock.
Tracked uploads and pending content are protected. Submission checks byte availability
under that lock, so a crash between deletion and its marker cannot create Ready
work that references missing bytes.

## M3 Task 6 — fenced publication and recovery

At completion of Task 6, the release had **116 MCP tools / 10 Studio operations**, **62 tables** and
migration **0009_studio**. T6 adds two system-only jobs (19 scheduled jobs total),
no public operation and no migration. Existing `studio.pending` and
`studio.slot_get` HTTP/MCP twins expose attempts and actionable failure blockers.

| Job | Interval | Advisory lock |
|---|---|---|
| `studio_publish` | 1 minute | `jeeta.jobs.studio_publish` |
| `studio_publish_recover` | 1 minute | `jeeta.jobs.studio_publish_recover` |

Since 2026-11-10 `studio_publish` does three things in order, each on its own: it takes back from
their platforms the held posts Jeeta would no longer send, leaves with a platform's scheduler what
it can hold (only where the workspace switched that on), then sends what is due; and
`studio_publish_recover` also asks a platform about a post left with its scheduler ("Platformun kendi
zamanlayıcısı" above).

Publication checks the active workspace, current strategy/hypothesis/channel/group,
capability access and policy, revision-bound consent when required, and the brake.
Capability changes serialize on the capability row; group removals share the short
execution frame. Studio paths lock the workspace execution frame before the capability;
capability locks use `FOR NO KEY UPDATE` so planner foreign-key checks remain compatible.
A brake queued behind an admitted authorization takes effect after that transaction releases
its frame. Held queue entries are skipped, and a targeted claim can only capture the selected
authorized slot.
The default policy needs no human approval. Media preparation uses the existing
bounded fetch/file transport outside tenant locks. A fresh execution fence then
freezes the piece, account, actor, birth/execution versions and control revision in
a durable Sending attempt before calling Publisher without tenant locks. Each
subsequent dispatch repeats authorization. Account adaptations retain text, link
and attachments; X receives bytes, Meta receives approved or signed URLs.

Budget-bound publishing (including a capability spend ceiling) refuses with
`publication_spend_gate_unavailable` until T8 wires its atomic reservation gate.
It must not be enabled by interpreting an unknown price/currency as zero.
`daily_ops_cap` reserves operations atomically with each claim under the capability lock.
Each attempt counts once for its claim's Europe/Istanbul calendar day, including completed
and uncertain writes. At the limit, the run records `daily_ops_cap` and leaves the slot Ready
for the next day; concurrent workers cannot claim beyond the cap.

Candidate-specific media preparation errors record redacted Failed attempts and let the run
continue. Unreachable hosts are Transient; invalid/missing media is Permanent and retires the
slot. The concrete fetcher preserves transient transport/body failures and HTTP 408/429/5xx
responses without storing URLs or response diagnostics. Infrastructure errors still fail the run.
Preparation failures share the no-retry policy.

There are **zero automatic publish retries**, for every connector error category.
Auth/Permission produce reconnection work. Permanent/Throttle/Transient produce
Failed work; retry-after is retained only as diagnostic ledger data. Lost responses
and Sending claims abandoned for two minutes become Unknown with explicit
publication/duplicate-risk review work. Failed/Unknown slots are never reclaimed,
even if they still say Ready; a deliberate new publication needs separate work.

A receipt checkpoint preserves the exact external ID/URL before final bookkeeping.
Recovery only calls `InsightsReader::post_metrics` for that captured ID under
historical read authorization; it never calls Publisher, discovers IDs or treats
account totals or duplicate-content errors as success. Missing IDs, unavailable
read support, changed accounts and failed reads retain Unknown. Successful
completion atomically records Publication, slot state and redacted linked ledger
evidence; replay is idempotent. A late result after a brake, strategy replacement
or archive retains late-completion evidence and never reactivates a retired slot.
This is not a claim of exactly-once delivery at the provider.

X preflight retains GIF-alone and URL/byte-count rules, counts explicit URLs and
bare domains as 23 characters. Emoji clusters including variation selectors, skin tones,
flags and ZWJ families weigh two; non-emoji combining text retains its scalar weights.
Emoji recognition uses Unicode 17 property data and sequence syntax; CJK characters weigh two. Meta/X
successful writes with unreadable responses or missing publication IDs remain
Unknown. Provider text, credentials, file bytes and URL query tokens are absent
from durable failure/receipt evidence.

`studio_publish` targets cover the application, real PostgreSQL receipt persistence
and Meta/X mock HTTP behavior. The application tests also cover concurrent claims,
no locks during provider I/O, all error classes, restart recovery, historical
read-back, immutable version/arm links, late completion and full adapted media. PostgreSQL
regressions overlap planning/publication and cap-limited claims; application tests cover
Istanbul midnight rollover and broken media followed by healthy work.


### M3 Task 7 — measurements, learning and results

At the Task 7 boundary the release had **118 MCP tools / 12 Studio operations**, **62 tables**,
migration **0009_studio**, and **21 scheduled jobs**. The two new operations are
`studio.learned` (`GET /api/studio/learned`, `jeeta_studio_learned`) and
`studio.judgment_record` (`POST /api/studio/judgments`, `jeeta_studio_judgment_record`).
Both require `studio.work`, an active workspace and a current approved strategy,
and use shared strict schemas. Learned queries take RFC3339 `from`/`until` and
optional `hypothesis_id`/`lane`; intervals are half-open. Judgments require a
nonempty list of same-hypothesis measurement IDs, text and an idempotency key.
They are typed ledger entries and never change measured results or confidence.

`studio_measure` runs every hour under its advisory lock. Since 2026-11-10 it also reads,
once a day, what each live social account's platform says of the account (`social_account_days`,
"Sosyal medya yönetimi" above). It reads each
publication's 24-hour, 72-hour and seven-day windows independently, including
windows due after Measured, strategy archive or hypothesis retirement. Historical
reads still require an active workspace and the original connected account with
valid read access. Provider calls run outside database locks. Failed or incomplete
reads remain retryable, contribute no reward and never manufacture zero counters.
All three complete windows retire the slot without deleting publication evidence.
Measurements retain the original chain/version, scheduled and read instants, raw
counters, source, scope, completeness, rule and correction revision.

Learning uses `studio-learning-v1`: organic engagements/impressions or paid
clicks/impressions, clipped to [0,1]. X's `impression_count` is normalized while
preserving the raw counter; reach, unique reach and account followers are never
substitutes for impressions. Missing denominators therefore remain unknown even
when an adapter can supply reach. Each arm starts Beta(1,1). One publication
contributes once, with 7d taking precedence over 72h and 24h; explicit corrections
replace that contribution. Paid evidence is account/set/day, never campaign totals.
Evidence insertion, replacement deltas and derived confidence share one tenant
transaction. Replays add nothing. Editable priors remain separate, including when
an older draft is approved after newer learning.

`studio_reweight` runs Monday 00:00 Europe/Istanbul, under its own advisory lock,
with one receipt per local week. Stored weights are posterior means; normalization
belongs to slot allocation. Learned results recompute posteriors from the selected
evidence range and expose original evidence/version links, lane performance,
observed spend versus strategy caps, trends and separate judgments. Missing spend
and unproven attribution are explicit nulls, never inferred zeros.

Paid reads use account/set/day metrics even for paused sets and retain currency,
minor-unit exponent, account timezone, observed budget and status. Day corrections
replace spend in the report instead of adding it twice. Mismatches against confirmed
budget moves or status controls persist a paid-lane brake and an actionable ledger
entry; the existing safety reconciliation requests pauses and retains uncertain
outcomes. Task 8 owns spend-reservation transfer, rollover and budget-write services;
Task 9 owns proven inbox attribution. No campaign creation, lead ingestion or
automatic budget allocation is introduced here.

Coverage includes pure ruling vectors, window/revision ordering, retry/replay,
archive reads, draft preservation, paid correction and shared-campaign isolation,
filtered results/judgments, real PostgreSQL atomicity and tenant isolation, and
HTTP/MCP result, filter, replay and error parity. Migration 0009 retains its scoped
idempotent down script; the workspace suite verifies up → down → up.


### M3 Task 8 — external paid bindings and hard connector caps

At the Task 8 boundary the release had **121 MCP tools / 15 Studio operations**, **62 tables**,
migration **0009_studio**, and **21 scheduled jobs**. No campaign, ad set or creative
creation is exposed. No schema migration is added by T8; reservation accounting
metadata lives in the existing tenant-scoped durable JSON records.

| Catalog / tool suffix | HTTP route | Permission |
|---|---|---|
| `studio.adsets_list` / `jeeta_studio_adsets_list` | `GET /api/studio/adsets?capability_id=…` | `studio.work` |
| `studio.adset_bind` / `jeeta_studio_adset_bind` | `POST /api/studio/adsets/bind` | `studio.work` |
| `studio.budget_move` / `jeeta_studio_budget_move` | `POST /api/studio/budget-moves` | `studio.manage` |

All three require an active workspace, approved paid strategy, selected channel/group
and a connected, scoped ad account. Binding checks authenticated account membership;
replay keys reject changed payloads. Binding an already active set brakes the paid
lane and requests a safety pause until its budget is authorized.

A budget move is an **absolute daily setting**, never an actual spend entry.
Default policy dispatches immediately. Revision-bound human consent, when configured,
leaves the move queued; the existing minute `studio_control` job dispatches it through
fresh authorization after consent. It also refreshes period/frame exposure before
reconciling status. No new budget amount is chosen automatically.

The shared reservation gate locks the current strategy, capability, Studio control
and all linked live budget caps before recording `Sending`. Provider calls run after
commit. A daily reservation multiplies the amount by the ceiling of remaining days
in each cap's own UTC period (Total caps use the finite strategy period). Capability
spending policy, lane caps, observed spend, manual historical spend and outstanding
exposure all apply. `BUDGET_CAP` is HTTP 409 and the identical structured MCP error.
Known replacements hold max(old,new) while uncertain; confirmed replacements retain
unobserved elapsed exposure. Unknown writes remain reserved across restarts and are
never blindly retried. Read-back of the matching absolute setting can resolve them.

SMS outbox claims price the shared GSM-7/UCS-2 segment count using persisted
`unit_cost_minor`; 160/161 ASCII and 70/71 Turkish characters cost 3/6/3/6 at a
three-minor-unit segment price. Budget-bound publishing uses one explicit publication
operation. Missing price, unsupported units, mismatched currencies or undefined
quantities refuse before provider I/O. Existing unmetered publishing remains available.
An accepted send with no reported actual cost retains its upper bound as exposure.

Measurement corrections replace the provider's ad-set/day/currency bucket and adjust
cap accounting atomically with evidence. Complete elapsed buckets transfer reserved
exposure to observed spend; uncertain and overlapping buckets remain conservatively
held. The measurement cycle (an ad set's numbers at most every six hours) brakes only the paid lane on budget/status drift,
exposes a work item in `studio.pending.paid_alerts`, and requests `Paused` status.
The comparison uses the latest Applied reservation, including brake-release resumes
and their authorised daily budget. Publication access/provider failures persist a
category and retry time (1 hour, 6 hours, then daily), without learning or blocking
other publications and paid spend/drift checks. Binding failures are audited per
target and do not stop checks of other bindings. Insight requests and accepted daily
buckets use the ad account timezone (`timezone_name` from Meta; Europe/Istanbul fallback).
Observed spend is checked against lane and linked item caps independently of work
hours and operation limits; those eligibility checks gate new budget moves only.
An active binding and its required safety brake commit together. Receipt replay
restores a missing brake, and periodic rechecks cover bindings without reservations.
Rollover refusal likewise persists the brake before pausing. Unknown pause outcomes
report residual provider exposure. Jeeta guarantees preflight authorization caps;
providers can still incur in-flight or externally initiated spend, which remains
recordable even above a cap. Status changes never use `set_daily_budget(0)`.

Validation: `studio_paid` covers the application and real PostgreSQL concurrency;
`budget` preserves truthful historical spend; `twin_parity`, `studio_http` and
`studio_mcp` exercise surface effects, strict schemas and errors.

### M3 Task 9 — read-only inbox attribution

At the Task 9 boundary the release remained at **121 MCP tools / 15 Studio operations**, **62 tables**,
migration **0009_studio**, and **21 scheduled jobs**. Task 9 adds the internal
`results::attribution::attribution_for_ad` projection for learned/overview callers;
it adds no catalog row, HTTP route, MCP tool, migration or intake job. The public
learned/overview integration belongs to the five-region panel task (T10).
`Deps::attribution()` reuses M2b's tenant-scoped reader over immutable
`journey_attribution` (migration **0008**, not the plan's prereconciliation 0007).

`AttributionQuery { binding_id, ad_id, from, to }` requires `studio.work`, an active
workspace, and a nonempty half-open acquisition window `[from,to)`. A foreign
binding is not found. Historical reads remain possible after strategy archive;
they authorize evidence only, never publication or spending. The current strategy
selects capability groups when present; after archive the binding's birth strategy
supplies that selection. Actual group membership and connected Ads access are read
again after provider calls.

A result carries only the journey ID, original provider acquisition time, erasure
flag, and an optional binding/chain. Attribution requires all of these proofs:

- The retained Meta lead-gen event identifies the actual acquisition's Page
  capability and Page ID, including for repeat journeys. Raw form bodies are never
  read. Keyset pagination reaches older events after raw-body retention.
- The Page (or Page-bound Messenger capability) and Ads capability share a group
  explicitly selected for the paid channel. An arbitrary shared group is insufficient.
- The Ads credential verifies the account and its listed ad set/campaign. The ad
  resolves to that set, or immutable stored ad-set evidence matches it. A missing
  resolution does not discard independently verified stored evidence; contradictory
  set/campaign evidence cannot be used.
- The account/set has one binding, and its chain identifies the persisted paid arm
  and birth hypothesis. A shared campaign alone never selects an arm.

Missing or changed proof leaves the journey in the result with null binding/chain.
The projection never fetches leads, consumes events, changes first touch or journey
ownership, writes inbox data, updates rewards, or returns personal lead content.
Erased people remain safe ID/time-only tombstone projections. Event metadata is
scanned through the existing paginated read port; no new indexed lookup is added.

`studio_attribution` runs the eight named T9 contracts plus stored-evidence,
permission/status/window, archive/pagination and concurrent-group-change cases
against both the transactional fake and real PostgreSQL: **12 tests per adapter**.
Fixtures use the M2b consumer; optional stored ad-set variants additionally exercise
its immutable repository contract. No provider-live verification is claimed.


## M3 Task 10 — Five-region Growth Studio

At the M3 Task 10 boundary the release had **124 MCP tools / 18 Studio operations**, **62 tables**,
migration **0009_studio**, and **21 scheduled jobs**. This task adds no tables or jobs.

| Shared row / MCP tool | HTTP | Strategy gate / permission |
|---|---|---|
| `studio.overview` / `jeeta_studio_overview` | `GET /api/studio/overview` | Gated / `studio.work` |
| `studio.ledger` / `jeeta_studio_ledger` | `GET /api/studio/ledger` | Exempt / `studio.work` |
| `studio.ledger_export` / `jeeta_studio_ledger_export` | `POST /api/studio/ledger/export` | Exempt / `studio.work` |

All three independently require an active workspace. Ledger read/export remain available
when the strategy is absent or archived. Queries use a half-open RFC3339 `from`/`until`
window, optional stable `hypothesis_id` and `lane`; ledger also accepts an exclusive
sequence cursor `before` and `limit` from 1 to 500 (default 50). Filtering resolves
historical target chains in the tenant repository, preserving relevant global brake/policy
and takeover evidence. Sparse matches continue across bounded 500-row storage chunks.
Export follows the same cursor/filter to exhaustion and returns identical
`{filename, media_type, content}` on HTTP and MCP. CSV cells are quoted, dangerous
spreadsheet prefixes neutralized, payload secrets masked and transport URLs/bytes removed.
The response contains the full export in memory; this is not a streaming download service.

`/studio` is one responsive screen with five regions: Strateji, Plan, Bugün,
Öğrenilenler and Günlük. The hypothesis, lane and time filters drive the shared projections;
the seven-day Istanbul plan switches Liste/Takvim over the same slot IDs. Mobile stacks
these same regions. Confidence bars distinguish prior from derived confidence. Human
approval remains a blocker on Ready, never a lifecycle state. Unknown publication warns
against resending; agent overdue status comes from existing `work.pending`.

Contextual controls cover proposal into the strategy draft, slot detail/cancel, file upload
and content submission, human consent, lane policy and brakes, trend/judgment entry,
external ad-set binding and daily-budget moves. The server remains authoritative for
permissions, revision fences, paid eligibility and budget caps. Organic stays visible
when blocked; paid actions require the connected account and selected strategy lane.
No ad creation, independent calendar/trend screen, installation or commission feature
is added.

Verification targets: `studio_projection` (also named `studio_views` by the plan),
`studio_http`, `studio_mcp`, behavioral `twin_parity`, and `StudioPage.test.tsx`, plus
TR/EN key parity, panel type checking/build and the full workspace checks. Provider
operations in these tests use local fixtures, not live customer accounts.

## M3 Task 11 — Growth Studio acceptance

M3's implemented release contains **62 tables (48 + 14)**, **124 MCP tools
(106 + 18)**, **18 Studio operations**, **21 scheduled jobs** and migration
**0009_studio**. The earlier Task 0–9 release tables above are historical snapshots.
Task 11 adds tests and documentation; it adds no product operation, provider or migration.

The exact `studio.*` / `jeeta_studio_*` suffix set is:
`brake`, `policy_set`, `approve`, `pending`, `slot_get`, `slot_cancel`,
`trend_record`, `hypothesis_propose`, `file_upload`, `piece_submit`, `learned`,
`judgment_record`, `adsets_list`, `adset_bind`, `budget_move`, `overview`,
`ledger`, `ledger_export`. Only brake and ledger read/export are strategy-exempt;
all 18 independently require an active workspace. Jobs, signed asset retrieval,
M2b attribution reads and the existing work integration add no tools.

```sh
cd rust
make smoke-studio
cargo test --locked --workspace --test studio_rules --test twin_rule --test gate_rule
```

`smoke-studio` runs seven in-process scenarios with the transactional fake and
scripted connectors, without a database, provider credentials or live customer data:

- Real strategy approval, seven-day planning, upload/submission, default publication,
  receipt replay, 24h/72h/7d measurement, idempotent learning and shared projections.
- An externally seeded Meta set, public binding and reserved absolute budget update,
  M2b intake-generated journey attribution, read-only chain join and paid projection.
- Lost publication response followed by a new service instance: no blind resend.
- Archive followed by due historical measurement; new execution refuses and a rebound
  account cannot read the earlier account's evidence.
- Thirty-day file cleanup after archive, with hashes, publication and ledger retained.
- Both workers held at pre-dispatch barriers when the brake is pressed, with restart
  persistence and tenant isolation.
- Two concurrent consumers of the same remaining cap, plus idempotent settlement.

`studio_rules` calls every public write dispatcher directly with missing strategy and
inactive workspace contexts, so middleware alone cannot satisfy the gate invariant.
It injects forged chain components, runs scheduled jobs under each execution blocker,
checks default consent behavior, exercises hard-cap refusal and concurrent reservations,
and attempts to overwrite measured confidence through ordinary hypothesis updates.
Syntax-tree checks additionally pin real HTTP/MCP handlers to shared services, the
paid port's operation set, dependency/connector boundaries and connector write sites.
The exact catalog excludes ad creation, commissions and field installations; only
M2b consumes lead events. B6/B7/B9 evidence includes behavior and races, not just scans.

For database-backed parity, tenant isolation and reversible migration contracts,
configure `JEETA_TEST_DATABASE_URL` as described above and run the full workspace
checks. `twin_parity`, `studio_http`, `studio_mcp`, `studio_paid`, `studio_brakes`,
`studio_measure`, `studio_attribution` and `studio_projection` cover the lower-level
contracts; the smoke does not replace those PostgreSQL tests. These fixtures prove
application behavior, not live Meta/X approval, provider availability, actual billing
or the provider's eventual spend. The broader release checks remain `make check panel-test panel-build`.


## Growth Studio materials library and olay-driven publishing

Spec `docs/superpowers/specs/2026-11-03-studio-materials-design.md` (decisions D1–D59).
Migrations `0021_studio_materials` (seven tables) and `0022_studio_posts` (three tables): 87
tables with `0019_inbox_public`. Studio adds 26 catalog rows (17 MCP twins, 9 panel-only);
with the inbox rows the release has 201 rows and 163 MCP tools.

**Material-gated by construction (D1, D2).** Every medium of a piece is a material of the
library; `studio.piece_submit` refuses a piece that shows none eligible as an anchor
(`not_a_material`, `no_eligible_material`, `material_refused` with each material's code), and
the publisher re-checks at publish time and holds (`material_check_hold`, never a failed run).
The caption truth check (§7) reports caption findings at submission and holds at publish until
an owner or manager releases those exact findings for that revision; an eligibility refusal is
never releasable. Pieces submitted before the library record no material use and hold with
`no_material`.

The library needs no approved strategy (D35); planning and publishing do.

| Use case / MCP tool after `jeeta_` (dots as `_`) | HTTP | Gate |
|---|---|---|
| `studio.olays_list`, `studio.olay_get` | `GET /api/studio/olays[/{olay_id}]` | Exempt |
| `studio.olay_create`, `studio.olay_update` | `POST /api/studio/olays`, `PATCH …/{olay_id}` | Exempt |
| `studio.materials_list`, `studio.material_get` | `GET /api/studio/materials[/{material_id}]` | Exempt |
| `studio.material_add`, `studio.material_tag` | `POST /api/studio/materials`, `PATCH …/{material_id}/tags` | Exempt |
| `studio.slot_materials` | `GET /api/studio/slots/{slot_id}/materials` | Exempt |
| `studio.calendar_list` | `GET /api/studio/calendar` | Exempt |
| `studio.shoot_list`, `studio.shoot_request`, `studio.shoot_resolve` | `/api/studio/shoot-requests[/{request_id}/resolve]` | Exempt |
| `studio.post_requests` | `GET /api/studio/post-requests` | Gated |
| `studio.posts_propose` | `POST /api/studio/post-requests/{request_id}/proposal` | Gated |
| `studio.posts_list`, `studio.weekly_summary` | `GET /api/studio/posts`, `GET /api/studio/summary` | Gated |

Panel only, an owner's or manager's decision in person (D4): `studio.olay_confirm`,
`studio.material_permission`, `studio.material_free`, `studio.material_bind`,
`studio.material_delete`, `studio.calendar_set`, `studio.material_policy_set` (exempt), and
`studio.material_check_release`, `studio.posting_policy_set` (gated). An agent may give its own
AI image a share permission only while it depicts nothing and names no person (D5, D38).

**Olay-driven publishing (§14).** `studio_plan` runs every 10 minutes and never creates a post.
Its triggers write post requests (work items: `studio.pending`'s `post_requests`,
`work.pending` kind `studio_post_request`) or çekim listesi items: an olay's new eligible
materials 30 minutes after their last change, a calendar occasion within its lead, a channel
without a feed post for four days. An agent answers a request with `studio.posts_propose`,
checked all-or-nothing (formats per kind, materials at their time, lead, horizon, quiet hours
and caps in the posting policy's zone, each post at its own offset) and materialized as planned
slots at once. A post enters the pending work at its preparation start (story 2 h, feed post
and carousel 24 h, reel and TikTok video 48 h), is never claimed past its grace, and retires
`missed_grace` then, unless an attempt may still be going out. Stories go out on Instagram
only (D60): one JPEG of at most 8 MB or one MP4 of 3 to 60 s, without text, never measured
nor learned from; everywhere else a story is `format_unsupported`. Once per
workspace the planner retires the weekly quotas' planned and ready organic slots
(`replanned`), never one whose publish is in flight; the paid lane keeps its weekly positions.

KVKK: materials that show people are erased with the person (`inbox.people.erase`) and 24
months after their olay by `StudioFilesCleanup`, which deletes an erased material's bytes once
no attempt in flight shows them. Replay receipts keep ids, never the records (D40).

The panel's Growth Studio has two tabs for it: **Materyaller** (Yükle with the phone's camera,
Olaylar, a material's tags, permission and "kullanıldığı yerler", Takvim, Çekim listesi) and
**Paylaşımlar** (Plan: the requests waiting for the agent and the planned posts; Haftalık özet;
Paylaşım ayarları). Today's slot card shows a piece's materials and its material check.

Deploy: read `studio.pending` on each workspace first; re-submit or cancel the Ready pieces
that will hold with `no_material`. The first planner run after the deploy retires the weekly
quotas' organic slots once.

## M4 Task 1 — durable billing storage

The implemented storage boundary is **67 tables**, **12 migration pairs** (latest
`0012_m4_grandfathered_backfill`), **124 MCP tools** and **21 scheduled jobs**.
This task adds repository contracts; payment reporting, operator confirmation and panel
redemption surfaces belong to M4 Tasks 2–4. The existing M3 release tables above are historical.
There is no payment provider, subscription, credit balance or automatic entitlement expiry.
Price, currency and bank instructions remain deployment inputs for the subsequent billing
operations, not business constants derived from test fixtures.

`payment_notifications` stores immutable evidence through insert-only repository methods:
reporter, request key, amount in minor units, currency, payment/report timestamps and a sealed
bank reference. The same request key is unique within a workspace. Secret-bearing payment and
challenge rows have masked Debug and do not implement serialization. `workspace_billing`
creates a stable `JEETA-<8 uppercase workspace UUID hex digits>-<6 random decimal digits>`
reference once under the workspace lock, retrying unique-reference collisions.

A paid entitlement requires a payment from the same workspace and a confirming platform
operator. Confirmation stores an unactivated grant; activation records time and the redeeming
user. Grandfathered grants have no payment or operator. Only one nonrevoked grant may exist per
workspace; revocation retains the row and its reason, and a later grant may reuse the same
payment. `activation_codes` stores only a keyed 32-byte digest and challenge metadata. Challenges
are restricted to `billing.activate`, have no designated recipient, retain consumed rows for
replay refusal, and cap failed attempts at five. Current-owner authorization and code generation
are implemented by the later redemption use case.

Billing writers lock the workspace before grants/challenges, retaining the lock until the
caller commits or drops its bundle. PostgreSQL uses `FOR NO KEY UPDATE`, compatible with
unrelated ledger foreign-key locks; the fake serializes writes and refreshes its snapshot.
Tenant status mutation rejects another workspace. Both status mutation ports require a reason
and actor and atomically append `platform.workspace_status` with `from`, `to`, `reason`, `by`.
A repeated status is a no-op. This specified port has no timestamp parameter, so its audit uses
transaction time (fixed transaction time in the fake); other billing timestamps come from callers.
Registration still creates pending workspaces and `workspace.info` remains read-only. Task 3
replaces the legacy console status operation with the ruled payment/status state machine.

All four billing tables have ENABLE/FORCE RLS and tenant composite foreign keys. Platform access
uses the existing explicit platform transaction, with no superuser/BYPASSRLS role. The separate
backfill manifest is platform-only. Backfill IDs are deterministic per workspace and the manifest
retains the entire original row plus its workspace ledger watermark. Repeated up skips existing
grants. Data down removes only untouched owned rows without later ledger history, other grants
or challenge references; edited/revoked/runtime-associated rows and their manifest entries stay.
It never changes workspace status. Schema downs preflight and lock their tables, then refuse
atomically if live rows remain. Roll back live installations through a preserved backup, not by
dropping durable payment history. Migrations 0001–0009 are unchanged.

Verification: `cargo test --locked --workspace --test billing_repos --test migrations` runs
shared fake/Pg contracts, ordinary-role RLS and composite FK checks, challenge replay/attempt
checks, concurrent grants/reference creation, and up/down/up/repeated-down/live-row preservation.
The named `m4_billing_storage` and `m4_billing_contracts` targets also run in the workspace suite.


## M4 Task 2 — tenant payment status and bank-transfer evidence

At the Task 2 boundary: **136 catalog rows**, **125 MCP tools**, **67 tables**,
**12 migration pairs**, **21 scheduled jobs**. Task 2 adds no migrations or provider calls.
Operator confirmation and panel code redemption remain Tasks 3–4; this change does not
claim those flows are implemented.

| Use case | Panel route | MCP tool | Permission / status |
|---|---|---|---|
| `billing.status` | `GET /api/billing` | None (panel only) | Active membership + `workspace.read`; every workspace status |
| `billing.report_payment` | `POST /api/billing/payments` | `jeeta_billing_report_payment` | Current owner + `team.manage`, including effective key scopes; active or pending, never suspended |

Both are strategy-exempt. These are exact status exceptions; team, keys and capabilities
remain unavailable while pending. Fresh registrations report through their panel session;
existing authorized keys can report after a workspace returns to pending. No unpaid key
issuance or alternate agent authentication is introduced.

The required deployment variables `JEETA_PRICE_MINOR`, `JEETA_PRICE_CURRENCY` and
`JEETA_BANK_INSTRUCTIONS` apply to both `serve` and `mcp-stdio`. No price, currency or bank
instructions default is supplied. Status returns those read-only instructions and the stable
workspace payment reference, the latest payment, and the latest grant including revoked history.
`confirmed` means a paid grant has existed for that payment, even after revocation; it does not
mean active access. Codes, sealed evidence and operator identity are absent from these DTOs.

Report JSON contains exactly `reference`, `amount_minor`, `paid_at` and `request_key`.
Reference matching ignores whitespace and ASCII letter case. Amount must be positive;
amounts different from the configured price are retained for operator review. `paid_at` is a
nonfuture RFC 3339 timestamp with at most microsecond precision (PostgreSQL's precision).
The nonblank request key is at most 128 bytes. Workspace and reporter come from authentication.
Unknown fields, including codes and caller-supplied workspace/currency, are rejected.

Reports seal the normalized reference and append an ID-only `billing.payment_reported` event
in the same workspace-locked transaction. The same request key with identical normalized
reference, amount and payment time returns the stored payment and currency; changed evidence
is `CONFLICT`. Payment reporting never changes workspace status, entitlement, strategy,
capability verification or connection status. Concurrent retries produce one payment/event.

`cargo test --locked --workspace --test billing` covers the Task 2 app, PostgreSQL HTTP and
real MCP transport tests (the `billing/m4_billing_*` modules), including cross-surface retries,
owner/scopes, rollback, restart, history and exact billing schemas/status exceptions. Binary
unit test `billing_config_rejects_missing_or_invalid_values` verifies required configuration.


## M4 Task 3 — operator confirmation and explicit workspace transitions

At the Task 3 boundary: **141 catalog rows**, **125 MCP tools**, **67 tables**,
**12 migration pairs**, **21 scheduled jobs**. No new migrations, jobs or MCP tools.
The six rows below are **panel-only**, strategy-exempt and available regardless of workspace
status, with a separate authenticated operator session and the existing mutation request header.
There are no `jeeta_platform_*` or `jeeta_ops_*` tools.

| Use case | HTTP | Risk |
|---|---|---|
| `platform.payments.list` | `GET /api/platform/payments` | Read |
| `platform.billing.confirm` | `POST /api/platform/workspaces/{workspace_id}/payments/{payment_id}/confirm` | Write |
| `platform.billing.reissue` | `POST /api/platform/workspaces/{workspace_id}/payments/{payment_id}/reissue` | Write |
| `platform.billing.revoke_activation` | `POST /api/platform/workspaces/{workspace_id}/revoke-activation` | Write |
| `platform.workspaces.suspend` | `POST /api/platform/workspaces/{workspace_id}/suspend` | Write |
| `platform.workspaces.resume` | `POST /api/platform/workspaces/{workspace_id}/resume` | Write |

The operator list decrypts only payment references and exposes amount, currency, paid/report times
and the matching open entitlement. The operator must compare all evidence with the bank transfer
before confirmation; a tenant's reported amount does not settle a payment automatically.
Confirmation creates an **unactivated** paid entitlement and an eight-character `[A-Z0-9]` code,
valid for 72 hours with five failed guesses allowed. It never activates or resumes the workspace.
The code is generated uniformly from secure random tokens and stored only as an HMAC-SHA256 digest,
bound to workspace, entitlement and `billing.activate`. Evidence and code responses use
`Cache-Control: no-store`; their DTOs do not implement Debug. Plaintext delivery is once only,
for operator out-of-band handoff. Lost responses require explicit reissue.

Retrying confirmation of the same payment with an open grant returns its current state and
`activation: null`, without writes/audit, even after activation or suspension. A different payment
conflicts. Reissue requires a pending workspace and matching unactivated paid grant; it invalidates
the old challenge, resets attempts and starts a fresh 72-hour lifetime without changing the grant.
After revocation, the same payment can create a new grant/code; closed history and evidence remain.

Suspend accepts active → suspended and retains the grant. Resume accepts suspended → active only
with an activated open paid or grandfathered grant. Repeating the resulting status is a no-op;
pending workspaces cannot use either operation to activate. Revoke closes any open grant,
invalidates its challenge and returns active/suspended/pending workspaces to pending payment;
already pending without a grant is a no-op. Suspend and revoke require `{ "reason": "…" }`,
trimmed and 1–500 characters. Refunds remain outside the application.

Each write locks and rereads the workspace and commits all effects once. Billing audit actions are
`billing.confirmed`, `billing.code_reissued`, `billing.activation_revoked`; status transitions append
`platform.workspace_status` with from/to/reason and operator actor. No reference or code enters
billing audit payloads. The old `platform.workspaces.set_status` row, use case, panel client helper
and `PATCH /api/platform/workspaces/{workspace_id}/status` route are removed (404).
The existing workspace page offers reasoned suspension and entitlement-preserving resumption.
Owner code redemption is Task 4; the dedicated operator payment console is Task 6.

Fast verification: `cargo test --locked --workspace --test billing --test platform`. The `platform`
targets include `platform/m4_platform_payments.rs`, `platform/m4_payment_races.rs` and
`platform/m4_platform_payments_http.rs`: shared fake/Pg behavior, real concurrent confirmations,
SQL-failure rollback after code/status writes, exact audit counts/actors, cross-workspace refusal,
operator/tenant session separation, request-header enforcement, no-store and legacy-route removal.
The complete catalog/HTTP/MCP parity tests retain the exact 125-tool count.

## M4 Task 4 — workspace-locked panel activation

Current implemented boundary: **142 catalog rows**, **125 MCP tools**, **67 tables**,
**12 migration pairs (0001–0012)**, **21 scheduled jobs**. No new migration, job or MCP tool.

| Use case | Panel route | Permission / status |
|---|---|---|
| `billing.activate` | `POST /api/billing/activate` | Human session, `team.manage`, active current owner membership; pending payment only |

The row is panel-only, strategy-exempt and has an exact PendingPayment status exemption.
There is no MCP activation handler, tool or schema. The existing mutation request header is
required. `{ "code": "…" }` is the only input; successful and validation responses use
`Cache-Control: no-store`. Invalid request bodies receive sanitized errors and count as guesses.

Redemption acquires the same workspace lock as confirmation, reissue, suspension and revocation
before reading the challenge. It then locks the caller's membership and current role and checks
both again inside the transaction. Any current owner may redeem; a stale former-owner context
cannot. Ownership changes do not invalidate a challenge. The workspace/grant/action-bound HMAC
is verified in constant time. Issuance checks all challenge digests in the workspace, including
invalidated and consumed history, and regenerates any collision under the workspace lock.

Each incorrect or malformed code commits one failed attempt before returning `VALIDATION`.
Five attempts lock the challenge even for a correct code; only operator reissue resets it.
The 72-hour expiry is exclusive (`expires_at <= now` is refused). Absent, consumed or invalidated
challenges cannot change payment or status. A successful redemption atomically consumes the
challenge, records the redeemer and activation time on the paid grant, changes the workspace to
active, and appends `billing.activated` with IDs and redeemer only. Lost responses recover through
billing status; replay cannot undo suspension or revocation. No payment action approves strategy,
verifies capabilities or connects an agent; existing `confirm: true` actions remain intact.

Fast verification: `cargo test --locked --workspace --test billing --test platform --test gate_rule --test twin_rule --test catalog`.
`billing/m4_payment_codes.rs` and `billing/m4_payment_code_storage.rs` run shared fake/Pg contracts
for guesses, expiry, ownership and role locks, binding/replay, historical digests, rollback and the
full activate/suspend/resume/revoke/reconfirm lifecycle. Platform contracts exercise both lock
orders with a held real transaction; PostgreSQL also injects a final-audit SQL failure. HTTP and
MCP tests verify session/header requirements, code secrecy, no-store and the exact 125-tool set.

## M4 Task 5 — readiness and redacted operational health

Boundary: **143 catalog rows, 125 MCP tools, 67 tables, 12 migration pairs,
21 scheduled jobs**. The only added catalog row is `ops.health` →
`GET /api/platform/health`: panel-only, Exempt / Always / Read. It requires an
operator `jt_platform` session; tenant sessions and API keys cannot open it.
`GET /healthz` remains liveness (`200 {"ok":true}`). `GET /readyz` returns only
`{"ok":true|false}` with 200/503, checking completed boot/migrations, database
connectivity and local FileStore read/write availability. The file probe writes a nonempty
4 KiB payload, fsyncs, reads and compares it, then removes its reserved non-tenant file
through the active store's directory handle. A changed directory identity is degraded,
including a rename followed by recreation at the configured path. Readiness and health
bound the store probe to two seconds; results are not cached. Connector reports,
recovery markers and disk capacity do not gate readiness. Neither `/readyz` nor
`/metrics` has a catalog row or MCP tool; both paths are reserved from SPA fallback.

`JEETA_METRICS_TOKEN` is required and nonblank for **serve** (not mcp-stdio).
`GET /metrics` requires `Authorization: Bearer <token>`; cookies do not substitute
for the token. Authentication compares SHA-256 digests in constant time. Responses
use `text/plain; version=0.0.4`, stay within 256 KiB, and never truncate a metric.
HTTP counters use registered route templates (unknown paths collapse to `other`),
connector counts aggregate across tenants by fixed provider kind, and job and
webhook outcome labels are fixed sets. Workspace IDs appear only in authenticated
operator JSON, never metric labels. Pool reachability/occupancy, available disk
bytes, job outcomes, reconnect counts and accepted/unrouted/unresolved webhook
counters are process-local. Unresolved includes signed bodies the parser cannot
interpret and NetGSM intake without an unambiguous capability. A signed, unrouted
Meta webhook still returns 200 and increments `unrouted`; it stores no event.

Health exposes RFC3339 observation and process-start times, explicit
`history: "unknown_before_process_start"`, job last-success times (null until a
success) and failure totals. Counters reset on restart; there is no persistent
counter history or new table. Missing probes remain `unknown`, never healthy.
Connector projection reads only workspace ID, kind and reconnect/expiry metadata;
it never selects sealed credentials, full public JSON, messages or payment evidence.
A failed connector projection has its own state and does not change DB reachability.

`JEETA_RECOVERY_STATUS_DIR` is optional; when set it must be an absolute directory,
protected from tenant writes and readable by the service. Task 9 writes these
**verified-success artifacts** atomically; this task only reads them (maximum 4 KiB
per file). Minimal schemas, with RFC3339 timestamps:

```json
// backup-status.json: publish only after a completed and verified full backup
{"completed_at":"2026-10-26T01:00:00Z"}
// wal-status.json: publish only after confirmed WAL archive success
{"archived_at":"2026-10-26T01:05:00Z"}
// offsite-status.json: publish only once the other place holds the copy
{"copied_at":"2026-10-26T01:20:00Z"}
```

Never publish a current timestamp merely because a timer ran. Missing, malformed or
oversized files are `unknown`; future timestamps and backup age >24 hours, WAL
age >15 minutes or off-site copy age >48 hours are `degraded`. Available disk <10% is `degraded`. Capacity uses
`/usr/bin/df -Pk -- <files-directory>` without a shell (GNU coreutils, included in
the Linux deployment); inability to observe capacity is `unknown`. No new crate
or unsafe FFI is introduced for this probe.

Production uses `JEETA_LOG_FORMAT=json` to stderr/journald. Internal errors log
fixed error categories, never arbitrary error chains, input bodies or URLs.
`rmcp` is capped at warnings even when a more-specific filter requests info/trace.
Domain audit entries remain separate from operational logs; journald retention
remains 30 days / 1 GiB as configured by deployment.

Slowness is reported: a statement of 250 ms or more is logged as a warning (its text, never the
values bound), and a `GET /api/…` that takes two seconds or more is a warning in the log and an
issue in Sentry named by its route template, at most once an hour per route. Text answers of 1 KiB
or more leave gzipped to a client that takes it (`bin/jeeta/src/compress.rs`).

Fast verification (includes all ten named acceptance tests, metadata Pg/fake parity,
operator session isolation, exact catalog/gate/twin assertions and subprocess stderr
canaries with separate ledger assertions):

```sh
cargo test --locked --workspace --test ops --test m4_observability --test catalog --test gate_rule --test twin_rule
```


## M4 Task 6 — platform console and operator recovery

Boundary: **144 catalog rows, 125 MCP tools**; no migrations or new tools.
`platform.operators.reset_password` is the sole added row:
`POST /api/platform/operators/{operator_id}/reset-password` with `{password}`,
panel-only / Exempt / Always / Write. It requires a different authenticated
operator and the panel mutation header. Tenant cookies and bearer/API keys do
not authorize it; operator cookies cannot authorize tenant routes.

`OperatorRepo::{set_password,lock_all}` and `PlatformSessionRepo::revoke_all`
provide atomic reset and session revocation in Pg and the transactional fake.
Operator lookup for login locks its row through password verification and session
insertion. Reset hashes before beginning its transaction. Pg locks the operator
table against concurrent inserts when checking the sole-operator predicate,
then locks rows; reset updates the hash and deletes all target sessions in one
commit. Another operator's sessions remain valid. Passwords require at least
12 Unicode characters; neither password nor hash enters reset logs.

`JEETA_PLATFORM_BOOTSTRAP_RESET=1` selects startup recovery instead of bootstrap
and requires both bootstrap variables. Exactly one matching-email operator must
exist; zero/multiple/mismatch abort boot. Absent flag or `0` retains ordinary
bootstrap's existing-operator no-op. Other flag values and short passwords are
configuration errors. Remove all three variables after recovery. Recovery may
commit even if a later boot stage fails. See
[operator access](../docs/operations/operator-access.md) and
[deployment](../docs/operations/deployment.md).

The operator-only navigation links workspaces, payment reports and sanitized
health. Payment confirmation/reissue responses display the one-time code and
expiry in page-local state, never query/mutation caches, localStorage or telemetry;
navigation discards it. Confirmation retries retain the returned current workspace
status. Suspend/revoke require reasons; resume reads “Yeniden aç”. Health renders
explicit sanitized fields and hosts the other-operator reset form.

The operator payment list uses `PlatformRepos::payment_entitlements_latest` to
read the latest grant per `(workspace_id, payment_id)`, including revoked grants.
PostgreSQL uses one bulk `DISTINCT ON` query; the fake and wrappers share the same
ordering (`confirmed_at DESC, id DESC`). Together with the payment evidence read,
listing uses two fixed queries rather than one entitlement lookup per payment.
`entitlement_get` retains its open-grant semantics for confirm, reissue and resume.
The console distinguishes “Revoked” from “Waiting for approval” after reload, and
re-confirming a payment displays its new open grant. A shared fake/Pg contract
covers confirm → activate → revoke → list → re-confirm, multiple workspaces and
separate payments within one workspace; a browser test verifies the
states and reissue availability.

Fast verification includes `platform/m4_platform_access.rs` in app/Pg aggregates,
`platform/m4_platform_access_http.rs`, `m4_operator_reset` and exact catalog/twin
rules. Shared contracts test both lock orders on fake and real PostgreSQL,
password replacement, target-only revocation and invalid recovery cardinality.
The binary test exercises absent/zero/one flags through real startup and checks
Argon2 replacement plus session revocation. Browser tests assert labels,
confirmation retry, code cache absence/navigation lifetime, reason forms, operator
navigation and sanitized health field selection.

## M4 Task 7 — tenant first-run journey and provider setup

`/billing` and `/onboarding` derive progress from the existing workspace, billing,
work/strategy, team, API-key and capability APIs. Home, connection and key pages link
back to the journey. No completion flag, table, seed, catalog row or MCP tool was
added: the Task 6 boundary remains **144 catalog rows / 125 tools**.

A pending owner can prepare strategy and report bank-transfer evidence. The billing
page displays configured price/currency/bank instructions and the workspace reference
read-only. Operator confirmation leaves access pending until a current owner redeems
the delivered code. Guidance explains the 72-hour expiry, five-attempt lockout and
operator reissue. Suspension keeps entitlement visible; revoked grants lead back to
payment. Workspace activation, payment confirmation, strategy approval, connector
verification and recent agent contact remain separate indicators. The agent step
explains that the tenant's own scheduler must run.

Billing queries use `gcTime: 0`, abortable reads and explicit removal on page exit.
Evidence submissions and activation input/results stay outside mutation caches;
late responses cannot repopulate an exited page. Activation codes never enter URLs,
storage or logs. API-key plaintext is component-local, copied only on an explicit
click, and lost on dialog close/navigation; creation responses are not cached.

Provider guidance derives `${JEETA_PUBLIC_BASE_URL}/oauth/callback/{meta|instagram|x|tiktok|linkedin}`
from the existing hooks API's configured public base, preserving any path prefix.
It displays actual webhook addresses, reconnection requirements and access expiry.
The missing-app `CONFLICT` reason is shown as “The provider app is not configured”;
other conflicts retain their normal error handling. Hook data is page-scoped too.
Existing connector forms continue to own credential entry. The panel is
English only.

`cargo test --locked --workspace --test onboarding` runs the real-router/PostgreSQL
journey tests, including pending/confirmed refusals, independent activation gates,
current-owner redemption, suspend/reload/resume and narrow-scope refusals. Browser
coverage in `BillingPage`, `OnboardingPage`, `ApiKeysPage` and `ConnectPage` exercises
navigation, state changes, secret lifetime, provider failures and callback addresses;
`api/billing.test.ts` checks exact wrapper routes and payloads. Ownership-transition
setup changes the membership through the repository after issuing a challenge because
pending workspaces correctly prohibit team mutations; redemption uses the real route.

## M4 Task 9 — daily backup, WAL and isolated recovery

T067 supplies `scripts/backup.sh`, `scripts/restore-drill.sh`, the backup service/timer
and reversible synthetic drill fixtures. T072 supplies `jeeta recovery-verify`,
explicit reversible `recovery-canary-up`/`recovery-canary-down` provisioning, the
60-second WAL probe, Rust restore tests and the `restore-drill` CI job.

`recovery-verify` uses protected environment/key-file configuration and the ordinary
DB role. It requires exactly the embedded successful sqlx versions/checksums, FORCE
RLS on tenant tables and a matching sealed canary, without migrating or serving.
`serve` rejects unknown/dirty/changed applied migrations before migration or binding.
See [the recovery runbook](../docs/operations/backup-restore.md) for canary custody,
Unix-socket hooks, logical/PITR differences, isolation and recovery commands.

Run `make restore-drill` for the real-binary logical/PITR shell harness and
`cargo test --locked -p jt_pg --test m4_restore` for SQL-only restore contracts
(`JEETA_TEST_DATABASE_URL` required). The harness builds one debug binary and uses
PG16 host tools in a private network namespace, or a uniquely named disposable
`postgres:16` container plus the host verifier over a mounted Unix socket.
Python 3/libseccomp enforce Unix-only sockets for that verifier. CI requires host
tools and uploads fixed PASS categories only.

The owner checks daily backup completion, `ops.health` and off-machine custody,
and records **both** logical restore and PITR drills monthly (RPO 24 h, RTO 1 h),
including recovery of the original master key and file evidence. The shell writes
`backup-status.json` with `completed_at` only after verified success. With optional
absolute `JEETA_WAL_ARCHIVE_DIR` plus `JEETA_RECOVERY_STATUS_DIR`, the server writes
`wal-status.json` atomically only after PostgreSQL archiver success and segment
presence; `archived_at` is the PostgreSQL timestamp, `observed_at` the probe time.
Failures retain the old marker and degrade WAL health; disabled is unknown.
Both artifacts are bounded JSON with RFC3339 times, never credentials or URLs.


## M4 Task 8 — reproducible deployment and boot/shutdown

One package contains the production `jeeta`, matching `panel/`, reversible
`migrations/`, `scripts/`, `deploy/`, operation documents and `manifest.json`.
From a clean committed revision in `rust/`:

```sh
python3 -m unittest discover -s scripts -p 'test_package_release.py'
python3 scripts/package-release.py /absolute/new/jeeta-release
```

The packager runs `cargo build --release --locked -p jeeta` (with JSON artifact
metadata), `pnpm --dir panel install --frozen-lockfile` and `pnpm --dir panel build`
itself. It refuses a changed/dirty source revision, missing production artifact
evidence or `jt_outbound/test-loopback`; pre-existing binaries/panel files are
never accepted as build provenance. It also refuses untracked/ignored Rust or
panel source inputs (including Vite dotenv files), except the expected build/cache
directories; use a clean packaging checkout. Ambient `VITE_*` and Rust cfg flags
are excluded from the controlled build. Cargo uses the default `target/` directory.

Before builds and copying, it rejects symlinks in input roots, ancestors and trees,
including the binary, panel, migrations, scripts, deploy and operation documents.
After building, it validates the generated panel inventory: only `index.html` and
explicit browser asset types (JS/CSS, images, fonts, WASM) are allowed. Dotfiles,
`.env*`, PEM/key files, JSON/text/configuration files and source maps are refused,
including files copied from ignored `panel/public/` inputs. The Python regression
suite runs in CI's existing release job.

The manifest records the source SHA, binary SHA-256, a sorted `panel.sha256` and
its SHA-256, ordered migration versions/up-down SHA-384 checksums, highest schema
version and toolchain versions. Source files come only from the committed tree.
This is a repeatable packaging recipe; it does not promise identical bytes
across build hosts. CI's `release-artifact` job archives the package without
publishing/deploying. `rust-release-binary` tests that exact candidate, preserving executable
permissions by extracting its tar archive.

Build the package-scoped release candidate **before** running workspace tests:
workspace dev features enable test-only loopback paths in the debug binary.
`bin/jeeta/tests/m4_deployment.rs` drives real children against disposable
`JEETA_TEST_DATABASE_URL` databases. It requires `target/release/jeeta` and the built
`panel/dist`, or explicit `JEETA_RELEASE_BINARY` / `JEETA_RELEASE_PANEL_DIR` paths
for an extracted package. It covers all eight named Task 8 contracts, production
egress refusal and panel/API/MCP smoke checks. It does not recursively build Cargo.

After configuration validation, serve rejects test-loopback builds, connects,
rejects unsafe database roles, checks the existing schema and applies pending up
migrations under sqlx locking. Adapters/egress and optional operator bootstrap/reset
finish before HTTP binds and jobs start. Failures abort startup with redacted
runtime diagnostics. `mcp-stdio` never migrates or runs jobs; it requires a compatible
schema and authenticates its key at startup. Restart affected stdio clients after
key revocation or issuer demotion. `JEETA_JOBS_ENABLED=false` starts no scheduled
provider work; configured WAL health probing remains enabled.

SIGTERM/SIGINT stops scheduling and drains HTTP for at most 10 seconds, followed
by up to 30 seconds for remaining job runs. The supplied systemd unit allows 60
seconds. Use an existing absolute private FileStore at `/var/lib/jeeta/files` and
include it with the original master key in recovery sets. Metrics, operator reset
and recovery status/WAL variables are implemented; see the
[deployment runbook](../docs/operations/deployment.md) and
[backup/restore runbook](../docs/operations/backup-restore.md) for custody, units,
proxy limits, upgrade/rollback and the required monthly isolated restore drill.

## M4 — final automated acceptance boundary

The ratified boundary is **144 catalog rows, 125 MCP tools, 67 tables,
12 reversible migration pairs (0001–0012), and 21 scheduled jobs**. Relative to
M3's 134 rows/124 tools, M4 adds eleven named rows and removes
`platform.workspaces.set_status`; only `jeeta_billing_report_payment` is a new
MCP tool. Activation, operator administration and health remain panel-only.
`/healthz`, `/readyz` and `/metrics` are infrastructure, without catalog rows.
Payment evidence, operator confirmation, current-owner redemption, workspace
status, strategy approval, capability verification and agent contact remain
independent facts. There is no payment provider, credit or subscription system.

From `rust/`, with `JEETA_TEST_DATABASE_URL` pointing at a disposable test server:

```sh
# Exact M3 snapshot + ratified M4 names, actual HTTP bindings, MCP schemas/effects.
cargo test --locked --workspace --test m4_productisation --test twin_rule --test gate_rule
# Aggregate real-Pg HTTP/MCP lifecycle, existing M2/M3 recording-provider scenarios,
# retention, ordinary-role RLS, billing/onboarding/platform, T5 logs and T9 restores.
make smoke-productisation
# Individual M4 storage, migrations, race/authorization, and binary contracts.
cargo test --locked --workspace --test m4_billing_storage --test m4_billing_contracts --test billing_repos --test migrations --test billing --test platform --test onboarding --test ops --test m4_operator_reset --test m4_observability --test jobs --test rls --test m4_restore
# T8: first build the production candidate independently of workspace dev features.
cargo build --release --locked -p jeeta
pnpm --dir panel build
cargo test --locked --workspace --test m4_deployment
# T9/T10 real isolated logical/PITR drill and synthetic cutover rehearsal.
bash scripts/tests/backup-restore.sh
bash scripts/tests/v1-cutover.sh
```

`full_productisation_smoke` runs registration, pending strategy preparation,
evidence/report retry, operator handoff, current-owner panel activation, adapter
restart, team/key/capability operations and authenticated MCP with explicit
refusals. It exercises suspend/resume/revoke/re-confirm on the same payment and
single-use codes. It reuses `smoke_inbox` and `smoke_studio` unchanged scenario
bodies for M2/M3's recorded webhook/reply/publication/measurement sequence; those
scenarios use transactional fakes. The existing paid attribution smoke also runs
on Pg. The script runs T9's `m4_restore` actual-Pg contracts, rather than treating
a health marker as proof of restoration. The shell logical/PITR harness remains
a separate required final check. No CI scenario sends real provider/payment traffic.

The Pg job tests compare retained message, publication, attempt, piece, slot and
ledger row images before/after cleanup. Temporary raw bodies and probes test the
30-day cutoff at minus/exact/plus one microsecond, repeated cleanup, and active,
pending and suspended tenants. Production domain data is never seeded by these tests.

Final release-candidate verification (once after the fast checks are green):

```sh
set -o pipefail
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
RUSTDOCFLAGS="-D warnings" cargo doc --locked --workspace --no-deps
cargo test --locked -p jt_outbound --test production_build
cargo deny --locked check
pnpm --dir panel test
pnpm --dir panel typecheck
pnpm --dir panel build
bash scripts/tests/backup-restore.sh
bash scripts/tests/v1-cutover.sh
```

T8 evidence comes from the deployment/package contracts and package-scoped release
build (`51f91b12`, `87979a1b`, packaging hardening `8c697fd1`); T9 from the backup scripts and real verifier/drill
(`f9cdf206`, `fc3c17fd`, `56228ee0`, `ad729fad`); T10 from the synthetic cutover
rehearsal (`4cfc3feb`). These identify implementation provenance, not live approval.
The [Turkish owner acceptance checklist](../docs/operations/m4-acceptance.md)
records the remaining owner-only live payment/provider smoke, new provider-app
approval, deployment, actual recovery-set logical/PITR validation, secret custody,
and switch/rollback decisions. Unresolved provider approval or a failed restore
keeps M4 acceptance open. Automated verification does not tag, publish or deploy.


### Operator-only v1 lead import

The 2026-10-26 owner ruling permits **allowlisted leads only** from v1.
`jeeta import-v1-leads --workspace <uuid> --input /root/v1-leads.jsonl --dry-run`
rehearses every repository write (including the ledger) in rolled-back 100-lead
transactions, with cross-chunk duplicate and parent context held in memory.
Normalized emails over 254 characters and phones over 15 digits are skipped and
counted as invalid in both modes. Omit `--dry-run` to import or replace it with
`--rollback` to remove unchanged imported aggregates. Existing identities are
never stolen; touched records survive rollback. Use the protected serve database
and secret-key environment, an ordinary RLS role and an exactly matching schema.
This command runs no migrations, HTTP, jobs or providers. See the
[export, verification and rollback procedure](../docs/operations/v1-cutover.md#leads-only-owner-amendment-2026-10-26).


## Production projects (first slice)

`GET/POST /api/studio/projects` and the project detail, brief/output update, material attachment,
material request, derivative request and publication-link routes collect one production brief
inside its existing tenant workspace. The list returns `{projects,next_cursor}` with at most
100 records per page; pass `before=next_cursor` to continue. Reads require `studio.work`;
changes require `studio.manage`. Agents get nine MCP twins (`project_list`, `project_get`,
`project_create`, `project_update`, `project_materials`, `project_request`,
`project_request_update`, `project_publication`, `project_schedule`); requesting a derivative
remains a human owner/manager decision in the panel. The complete MCP registry has 231 tools,
55 in Studio, four for content areas and four for workspace modules. `work.pending`/`work.checkin`
expose production areas as described under "Üretim alanı ve içerik paketi".

Source attachments record their material revision. A changed source must be explicitly
reattached before generation or scheduling. Brief edits and source removal/refresh invalidate
dependent derivative history and revoke active production leases. Completed files remain visible
as history; they are not automatically eligible as the new project's result. Archiving locks the
project and cancels active derivative work, while already scheduled canonical publications continue.
Project mutations use optimistic revisions, audit entries, tenant transactions and the existing
Studio control lock; creation, material requests, derivative requests and scheduling use replay keys.

Draft outputs hold format, account and target time. Only
`POST /api/studio/projects/{project_id}/outputs/{output_id}/schedule` creates a real planned post
and links it atomically through the existing posting policy, strategy gate and slot pipeline.
Linked output identity cannot be edited or removed through the project. Scheduling never marks
content as published; the established preparation, approval and connector delivery flow still runs.
Material deliveries require real live material IDs. This slice does not invent generated files,
run autonomous creative rendering, or add a second publishing engine.

## İşletmenin kendi modülleri

Bir işletmenin ajanının o işletme için yazdığı kod (`docs/adr/0004-a-business-changes-itself-in-a-closed-box.md`).

- **Araçlar:** `jeeta_code_guide`, `_list`, `_read`, `_state`, `_propose`, `_run`, `_screen`, `_decide`,
  `_undo`. Rehber (`crates/adapters/jt_own_code/src/guide.md`) ajana kodun nasıl yazıldığını ve sınırları
  anlatır. Evet ve geri alma sahibinindir; ajan sahibinin sözünü `jeeta_panel_do` ile aktarır.
- **Kutu:** her çalışma için `jeeta own-box` süreci açılır (yalnız Linux, x86_64 ve aarch64). Sunucu açılırken
  kutunun gerçekten kapandığı denenir; kapanmıyorsa günlüğe `the businesses' own code does not run on this
  server` yazılır, işletme kodu çalışmaz ve Jeeta'nın kalanı etkilenmez.
- **Kayıtlar:** `JEETA_FILES_DIR/own-modules/<çalışma alanı>/`. `state.sqlite` sürümler, öneriler ve sıradaki
  işler; `data.sqlite` işletmenin kendi modüllerinin kayıtları; `from-<teklif>.sqlite` başka
  işletmeden alınan modülün kayıtları (ayrı kutuda çalışır, ötekileri göremez); `kept/` geri almanın döneceği kopyalar; `try-*` denemeler.
  Gece yedeği bu klasörü ötekilerle birlikte alır. Veritabanından ayrı oldukları için WAL ile bir ana
  dönülürse son yedekteki halleriyle gelirler.
