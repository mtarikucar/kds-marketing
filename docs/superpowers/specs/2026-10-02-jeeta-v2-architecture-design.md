# Jeeta v2 — mikroservis ve hexagonal mimari: tasarım

> **Yerine geçen belge:** Bu tasarım 2026-10-22'de sahibin kararıyla yerini
> `2026-10-22-jeeta-rust-yeniden-yazim-design.md` belgesine bırakmıştır (Rust, tek ikili, kanal
> bağlayıcıları içeride, yapay zekâ sağlayıcısı yok, iş yürütücüler Claude ve Codex). Burada tarihsel
> kayıt olarak durur.

Tarih: 2026-10-02
Durum: tasarım yazıldı; beş ayrı açıdan saldırı incelemesinden ve ardından bir kapanış denetiminden geçirildi, bulgular işlendi; **sahibin incelemesini bekliyor**. Dört temel karar sahibince verildi (§2); kalan teknik kararlar bu belgede gerekçesiyle kapatıldı (§4.2). Uygulama başlamadı; v1'de tek satır değişmedi.

İlgili belgeler:

- `docs/v2/contracts.md` — servisler arası kesin sözleşmeler (konu adları, olay/komut yükleri, tablolar, ortam değişkenleri, kanıtlanmış araç sürümleri).
- `docs/superpowers/plans/2026-10-02-jeeta-v2-*.md` — uygulama planları (İngilizce).
- `docs/reports/v2-reference/v1-maps/` — v1'in v2'ye taşınacak on bir alt sisteminin haritası (dosya:satır başvurularıyla, her biri ayrı bir şüpheci tarafından doğrulandı). **Bu klasör depoya işlenmez:** haritalar canlıdaki v1'in düzeltilmemiş zayıflıklarını da listeler ve depo herkese açıktır.
- `docs/reports/v2-reference/research/` — açık teknoloji sorularının araştırma notları (kaynak adresleriyle).

**Hangi belge neyin kaynağı:** bu belge *kararların* kaynağıdır; `contracts.md` *kesin biçimlerin* kaynağıdır. İkisi çelişirse bu belge geçerlidir ve `contracts.md` düzeltilir. Planlar sözleşme uydurmaz.

Adlandırma tuzağı: git etiketi `v2.351.0` bugünkü sistemin **sürüm numarasıdır**. Bu belgede bugünkü sisteme **v1**, yeni mimariye **v2** denir.

## 1. Sahibin istediği

> tamam öncelikle yapacağımız şey şu bu programı mikroservicelere böl ve bizim yapacağımız asıl öncelediğimiz şey şu bir mailleşme sürecieni uçtan uça her saniye kontrol etmek bunun için ayrı bir ve bir telefonu bu sisteme bağlayıp 7/24 ayakta duran portlarını kontrol eden bir sistem çevirebiliriz. eski kodları silme şimdilik yaptığığımız şeyler şunlar olsun.
> bunu 7/24 takip edip her zaman açık olması lazım yani portları falan da takip ettiği için sunucuda ve telefona doğrudan erişimi olduğu için bunları kontrol edebilriz
> - uçtan uca mail konuşması yapabilme
> - instagram dm kontrolü
> - whatsapp kontrolü
>
> şimdilik önceliklerimiz bunlar sistem mimarisini hexagonal şekilde kurgulayabilrisin bir mail service imiz olsun bir mobile phone use service imiz olsun auth servicemiimz ayrı olsun gibi tüm servileri mimariyi kurgula buna v2 diyebilrisin sistemde şimdlik sadece bunları desteklese yeterli

Buradaki "kontrol" iki anlamı da taşır: **denetlemek** (çalışıyor mu, her saniye) ve **yönetmek** (konuşmayı yürütmek). Tasarım ikisini de karşılar.

## 2. Sahibin verdiği kararlar (2026-10-02)

| # | Soru | Karar |
|---|---|---|
| 1 | Telefonun rolü | **İkisi de.** (a) Telefon kanalın kendisidir: işletmenin WhatsApp ve Instagram hesapları bu telefonda açıktır; v2 müşteri mesajını uygulamadan okur, uygulamadan yanıtlar. Meta API'si ve uygulama onayı yoktur. (b) Aynı düzenek döngüyü doğrular: ikinci bir "prob" hesabı test mesajı atar, v2 yanıtın gerçekten ulaştığını 7/24 kanıtlar. |
| 2 | Kurulum yeri | **Tek fiziksel makine.** Bütün v2 servisleri ve USB ile bağlı telefon aynı, sürekli açık Linux makinededir. |
| 3 | Konuşmayı kim yürütür | **Sunucudaki AI ajan** kendiliğinden yanıtlar; insan istediği an devralır. v1'in konuşma AI mantığı taşınır. |
| 4 | v1 ile ilişki | **Tamamen ayrı.** Kendi veritabanları, kendi kullanıcıları. v1 dokunulmadan çalışmaya devam eder; veri taşıma ayrı ve sonraki bir iştir. |

## 3. Hedef, kapsam, başarı ölçütleri

**Hedef.** Üç kanalda (e-posta, Instagram DM, WhatsApp) müşteriyle konuşmayı baştan sona yürüten; her halkasının durumunu saniyede bir bilen; döngünün gerçekten çalıştığını sentetik problarla sürekli kanıtlayan; bozulunca saniyeler içinde gören ve insanı uyaran; 7/24 açık kalan bir sistem.

**Kapsam içi.** Uçtan uca e-posta konuşması; telefondan Instagram DM; telefondan WhatsApp; AI otomatik yanıt + insan devralması; ayrı auth servisi; saniyelik gözetim (portlar, bağlantılar, cihaz); uçtan uca sentetik problar; izlemek ve müdahale etmek için küçük bir operatör konsolu.

**Kapsam dışı (şimdilik).** v1'in geri kalan her şeyi: satış hattı/CRM, kampanyalar, reklam, sosyal yayın, çağrı merkezi, faturalama, siteler, kurslar, MCP bağlayıcısı. Bunlar tasarlanmaz; yalnız temiz genişleme noktaları bırakılır (§16).

**Öncelik sırası (sahibin).** 1) e-posta konuşması + saniyelik gözetim (cihaz dahil), 2) Instagram DM, 3) WhatsApp.

**Başarı ölçütleri** (her biri bir kilometre taşının kabul testidir, §14):

| # | Ölçüt |
|---|---|
| B1 | Müşteri iş posta kutusuna yazdığında v2, AI yanıtını **aynı zincire** gönderir (`In-Reply-To` ve `References` doğru). Operatör tek tıkla devralır; devraldıktan sonra AI o konuşmaya yazmaz: üretilmekte olan, kanal kuyruğunda bekleyen ya da yeniden denenecek olan AI yanıtı da gitmez (gönderim çiti, §7.3). |
| B2 | Arıza, aşağıdaki sürelerde kırmızıya döner; denetimin derecesi `P1` ise alarm kırmızıdan sonra ≤ 60 sn'de gider (dereceler §9.4). Süreler arızanın enjekte edildiği andan ölçülür. |
| B3 | E-posta probu, posta kutusunun sağlayıcısına göre 20 ya da 60 dakikada bir tam turu kanıtlar (§9.1); son başarılı turun yaşı ve her hop'un süresi görünür. |
| B4 | Instagram DM ve WhatsApp'ta gelen mesaj ortanca ≤ 5 sn'de algılanır; yanıt telefondaki uygulamadan gider; gönderim ekran kanıtıyla kayıtlıdır; **aynı mesaj iki kez gönderilmez, yanlış kişiye gönderilmez**. |
| B5 | Yanıt verilmeyen her mesajın kayıtlı bir nedeni vardır: 5 dakikadan eski her gelen tur ya yanıtlanmıştır, ya bir `noReplyReason` taşır, ya da kayıtlı bir bekleme nedeni (`pendingReason`) taşır. Bekleme, kanalın en uzun yanıt gecikmesiyle sınırlıdır (e-posta 4 saat, WhatsApp ve Instagram 1 saat); dolunca tur insana devredilir (§7.3). |
| B6 | Makine, elektrik ya da internet giderse dışarıdaki nabız servisi 2 dakika içinde alarm verir. |
| B7 | 72 saatlik kesintisiz çalışma testi elle müdahalesiz geçer. |
| B8 | v1'de tek dosya değişmez; v1'in CI'ı ve dağıtımı etkilenmez. |

B2 süreleri:

| Arıza sınıfı | Monitörde kırmızı | Konsolda görünür |
|---|---|---|
| Servis süreci öldü (kalp atışı), yerel TCP portu kapandı | ≤ 6 sn | ≤ 8 sn |
| Telefon USB'den / adb'den düştü | ≤ 3 sn | ≤ 6 sn |
| IMAP bağlantısı koptu (yarı açık dahil) | ≤ 45 sn | ≤ 48 sn |
| SMTP sunucusuna ulaşılamıyor | ≤ 2,5 dk | |
| Uygulama oturumu kapandı | bildirimden görülürse saniyeler; aksi hâlde Instagram'da ≤ 35 dk (bir sonraki akış, prob ya da 30 dakikalık etkin denetim); WhatsApp'ta ≤ 65 dk (yalnız probla: oturum kapanma ekranını kaydetmek hesabı oturumdan düşürmeyi gerektirir ve yapılmaz) | |
| Uçtan uca döngü bozuldu | art arda 2 başarısız prob turu | |

## 4. Yaklaşımlar ve seçim

### 4.1 Değerlendirilen üç yaklaşım

| | A. Yalın modüler | **B. Olay omurgalı mikroservis (seçilen)** | C. v1'i yerinde bölmek |
|---|---|---|---|
| Biçim | 3–4 süreç (auth, mail, phone, "çekirdek" = konuşma + AI + izleme), Postgres kuyruğu, HTTP | 7 servis, NATS JetStream, servis başına veritabanı, outbox + tekilleştiren tüketici | v1 modüllerini çıkarıp aynı veritabanı üzerinde servisleştirmek |
| Artısı | En az hareketli parça | Her servis tek iş yapar, tek başına çöker ve kalkar; teslim durumu tüketici başına izlenir; saniyelik kalp atışı ve gecikme ölçümü omurganın doğal parçası | Veri taşıma yok |
| Eksisi | "Çekirdek" küçük bir monolit olur: bir LLM gecikmesi ya da hata gözetmeni de düşürür. **Gözetmen gözettiğiyle aynı süreçte olamaz.** Servisler arası teslimi elle yazmak gerekir | Daha çok parça; NATS yeni bir bileşen; servisler arası işlem yok, tutarlılık uzlaştırıcılarla sağlanır | Sahibin 4. kararına aykırı; 197 modelli ortak şema servis sınırını deler; hexagonal sınır kurulamaz; canlı v1'i riske atar |
| Hüküm | Reddedildi | **Seçildi** — A'nın yalınlığı korunarak: tek makine, tek Postgres örneği, Redis yok, Kubernetes yok, ayrı metrik yığını yok | Reddedildi |

B'nin seçilme nedeni sahibin iki açık isteğidir: "mikroservislere böl" ve "her saniye denetle". İkincisi, gözetmenin bağımsız bir süreç olmasını ve her hop'un dışarıdan ölçülebilir olmasını gerektirir.

### 4.2 Kapatılan teknik kararlar

Sürümler `docs/v2/contracts.md` "Toolchain" bölümünde, gerçekten çalıştırılarak kanıtlanmış hâlleriyle yazılıdır; aşağıdakiler karardır, oradakiler kesin sayıdır.

| # | Konu | Karar | Gerekçe (kısa) |
|---|---|---|---|
| T1 | Dil ve çatı | TypeScript `strict`, Node 24, NestJS 11 yalnız kenarda (bağlama + adaptör), Jest. Bütün sürümler **tam sabit** | v1 ile aynı dil → kanıtlanmış kod kopyalanabilir. npm'de `latest` bugün TypeScript 7'yi (lint ve test araçları reddediyor), NestJS 12'yi (ESM) ve bir Prisma 8 aday sürümünü gösteriyor; sabitlenmemiş kurulum yığını kırar. |
| T2 | Depo düzeni | Aynı depoda `v2/`, kendi kilit dosyasıyla pnpm workspaces (sürüm kataloğu katı kipte) | v1'in npm kilit dosyalarına dokunulmaz. pnpm'in katı düzeni bildirilmemiş içe aktarmayı engeller; `pnpm deploy` servis başına küçük imaj üretir. |
| T3 | Servisler arası iletişim | NATS JetStream | Tek küçük ikili; kalıcı akış + istek–yanıt + anahtar–değer aynı yerde; tüketici başına teslim durumu ve gecikme hazır; 1 Hz kalp atışı için doğal. |
| T4 | Veritabanı | Tek PostgreSQL 16 örneği, servis başına veritabanı + rol; Prisma 7 (tam sabit) | Güçlü yalıtım, tek makinede ucuz. v1'in Prisma 6'sının güvenlik desteği 2026-11-19'da bitiyor. Yedek sıra: Prisma 7 CommonJS istemcisi → olmazsa yalnız kalıcılık adaptöründe ESM → o da olmazsa 6.19.3, tarihli bir yükseltme göreviyle. |
| T5 | Oturum | EdDSA JWT (10 dk) + opak dönen yenileme jetonu, ikisi de `httpOnly` çerezde; açık anahtarlar NATS KV'de | Gateway jetonu auth'a sormadan doğrular; auth çökse de sistem çalışır; tarayıcı JavaScript'i jeton görmez. |
| T6 | Servis kimliği | Servis başına NATS anahtarı (nkey) + konu izinleri; operatör kimliğini yalnız gateway öne sürer | Tek ortak sır yok. Bir komutu kimin yayınlayabildiğini NATS sunucusu zorlar. |
| T7 | Telefonda arayüz sürme | Appium 3 + UiAutomator2 + WebdriverIO; yedek ham adb + ADBKeyboard | Node'dan tam Unicode yazabilen, bakımı süren tek seçenek. |
| T8 | Gelen mesaj algılama (telefon) | Saniyede bir bildirim dökümü (yetkili kaynak) + ekrandan uzlaştırma + gözlem defteri | Telefona bir şey kurmadan; arayüze en az dokunuşla; okundu bilgisi göndermeden. |
| T9 | Prob hesapları | WhatsApp Business + WhatsApp (iki numara); Instagram + Instagram Lite | İki ayrı uygulama → hesap değiştirme yok. |
| T10 | Posta kutusu türü | Açılışta parola ile SMTP + IMAP | v1'in gerçek sunucuda kanıtladığı tek çift yönlü yol. |
| T11 | Süreç denetimi | Altyapı ve durumsuz servisler Docker Compose'da; **telefon yığını (adb sunucusu, Appium, phone servisi) ana makinede systemd birimi**; monitör Docker soketine ve telefona erişmez | USB cihazı konteynere sokulmaz: yeniden numaralanan USB düğümünü Docker izlemez, farklı sürümlü bir adb istemcisi sunucuyu öldürür. |
| T12 | Ölçüm yığını | Durumun sahibi monitör servisidir; her servis `/metrics` sunar; Prometheus/Grafana açılışta yok | Tek operatör için bir yığın daha işletmek gereksiz. |
| T13 | Alarm | Telegram botu → ntfy → bağımsız sağlayıcıdan e-posta; dışarıda ölü adam anahtarı (healthchecks.io) | İzlenen kanaldan bağımsız. |
| T14 | CI ve sürüm | Ayrı iş akışı dosyası; etiketler `v` ile başlamaz (`jeeta2-<sürüm>`); imajlar imzalı, özetle (digest) sabit | v1'in `v*.*.*` dağıtım tetikleyicisine çarpmamak ve herkese açık depodan gelen imajı doğrulamak için. |
| T15 | Model | Anthropic API; model kimliği yapılandırmadan; açılışta tek araç (insana devir) | Koda gömülü model emekli olabilir. |
| T16 | Konsol | Ayrı paket, v1 tasarım sistemi kopyası, yalnız Türkçe | 37 bileşen değişmeden kopyalanır. |
| T17 | Uzaktan erişim | Cloudflare Tunnel + Cloudflare Access; yönetim için ayrı VPN (Tailscale) | Makineye gelen port açılmaz; konsolun önünde ikinci bir kimlik kapısı olur. |
| T18 | Sırlar | Yalnız makinede, dosya olarak; depoya **şifreli bile konmaz**; servis başına ayrı sır kutusu anahtarı | Depo herkese açık. Sır paketi, özel anahtarı sahibin elinde (makine dışında) duran bir alıcıya şifrelenip yedekle birlikte dışarıda saklanır. |
| T19 | Yedek | Saatlik, **küme düzeyinde tutarlı** yedek (`pg_basebackup`, WAL dahil) + günlük mantıksal döküm; şifreli dış kopya (restic); aylık otomatik geri yükleme tatbikatı | Altı veritabanı aynı ana ait olmalıdır: ayrı ayrı alınan dökümler arasındaki fark, geri yüklemede kaybolan mesaj demektir. Veri küçük; bir saatlik kayıp kabul edilebilir. |
| T20 | E-postada dış yanıt | Açılışta **yok**: işletme sahibinin kendi posta istemcisinden yazdığı yanıt görülmez; e-postada devralma konsoldan yapılır | Gönderilenler klasörünü izlemek alma döngüsünü karmaşıklaştırır; v1 de bu yüzden duraklatmıyordu. Sonraki faz (§16). |

## 5. Mimari genel bakış

### 5.1 Servis haritası

```mermaid
flowchart LR
  subgraph DIS[Dış dünya]
    CUST[Müşteri]
    OP[Operatör tarayıcısı]
    PROV[(SMTP / IMAP sağlayıcı)]
    LLM[(Anthropic API)]
    ALR[(Telegram · ntfy · nabız servisi)]
  end
  subgraph BOX[Tek fiziksel makine]
    subgraph DC[Docker Compose ağı]
      GW[gateway + console]
      AUTH[auth]
      MAIL[mail]
      CONV[conversation]
      AGENT[agent]
      MON[monitor]
      BUS{{NATS JetStream}}
      PG[(PostgreSQL 16 · servis başına veritabanı)]
    end
    subgraph HOST[Ana makine · systemd]
      PHONE[phone]
      ADB[adb sunucusu · Appium]
    end
    TEL[[Android telefon · USB]]
  end
  OP -->|HTTPS, tünel| GW
  GW <--> BUS
  AUTH <--> BUS
  MAIL <--> BUS
  CONV <--> BUS
  AGENT <--> BUS
  PHONE <--> BUS
  MON <--> BUS
  MAIL <--> PROV
  AGENT --> LLM
  PHONE --> ADB --> TEL
  MON --> ALR
  MON -.->|prob: kendi SMTP/IMAP istemcisi| PROV
  CUST <--> PROV
  CUST <--> TEL
```

| Servis | Tek cümleyle işi | Veritabanı | Dışarıyla konuştuğu |
|---|---|---|---|
| `auth` | Operatörün kimliği, oturum, jeton | `v2_auth` | — |
| `mail` | E-posta kanalı: al, sınıflandır, gönder | `v2_mail` | SMTP/IMAP sağlayıcı |
| `conversation` | Kişi, konuşma, tur; politika; devralma; yönlendirme | `v2_conversation` | — |
| `agent` | Yanıt verilecek mi, ne yazılacak | `v2_agent` | Anthropic API |
| `phone` | Telefonun sahibi; WhatsApp ve Instagram kanalı | `v2_phone` | adb → telefon |
| `monitor` | Saniyelik gözetim, problar, olaylar, alarm | `v2_monitor` | alarm kanalları, prob posta kutusu |
| `gateway` | Tek dış kapı; konsolu sunar | — | operatör tarayıcısı |

Sahibin adını koyduğu üç servis (mail, mobile phone use, auth) aynen vardır. Diğer dördü şu nedenle ayrıdır: **konuşma kaydı** kanaldan bağımsız tek doğrudur ve iki kanal servisine de ait olamaz; **AI** dış bir API'ye bağlıdır, yavaşlar ve çöker, konuşma kaydını beraberinde düşürmemelidir; **gözetmen** gözettiklerinden bağımsız olmalıdır; **gateway** içeriyi dışarıdan ayıran tek kapıdır.

### 5.2 Depo yerleşimi

```
v2/
  package.json  pnpm-workspace.yaml  pnpm-lock.yaml  tsconfig.base.json
  libs/      kernel  contracts  bus  bus-nats  persistence  persistence-pg  platform  crypto  auth-client  test-kit
  services/  auth  mail  conversation  agent  phone  monitor  gateway
  console/                                # operatör konsolu (React + Vite)
  deploy/                                 # compose dosyaları, env şablonları, systemd birimleri, udev/polkit kuralları, betikler, `jeeta` komut satırı aracı
  tools/arch/                             # mimari uygunluk testleri
  docs/                                   # runbook'lar
docs/v2/                                  # contracts.md
```

v1 dizinleri (`backend/`, `frontend/`, `desktop/`, `.github/workflows/{ci,deploy,cutover,release-desktop}.yml`, `docker-compose*.yml`) **değişmez**.

### 5.3 Ağ modeli ve TCP portları

İki ayrı ağ bölgesi vardır ve aralarındaki tek köprü NATS ile Postgres'in ana makineye yayınlanan döngü portlarıdır.

- **Compose ağı.** Konteynerler tek bir kullanıcı tanımlı köprü ağındadır; birbirlerine servis adıyla ulaşır (`nats:4222`, `postgres:5432`, `auth:4110`…). Süreçler konteyner içinde `0.0.0.0`'a bağlanır; portlar ana makineye **yalnız** `127.0.0.1:<port>` olarak yayınlanır. Monitör eşlerini servis adıyla yoklar.
- **Ana makine.** adb sunucusu, Appium ve `phone` servisi ana makinenin döngü adresine bağlanır. Konteynerler ana makinenin döngü adresine **ulaşamaz** ve bu bilinçlidir: adb ve Appium kimlik doğrulaması olmayan soketlerdir; onlara ulaşan telefonu tümüyle sürer. `phone` servisi NATS'a ve Postgres'e `127.0.0.1`'e yayınlanan portlardan bağlanır.
- **Sonuç.** Monitör 5037, 4723 ve 4130'u kendisi yoklayamaz; bu portların durumu `phone` servisinin kalp atışından gelir. `phone` servisi ölüyse adb ve Appium'un durumu **gözlenemez**; pano bunu "telefon servisi düştü — adb/Appium durumu bilinmiyor" diye gösterir.

| Port | Sahibi | Ne | Kim izler |
|---|---|---|---|
| 4100 | gateway | HTTP (konsol + API + SSE); tünelin hedefi | monitör (TCP + `/health`) |
| 4110 / 4120 / 4140 / 4150 / 4160 | auth / mail / conversation / agent / monitor | yalnız `/health/*` ve `/metrics` (monitörde ayrıca salt-okunur anlık görüntü, §7.6) | monitör (TCP + `/health`) |
| 4222 · 8222 | NATS | istemci · izleme ucu | monitör |
| 5440 (ana makinede) → 5432 (ağda) | PostgreSQL | v1'in 5432 ve 5434'ü ile çakışmaz | monitör |
| 4130 | phone (ana makine) | `/health/*`, `/metrics` | `phone` kalp atışı |
| 4723 | Appium (ana makine) | WebDriver | `phone` bildirir |
| 5037 | adb sunucusu (ana makine) | | `phone` bildirir |

Bu tablo sözleşme paketinde veri olarak tutulur; monitörün port denetimleri ondan üretilir. Dış TCP uçları (iş ve prob posta kutularının SMTP/IMAP portları) K2 katmanındadır (§9.1).

---

## 6. Her serviste geçerli ortak kurallar

### 6.1 Hexagonal yerleşim

Her servis aynı dizin düzenini kullanır. Bağımlılık yalnızca içe doğrudur: `adapters → application → domain`.

```
v2/services/<servis>/
  src/
    domain/                 # varlıklar, değer nesneleri, saf politikalar, alan hataları
    application/
      ports/                # çıkış portları (arayüz) + giriş portu tipleri
      use-cases/            # her kullanım senaryosu tek dosya
    adapters/
      inbound/              # bus işleyicileri (komut/sorgu/olay), HTTP (sağlık), zamanlayıcı
      outbound/             # Postgres depoları, SMTP/IMAP, adb, Anthropic, bus yayıncısı
    composition/            # env şeması, NestJS modül bağlama, main.ts (NestJS YALNIZ burada ve adapters'ta)
  prisma/                   # schema.prisma + migrations/<damga>_<ad>/{migration.sql,down.sql}
  test/                     # sözleşme ve bileşen testleri (birim testler dosyanın yanında)
```

Kurallar (her biri otomatik denetlenir, §13.2):

- `domain/` ve `application/` yalnız şunları içe aktarabilir: kendi içi, `@jeeta/kernel`, `@jeeta/contracts` ve **yalnız port içeren** paketler (`@jeeta/bus`, `@jeeta/persistence`). NestJS, Prisma, NATS istemcisi, nodemailer, imapflow, WebdriverIO, `child_process`, `process.env`, `Date.now()`, `new Date()`, `setTimeout` yasaktır. Zaman `Clock`, kimlik `IdGenerator`, bekleme `Sleeper` portundan gelir.
- Port, `application/ports/` içinde bir TypeScript arayüzüdür; adaptör onu uygular; bağlama yalnız `composition/` içinde yapılır.
- Bir servis başka bir servisin kodunu içe aktarmaz. Ortak olan her şey `v2/libs/*` altındadır. Hiçbir v2 dosyası `backend/`, `frontend/`, `desktop/` içinden içe aktarma yapmaz; v1'den alınan kod **kopyalanır**.
- `process.env` yalnız `composition/config.ts` içinde okunur; orada zod şemasıyla bir kez doğrulanır.
- TypeScript `strict`; test dosyaları da tip denetiminden geçer (v1'de geçmiyordu).

### 6.2 Ortak kütüphaneler (`v2/libs/*`)

Port ile adaptör ayrı paketlerdedir; böylece bir kullanım senaryosu `MessageBus` portunu içe aktarırken NATS istemcisini beraberinde çekmez ve mimari kuralın muafiyet listesi boş başlayabilir.

| Paket | İçerik | Kaynağı |
|---|---|---|
| `@jeeta/kernel` | `Result`, `DomainError`, `Clock` (`wallNow()` ve `monotonicMs()`), `IdGenerator`, `Sleeper` portları ve sahte uygulamaları; `Clock`/`Sleeper` alan `retry` ve `withTimeout`; telefon/e-posta normalleştirme | çoğu v1'den kopya (`backend/src/common/retry.util.ts`, `util/with-timeout.ts`, `marketing/utils/lead-normalize.ts`, `common/util/email-address.ts`) |
| `@jeeta/contracts` | zod 4 şemaları: zarf, her olay/komut/sorgu yükü, kalp atışı, hata kodları, konu adları, port tablosu, denetim bağımlılık grafiği, konu başına izinli yayıncı tablosu (NATS izinleri ondan üretilir), komut başına step-up bayrağı, kanal sözleşmesi tipleri | yeni; v1 `core-contracts` deseninin "tek paket, iki taraf da içe aktarır" hâli |
| `@jeeta/bus` | **yalnız port:** `MessageBus` arayüzü + bellek içi sahte | yeni |
| `@jeeta/bus-nats` | NATS adaptörü, outbox aktarıcısı, tüketici çalıştırıcısı (hata sınıflaması, ölü mektup), kalp atışı yayıncısı | yeni |
| `@jeeta/persistence` | **yalnız port:** `OutboxStore`, `ConsumedEvents`, `ProcessedCommands`, `JobQueue`, `ExclusiveLock` + bellek içi sahteler | yeni |
| `@jeeta/persistence-pg` | bu portların Postgres uygulamaları, migrasyon çalıştırıcı (down dahil) | v1'den kopya + düzeltme (`backend/src/modules/outbox/*`, `marketing/scheduling/scheduled-job*.ts`, `common/scheduling/advisory-lock.ts`) |
| `@jeeta/platform` | servis önyükleme (yalnız `composition/`'dan kullanılır): env yükleyici, JSON günlükleyici + korelasyon, sağlık kayıt defteri, örnekleyici/değerlendirici çatısı, metrik kaydı, düzgün kapanış, süreç bekçisi | günlükleyici/metrik/sağlık v1'den kopya (`common/logging/*`, `modules/metrics/*`, `modules/health/*`) |
| `@jeeta/crypto` | AES-256-GCM sır kutusu (anahtar dışarıdan verilir, anahtar kimliği + ek veri), HMAC, sabit zamanlı karşılaştırma | v1'den kopya (`common/crypto/secret-box.helper.ts`), anahtar enjeksiyonu eklenir |
| `@jeeta/auth-client` | JWT doğrulayıcı (jose, EdDSA), JWKS kaynağı portu | yeni |
| `@jeeta/test-kit` | docker yardımcıları, süit başına yalıtılmış Postgres (şema ya da veritabanı; araç zinciri kanıtına göre), GreenMail düzeneği, sahte saat, betikli LLM, betikli cihaz sürücüsü, mimari test araçları, kanal geçidi sözleşme testi | v1 test düzeneğinden kopya (`backend/test/e2e/email-live-loop.realdb.e2e-spec.ts`, `*.arch.spec.ts`) |

### 6.3 Servisler arası iletişim

Servisler birbirine **NATS üzerinden** ulaşır. Dışarıya açık tek HTTP ucu gateway'dir; diğer servislerin HTTP'si yalnız `/health/live`, `/health/ready`, `/metrics` sunar. Tek belgelenmiş istisna: gateway, bus bağlantısı koptuğunda monitörün salt-okunur anlık görüntüsünü HTTP ile okur (§7.6) — aksi hâlde NATS düştüğünde pano bunu söyleyemezdi.

| Biçim | Taşıma | Konu adı | Garanti |
|---|---|---|---|
| Komut / sorgu | NATS istek–yanıt, servis başına kuyruk grubu | `v2.<servis>.cmd.<ad>` / `v2.<servis>.q.<ad>` | çağıran aynı anahtarla yeniden dener; işleyen idempotenttir |
| Olay | JetStream, servis başına akış `V2_<SERVIS>`, tüketici başına kalıcı çekme tüketicisi | `v2.<servis>.evt.<ad>.v1` | en az bir kez; tüketici olay kimliğiyle tekilleştirir |
| Kalp atışı, hop işareti, canlı tık | çekirdek NATS (kalıcı değil) | `v2.sys.hb.<servis>`, `v2.sys.hop.<servis>`, `v2.monitor.live` | kayıp olabilir; yaşı ölçülür |

**Komutlar.**

- Her komut bir `idempotencyKey` taşır. İşleyici `(komut, anahtar) → yanıt` çiftini, işin etkisiyle **aynı işlemde** `processed_commands` tablosuna yazar; aynı anahtarla ikinci istek saklanan yanıtı döner.
- İstek zaman aşımı "çalışmadı" demek değildir, "bilinmiyor" demektir. Çağıran **yalnız aynı anahtarla** ve geri çekilmeyle, belirtilen bütçe dolana kadar yeniden dener; bütçe dolunca işi uzlaştırıcıya bırakır.
- Uzun süren gönderimler iki adımlıdır: `…cmd.send` isteği kalıcı olarak kaydedip güncel durumu döner; nihai sonuç `…evt.send-settled.v1` olayıyla gelir.
- **Gönderim komutlarında iki ayrı anahtar vardır.** İşin kimliği `turnId`'dir: kanalın defter satırı ya da niyeti onunla tektir ve her deneme aynı satırı kullanır. Komutun `idempotencyKey`'i ise `<turnId>:<attemptNo>`'dur: aynı denemenin yinelenen isteği saklanan yanıtı alır, yeni deneme (`attemptNo + 1`) gerçekten çalışır. (Anahtar yalnız `turnId` olsaydı, yeniden deneme `processed_commands`'tan eski `FAILED` yanıtını alır ve hiç çalışmazdı.)

**Olaylar.**

- **Outbox.** Bir servis olayı, onu doğuran veritabanı yazısıyla aynı işlemde kendi `outbox` tablosuna yazar; aktarıcı JetStream'e `Nats-Msg-Id = olay kimliği` ile yayınlar. Gönderilmiş satır 24 saat saklanır (yeniden yayın için).
- **Tüketici.** Çekme (pull) tüketicisidir. Servisin kendi veritabanı erişilemezken **çekmeyi durdurur**; altyapı arızasında teslim hakkı harcanmaz. Hatalar sınıflanır: *geçici* (veritabanı, bus, zaman aşımı) → geri çekilme listesiyle `nak` (1 sn, 5 sn, 30 sn, 2 dk, 10 dk; `maxDeliver` 20); *kalıcı* (şema doğrulaması, belirlenimci alan hatası) ve teslim hakkı tükenen mesaj → çalıştırıcı `V2_DLQ` akışına (`v2.sys.dlq.<tüketenServis>`) **yalnız üst veri** yazar (`{akış, sıra, konu, tüketici, hata kodu}`; gövde yazılmaz), sonra `term()`.
- **Inbox.** Tüketici, işiyle aynı işlemde `consumed_events(consumer, event_id)` satırı yazar; ikinci teslim sessizce atlanır.
- **Ölü mektup görünür ve yeniden sürülebilir.** JetStream'in yerleşik ölü mektup kuyruğu yoktur. Ölü mektup kaydını, mesajı elinde tutan **tüketen servisin çalıştırıcısı** yazar; süreç her teslimde çöküyorsa (kayıt yazılamadan) JetStream'in `MAX_DELIVERIES` bildirimi akışı, tüketiciyi ve sıra numarasını taşır (hata kodu olarak `MAX_DELIVER` yazılır). Monitör `v2.sys.dlq.>` konusunu ve bu bildirimleri dinler — gövde okumaz, müşteri metni tutmaz — ve alarm üretir: gelen mesaj, yabancı yankı ya da gönderim sonucu olayında `P1`, diğerlerinde `P2`. **Yeniden sürme yeniden yayın değildir:** `v2.monitor.cmd.dlq-redrive` → monitör tüketen servise `v2.<servis>.cmd.dlq-redrive {akış, sıra}` gönderir → o servis mesajı kaynak akıştan sıra numarasıyla okur (72 saat içinde; sonrası `EXPIRED`) ve aynı işleyiciden yeniden geçirir. Kimse başkasının olay konusuna yayınlamaz.
- **Akış ayarı.** Dosya depolama, `sync_interval: always` (tek düğümde varsayılan 2 dakikalık eşitleme, elektrik kesintisinde onaylanmış olayları kaybettirir), `max_age` 72 saat, yineleme penceresi 2 dakika, eskiyi at. Akışlar **geçicidir**: durum veritabanlarındadır, akış yalnız taşır. Müşteri metni taşıyan olaylar bu yüzden 72 saatten uzun yaşamaz.
- **Kaynak defteri uzlaştırıcıları.** Olay kaybı (akış diski, ölü mektup) sessiz kalmasın diye her kanal servisi kendi defterinden bakar: konuşma servisine iletildiği hâlde 2 dakika içinde `turn-ingested` onayı gelmeyen gelen öğe, aynı olay kimliğiyle yeniden yayınlanır (zarf kimliği aynı kalır; `Nats-Msg-Id`'ye `:r<n>` eklenir, yoksa yineleme penceresi yeniden yayını yutabilir). Aynı öğe en çok 5 kez yeniden yayınlanır (2 dk, 10 dk, 30 dk, 1 sa, 2 sa sonra); sonra `FORWARD_FAILED` kapanır ve tek bir `P1` açılır — zehirli bir öğe sonsuz ölü mektup üretmez. Ajan da yalnız aldığı olaylara güvenmez; açılışta ve 60 saniyede bir `v2.conversation.q.unanswered` sorgusuyla yanıtsız turları çeker.
- **Model çağrısı olay döngüsünde yapılmaz.** Olay tüketicisi yalnız iş kuyruğuna satır ekler; uzun iş işçi tarafından yürütülür.
- **Zarf** her mesajda — olayda, komutta, sorguda — aynıdır: `id` (UUIDv7), `type`, `version`, `occurredAt`, `tenantId`, `correlationId`, `causationId`, `actor {kind: operator|service|system|probe, id, stepUpAt?}`, `data`.
- **Hop işaretleri.** Her servis bir turu işlediğinde `v2.sys.hop.<servis>` konusuna yalnız üst veriyi yayınlar (`correlationId`, hop adı, zaman). Monitör hop sürelerini buradan ölçer; müşteri metni taşıyan olaylara abone olmaz.
- **Sözleşme tek yerde.** Şemalar `@jeeta/contracts` içindedir; yayıncı yayınlamadan, tüketici işlemeden önce zod ile doğrular. Alan eklemek geriye uyumludur; alan silmek ya da anlam değiştirmek yeni sürüm (`.v2`) demektir.

**Kimlik ve izinler (değişmezler; izin tablosu sözleşme paketinden üretilir).**

- Her servis NATS'a kendi anahtarıyla bağlanır; yalnız kendi `_INBOX.<servis>.>` önekini dinler; sistem konularında yalnız kendi `v2.sys.hb.<servis>`, `v2.sys.hop.<servis>` ve `v2.sys.dlq.<servis>` konusuna yayınlar. `v2.monitor.live`'a yalnız `monitor` yayınlar.
- Akışları, tüketicileri ve KV kovalarını yalnız kurulum kullanıcısı yaratır; servisler bu kullanıcıyı taşımaz. Hiçbir servise `$JS.API.>` verilmez; her biri yalnız kendi tüketicilerini çekip onaylayabilir, kendi akış konularına yayınlayabilir ve tükettiği akıştan sıra numarasıyla tek mesaj okuyabilir (yeniden sürme için). Monitör bu hakkı almaz: tükettiği akışlar müşteri metni de taşır.
- Açık anahtar kovasına (`v2-auth-jwks`) yalnız `auth` yazar ve yalnız `gateway` okur (operatör jetonunu doğrulayan tek servis odur). Denetim kovasına (`v2-control`) anahtar başına yetkiyle yazılır: `conversation` (`sendsHalted`, `aiMode`), `auth` (`metaRiskAccepted`), `breakglass` (yalnız `sendsHalted`); herkes okur.
- **Komut ve sorgu konuları yayıncıya göre ayrılır.** Her konunun izinli yayıncıları sözleşme paketinde veridir; NATS izinleri bu tablodan üretilir ve tabloda olmayan yayınlayamaz. Bir servis ele geçirilse bile başkasının komutunu yayınlayamaz. Belirleyici satırlar:

  | Konu | Yayınlayabilen |
  |---|---|
  | `v2.conversation.cmd.propose-reply`, `v2.conversation.cmd.mark-waiting`, `v2.conversation.q.unanswered` | yalnız `agent` |
  | `v2.conversation.cmd.merge-contact` | yalnız `phone` |
  | `v2.conversation.q.send-permit` | `mail`, `phone` |
  | `v2.mail.cmd.send`, `v2.mail.cmd.cancel-send`, `v2.phone.cmd.im-send`, `v2.phone.cmd.cancel-send` | yalnız `conversation` |
  | `v2.phone.cmd.probe-send`, `v2.mail.cmd.set-probe-marker-keys`, `v2.<servis>.cmd.dlq-redrive` | yalnız `monitor` |
  | `v2.mail.cmd.recover-mailbox`, `v2.phone.cmd.device-recover` | `monitor` (kendi kendini iyileştirme, §9.5) ve `gateway`. İki yayıncılı konuda zarftaki operatör kimliğine güvenilmez; bu konular step-up taşıyamaz |
  | `v2.conversation.cmd.global-stop` | `gateway` ve `breakglass` |
  | operatör komutlarının geri kalanı (`operator-send`, `pause-ai`, `global-resume`, kurulum komutları…) | yalnız `gateway` |
- **Acil durum kullanıcısı (`breakglass`).** Makinedeki `jeeta stop-all` komutu, yalnız kökün okuyabildiği ayrı bir NATS anahtarıyla bağlanır. Bu kullanıcı yalnız `v2.conversation.cmd.global-stop` yayınlayabilir ve — konuşma servisi yanıt vermezse — `v2-control.sendsHalted` anahtarını doğrudan yazabilir; zarfta `actor = {kind: system, id: breakglass}`. Durdurmayı kaldırmak (`global-resume`) bu kullanıcıya verilmez.
- Operatörün jetonu gateway'den çıkmaz. Operatör kaynaklı komutlarda zarfın `actor` alanını (`stepUpAt` dahil, §7.1) gateway doldurur; hedef servis ona güvenir, çünkü o konuya yalnız gateway yayınlayabilir. Açıkça: **gateway'in ele geçirilmesi operatörün ele geçirilmesidir**; gateway bu yüzden veritabanı ve sır tutmaz.

### 6.4 Hata, zaman ve süreç

- Kullanım senaryoları istisna fırlatmaz; `Result<Ok, DomainError>` döner. `DomainError.code` sözleşme paketindeki sabit kod listesindendir; konsol kodu cümleye çevirir, ham kod basmaz.
- Üç değerli sağlık: her denetim `up | down | unknown` döner. `unknown` hiçbir zaman çalışan bir halkayı mahkûm etmez.
- **Saat.** Her yaş, zaman aşımı, tık takvimi ve bellek içi kira **tekdüze (monotonic) saatle** ölçülür; duvar saati yalnız gösterim ve kayıt içindir. Veritabanı kiraları veritabanının kendi saatini ve bir çit sayacını (epoch) kullanır; iki saat karıştırılmaz. Süreçler arası karşılaştırmalar (jetondaki `stepUpAt`, hop işaretleri, kalp atışındaki `at`) ve yeniden başlangıcı atlatmak zorunda olan kalıcı zamanlayıcılar (monitörün yükseltme ve hatırlatma saatleri) zorunlu olarak duvar saatiyle yapılır ve saat atlaması korumasına tabidir. Duvar saati 1 saniyeden fazla atlarsa servis `clock-step` bildirir, yaşa dayalı geçişler 5 saniye bastırılır ve `P2` üretilir.
- **Kapanış.** SIGTERM'de servis yeni iş almaz, süreni bitirir: `mail` 50 sn, `phone` 60 sn, diğerleri 20 sn (konteyner ve systemd süreleri buna göre ayarlanır). Süre dolarsa süren adım deftere/günlüğe yazılarak çıkılır. Konteynerde `node` PID 1'dir.
- **NATS istemcisi.** Sınırsız yeniden bağlanma, ilk bağlantıyı bekleme, titreşimli (jitter) geri çekilme; istemci `closed` olursa süreç çıkar. (İstemcinin varsayılanı 10 denemeden sonra kalıcı olarak kapanmaktır; 20 saniyelik bir NATS kesintisi yedi servisi ölü bırakırdı.)
- **Süreç bekçisi.** Her işçi döngüsü (outbox aktarıcısı, iş çalıştırıcı, IMAP izleyici, bildirim okuyucu) ilerleme damgası tutar. Bekleyen işi olduğu hâlde kadansının 3 katı süredir ilerlemeyen döngü kendini yeniden kurar; kuramazsa süreç çıkar. Ana döngü 10 saniye tık atamazsa süreç çıkar. Bus ya da veritabanı yokluğu **tek başına çıkış nedeni değildir**: bağımlılık gerçekten düşükken yeniden başlamak hiçbir şeyi düzeltmez, yalnız çökme döngüsü üretir; üstelik monitörün, gateway'in ve telefon servisinin bağımlılık yokken de çalışması gerekir (§7.5–§7.7). Bunun yerine: servisin istemcisi 120 saniyedir bağlanamıyorsa bekçi **taze bir bağlantı** dener. Taze bağlantı kurulabiliyorsa takılan, uzun ömürlü istemcinin kendisidir ve süreç çıkar; kurulamıyorsa bağımlılık gerçekten yoktur, süreç bekler ve durumu `/health/ready` ile bildirir. Çıkan süreci Docker (`restart: unless-stopped`) ya da systemd (`Restart=always`) yeniden başlatır. Kendi kendini iyileştirmenin temeli budur (§9.5).

---

## 7. Servisler

### 7.1 `auth` — kimlik ve oturum

**Amaç.** Operatörün kim olduğunu kanıtlamak, oturum vermek, gateway'in jetonu auth'a sormadan doğrulayabilmesini sağlamak.

**Yapmadıkları.** Üyelik, özel roller, SSO, SMS OTP, OAuth sunucusu, çalışma alanı açma, e-postayla parola sıfırlama yoktur (v1'de vardı; v2'de gereksiz). Sentetik giriş probu da yoktur: ikinci bir daima geçerli kimlik bilgisi saldırı yüzeyi demektir; saniyelik sinyaller ve operatörün kendi kullanımı yeter.

**Sahip olduğu veri.** `tenants` (tek satır), `operators`, `sessions`, `refresh_tokens`, `signing_keys`, `two_factor_challenges`, `risk_acceptances`, `audit_log`, `outbox`, `processed_commands`.

**Tasarım.**

- Giriş: e-posta + parola (bcrypt, maliyet 12), ardından TOTP zorunlu. v1'in operatör girişi (`backend/src/modules/platform/services/platform-auth.service.ts`, 107 satır) temel alınır; 1.410 satırlık kiracı servisi **alınmaz**. Bilinen kusurlar düzeltilir: kilit konunca hata sayacı sıfırlanır, parola doğrulanana kadar tek tip hata döner, e-posta küçük harfe çevrilir.
- İki adımlı girişin ara aşaması bir JWT **değildir**: sunucuda tutulan, tek kullanımlık, 5 dakikalık opak bir kayıttır (v1'de erişim anahtarıyla imzalı bir JWT'ydi ve yalnız eksik bir iddia sayesinde oturum sayılmıyordu).
- **İlk kurulum.** TOTP'si henüz olmayan operatör (yeni tohumlanmış ya da sıfırlanmış) parolayı geçtiğinde oturum almaz; aynı opak ara kayıt üzerinden yalnız TOTP kurulumunu (`totp-enrol`, `totp-enable`) tamamlar, sonra baştan giriş yapar. Açık oturumdan yeniden kurulum ve kapama step-up ister; ayrıca ikinci bir kod istenmez.
- Erişim jetonu: EdDSA (Ed25519) imzalı JWT, ömrü 10 dakika. İddialar: `iss`, `aud`, `sub`, `tid` (kiracı), `typ: operator`, `sid` (oturum), `kid`, `auth_time`, `amr`, `iat`, `exp`, `stepUpAt` (son yükseltilmiş doğrulamanın zamanı, Unix saniyesi; hiç yapılmadıysa `0`). Her iddia zorunludur; eksik iddialı jeton reddedilir (v1'de `ver` iddiası olmayan jeton iptal denetimini atlıyordu). Gateway yalnız `typ: operator` kabul eder.
- Yenileme jetonu: opak, rastgele, SHA-256 ile saklanır; her kullanımda döner; aile içinde yeniden kullanım tespit edilirse aile iptal edilir. Algoritma v1'in MCP OAuth servisinden alınır (`backend/src/modules/mcp-oauth/mcp-oauth-token.service.ts:181-328`) ve üç düzeltmeyle kurulur: döndürme atomiktir (`updateMany … WHERE revokedAt IS NULL`, 0 satır = tekrar); aile kökü açık bir `sessions` satırıdır; **tolerans kuralı** — döndürme satırı, yeni jetonu sır kutusuyla mühürlü olarak 10 saniye saklar; aynı eski jeton bu süre içinde, oturum iptal edilmemişse ve yeni jeton henüz kullanılmamışsa aynı yanıtı alır (kaybolan bir yanıt 7/24 açık konsolu oturumdan düşürmesin diye). Süre dolduktan ya da iptalden sonra aynı eski jeton yeniden kullanımdır.
- Oturumun mutlak ömrü 30 gündür; sonra parola + TOTP yeniden gerekir. Çıkış, parola değişikliği ve TOTP değişikliği, oturumu ve bütün jetonlarını aynı işlemde iptal eder ve `session-revoked` yayınlar. Kilitlenme yalnız yeni girişi engeller, açık oturumu düşürmez (yoksa operatörün e-postasını bilen biri, yanlış parola deneyerek 7/24 açık konsolu oturumdan atabilirdi).
- **Jeton taşıyan yanıtlar ve idempotentlik.** `complete-2fa`, `refresh` ve `step-up` yanıtları jeton taşır; `processed_commands`'ta yalnız mühürlü olarak ve en çok 10 saniye saklanır (yenilemedeki tolerans kuralıyla aynı pencere). Süre dolduktan sonra aynı anahtar saklanan yanıtı almaz, reddedilir.
- **Yükseltilmiş doğrulama (step-up).** Kalıcı ya da kimlik bilgisi değiştiren komutlar, son 5 dakika içinde girilmiş bir TOTP kodu ister: TOTP işlemleri, parola, posta kutusu bağlama/güncelleme, alarm kanalı değişikliği, 1 saatten uzun bakım modu, uygulama sürümü doğrulama, bilgi belgesi yazma/silme, cihaz kipi, telefona elle girdi, Meta riski kabulü, prob posta kutusu bilgisi, genel durdurmanın kaldırılması, AI'ın yeniden açılması (genel ya da hesap düzeyinde). Çalınmış bir erişim çerezi 10 dakikada bunların hiçbirini yapamaz. TOTP adımı her kullanımda atomik olarak tüketilir (giriş, step-up, açma, kapama).
  - **Nasıl zorlanır.** Başarılı `step-up`, auth'un `stepUpAt` iddiası güncel yeni bir erişim jetonu vermesiyle sonuçlanır. Hangi komutun step-up istediği sözleşme paketinde komut başına bir bayraktır. Gateway bayraklı komutu `now − stepUpAt ≤ 300 sn` değilse `STEP_UP_REQUIRED` ile reddeder ve zarfın `actor.stepUpAt` alanını doldurur; hedef servisin ortak komut işleyicisi aynı koşulu yeniden denetler ve değeri denetim kaydına yazar.
- Açık anahtarlar NATS KV kovasında (`v2-auth-jwks`) yayınlanır. Gateway — jetonu doğrulayan tek servis — anahtarı oradan okur, bellekte ve yerel bir dosyada tutar; **auth ya da NATS çökse bile verilmiş jetonlar doğrulanmaya devam eder**. Anahtar döndürme: yeni anahtar yayınlanır, eski anahtar jeton ömrü + 1 saat kovada kalır.
- TOTP: v1'in saf uygulaması kopyalanır (`backend/src/modules/marketing/util/totp.ts`; mühür açma başarısız olduğunda şifreli metni tohum sayan sessiz dal alınmaz). Kurtarma: yedek kodlar + makinede `seed` komutuyla sıfırlama (yazılı prosedür).
- İlk operatör, ortam değişkenleriyle çalışan, tekrar çalıştırılabilir tohumla kurulur (v1 `backend/prisma/seed-platform-operator.ts` kopyası); tohumun geri alma yarısı da yazılır. Tohum hatası açılışı durdurur (v1'de yutuluyordu).
- Hız sınırı bellek içidir ve ilke başınadır (IP değil: bütün servisler aynı ağdan gelir).
- **Meta riski kabul kaydı** burada tutulur: `record-risk-acceptance` komutu (step-up ister) kimin, ne zaman, hangi maddeyi kabul ettiğini yazar ve `v2-control` kovasına `metaRiskAccepted` anahtarını koyar. `phone` servisi bu anahtar yokken telefon kanallarını açmaz ve Meta uygulamalarına dokunan hiçbir akışı çalıştırmaz (§10.3).

**Bus yüzeyi.** Komutlar: `login`, `complete-2fa`, `refresh`, `logout`, `step-up`, `change-password`, `totp-enrol`, `totp-enable`, `totp-disable`, `record-risk-acceptance`. Sorgular: `me`, `revoked-sessions` (gateway açılışta iptal kümesini bununla doldurur). Olaylar: `login-succeeded`, `login-failed`, `operator-locked`, `session-revoked`, `refresh-reuse-detected`, `risk-accepted`.

**Kalp atışı alanları.** `db`, `keysLoaded`, `activeKid`, `signVerifySelfTestAgeMs`, `activeSessions`, `failedLogins5m`.

### 7.2 `mail` — e-posta kanalı

**Amaç.** İş posta kutusuna gelen postayı kaçırmadan almak, sınıflandırmak, konuşma servisine tek tip zarf olarak iletmek; konuşma servisinin istediği yanıtı doğru zincir başlıklarıyla, iki kez göndermeden iletmek; her adımın durumunu saniyelik yayınlamak.

**En önemli bulgu (v1).** v1'de bire bir yanıt yolu (`MessageSenderService → EmailAdapter`) posta geçidini **kullanmıyor**: defter satırı yok, belirlenimci Message-ID yok, yalnız SENT/FAILED var (`backend/src/modules/marketing/channels/email-send-parity.arch.spec.ts:113-156`). Geçidin güvenceleri yalnız toplu/işlemsel postada. Gerçek sunuculu döngü testi de bu yolu, IDLE'ı ve AI yanıtını hiç çalıştırmıyor. v2'nin ihtiyacı olan tek yol tam da bu yol. Bu yüzden v2'de **tek bir** konuşma gönderim hattı kurulur ve geçidin güvenceleri ona verilir.

**Sahip olduğu veri.** `mailboxes` (rol: `BUSINESS` | `PROBE`), `mailbox_secrets` (mühürlü), `mailbox_cursors` (posta kutusu + klasör başına), `mailbox_health`, `outbound_mail` (gönderim defteri), `inbound_items` (inceleme defteri + zincir başlıkları), `suppressions`, `probe_runs_seen`, `erasure_tombstones`, `audit_log`, `jobs`, `outbox`, `consumed_events`, `processed_commands`. v1'deki "beş yazarın paylaştığı tek JSON sütunu" taşınmaz; imleç, sağlık ve ayar ayrı, tipli tablolardadır.

`PROBE` rolündeki satır yalnız prob adresini tutar (prob işareti denetimindeki gönderici karşılaştırması için); o kutuya **bağlanılmaz**, tutulmaz, eşitlenmez. Prob kutusunun kimlik bilgisi yalnız monitördedir (§7.6).

**Giden hat (tek kullanım senaryosu: `SendMail`).**

1. Girdi doğrulanır: tek alıcı, başlıkta CR/LF/NUL yok. Bu denetim geçitte ve taşıma adaptöründe **iki kez** yapılır (v1 kuralı).
2. Kapılar sırayla okunur (v1 `mail-class.ts` matrisinin `CONVERSATIONAL` sütunu + `SYSTEM` sınıfı): alıcı geçerli mi → posta kutusu durdurulmuş mu → bastırma listesi (yanıt muafiyetiyle) → posta kutusu başına hız sınırı (dakikada 10, saatte 120 gönderim; problar dahil). Reddedilen gönderim "harcamadan önce reddet" kuralıyla defterde `REFUSED` kapanır ve `send-settled` yayınlanır (`FAILED{retriable:false}`). Tek istisna hız sınırıdır: o geçicidir ve `FAILED{retriable:true, RATE_LIMITED, retryAfterMs}` döner — müşteri yanıtı düşürülmez, gecikir.
3. Defter satırı **gönderimden önce** açılır ve `turnId` ile tektir. Komutun `idempotencyKey`'i `<turnId>:<attemptNo>`'dur (§6.3): aynı denemenin yinelenen isteği güncel durumu döner. Yeni deneme (`attemptNo + 1`), satır `FAILED{retriable:true}` durumundaysa onu yeniden `QUEUED` yapar — aynı satır, aynı Message-ID. Satır `SENT`, `UNCONFIRMED`, `FAILED{retriable:false}` ya da mezar taşlıysa yeni deneme açılmaz; güncel durum döner.
4. Message-ID belirlenimcidir: `<defterSatırKimliği@gönderenAlanAdı>` (v1 `email-message-id.ts` kopyası). Aynı tur için her deneme aynı satırı, dolayısıyla aynı Message-ID'yi kullanır.
5. Zincir başlıkları posta servisinde üretilir: komut yalnız "şu gelen mesaja yanıt" (`replyToExternalMessageId`) der; servis kendi `inbound_items` kaydından `In-Reply-To`, `References` (en çok 20) ve `Re:` konusunu kurar (v1 `message-sender.service.ts:60-71,526-576` yardımcıları). Message-ID'siz postaya verilen yanıt zincir başlığı taşımaz (yalnız konu). AI yazarlı posta `Auto-Submitted: auto-replied` taşır. Yanıt düz metindir (`text/plain`); HTML üretilmez.
6. **Gönderim çiti.** Taşıma portu iki adımlıdır: `prepare()` SMTP oturumunu kurar (bağlantı + kimlik doğrulama; yeniden kullanılan bağlantıda canlılık denetimi), `dispatch()` zarfı ve veriyi gönderir. Servis izni (`v2.conversation.q.send-permit {turnId}`, §7.3) `prepare()`'den **sonra**, `dispatch()`'ten hemen önce sorar; izin ile `dispatch()` çağrısı arasında 5 saniyeden fazla geçerse izin yeniden sorulur. (`dispatch()` başladıktan sonra araya girilemez: `MAIL FROM`, `RCPT TO` ve `DATA` tek çağrıdır.) `deny{kod}` gönderimi `FAILED{retriable:false, kod}` kapatır; izin sorgusunun zaman aşımı `FAILED{retriable:true, PERMIT_TIMEOUT}` kapatır; ikisinde de hiçbir şey gönderilmez. Komut ayrıca `notAfter` taşır; süresi geçmiş komut için deneme başlatılmaz (`FAILED{retriable:true, EXPIRED}`).
7. **Deneme günlüğü.** Satırın evresi `QUEUED → DISPATCHING → SETTLED`'dır; `DISPATCHING`, izin alındıktan sonra ve `dispatch()` çağrılmadan **önce** işlenir. Süreç bu evrede ölürse yeniden başlangıçta satır `UNCONFIRMED` olur; asla yeniden gönderilmez. (v1, 60 saniyeden eski `PENDING` satırı yeniden açıp tekrar gönderiyordu.)
8. Taşıma portu **tipli sonuç** döner: `sent | rejected | not-sent | systemic | outcome-unknown` + ulaşılan SMTP evresi. Uygulama katmanı hatayı metinden yeniden sınıflandırmaz. Her deneme tek bir üst süreyle (45 sn) sınırlıdır.
   - `outcome-unknown` (zarf kabul edildi, yanıt gelmedi) → `UNCONFIRMED`; **asla otomatik yeniden denenmez**, gövde yeniden üretilmez. Sonradan gelen bir postanın `In-Reply-To`/`References` alanı bu Message-ID'yi anarsa satır kendiliğinden `SENT` olur.
   - `systemic` (530/534/535, kimlik doğrulama) → yeniden denenmez; posta kutusunun gönderim hattı durdurulur, `P1` açılır. (Her kuyruktaki yanıt için beş başarısız giriş, sağlayıcı kilidinin ta kendisidir.)
   - `rejected`: yalnız 5.1.1/5.1.2/5.1.3/5.1.6/5.1.10 (ya da kullanıcı-yok metniyle 550/551/553) "alıcı yok" sayılır ve bastırma yazar (v1 izin listesi).
   - `not-sent` ve geçici ret → `FAILED{retriable:true, retryAfterMs}`. **Posta servisi kendi başına yeniden denemez**: komut başına tam bir deneme yapar. Yeniden denemeye konuşma servisi karar verir ve her denemeden önce politikayı yeniden değerlendirir (§7.3).
9. Her nihai durum `mail.evt.send-settled.v1` yayınlar. Posta kutusundan gönderim için SMTP bağlantısı yeniden kullanılır (v1 her gönderimde yeniden giriş yapıyordu).

Kapsam dışı bırakılanlar: toplu posta sınıfı, altbilgi/6563 bloğu, İYS e-posta, gönderim alan adları, platform rölesi, paket kotası.

**Gelen hat.**

- Posta kutusu başına bir **izleyici durum makinesi**: `disconnected → connecting → authenticated → selected → idling`. Durum, son sunucu etkinliği, son başarılı NOOP ve son boşaltma zamanı bellekte tutulur ve her saniye yayınlanır.
- Her IMAP açılışı **salt-okunurdur** (`EXAMINE`), her çekme `BODY.PEEK` kullanır; `\Seen` değişmez. İmleç yalnız `mailbox_cursors` tablosundadır. İşletme sahibi kendi posta istemcisinde okunmamış postayı görmeye devam eder (v1 kuralı; sözleşme testiyle korunur).
- Posta kutusu başına **tek tutulan bağlantı** hem IDLE'ı hem çekmeyi yapar (sağlayıcıların bağlantı sınırı dardır). IDLE hızlı yoldur; 60 saniyelik süpürme güvencedir (v1'de 5 dakika). Canlılık sunucunun sessizliğinden anlaşılmaz: servis 30 saniyede bir NOOP gönderir; 10 saniyede yanıt gelmezse bağlantı **o anda** düşmüş sayılır, kapatılır ve yeni bir örnekle kurulur (imapflow kendi kendine yeniden bağlanmaz; v1'de yarı açık bağlantı 5–10 dakika fark edilmiyordu). **Her (yeniden) bağlanışta kutu boşaltılır.**
- Geri çekilme: TCP bağlantısından sonra ve `SELECTED`'dan önceki her hata **giriş merdivenine** girer (1 dk → 60 dk, 6 saat tavan; v1); yalnız `SELECTED` sonrası kopma ve hiç kurulamayan TCP bağlantısı ağ merdivenini (1 sn → 5 dk) kullanır. Neden ne olursa olsun IMAP'te posta kutusu başına saatte en çok 12 giriş yapılır. SMTP'de oturum yeniden kullanılır (boşta 10 dakikaya kadar açık tutulur); giriş sayısı gönderim hız sınırıyla sınırlıdır. İki sayı da kalp atışındadır.
- Tek bir `SyncFolder` senaryosu (v1 boşaltma algoritması, `email-imap-poll.service.ts:559-651`), posta kutusu başına tek uçuş kilidiyle:
  - `FIRST_CONNECT` (hiç imleç yok): son 24 saat okunur; birikim otomasyonu tetiklemez.
  - Devam: `UID (son+1):*`, 50'lik parti; imleç yalnız işlenen ya da bilerek atlanan öğeden sonra ilerler.
  - `UIDVALIDITY_RESET` (imleç var, geçerlilik değişmiş): son başarılı boşaltmanın zamanından 1 saat öncesinden yeniden okunur; tekilleştirme zaten alınmışı ayıklar; son boşaltmadan **sonra** gelen posta için otomasyon bastırılmaz; `P2` üretilir. (v1 bunu ilk çalıştırma sayıyor ve arada gelen postayı yanıtsız bırakıyordu.)
  - Yalnız **belirlenimci öğe hataları** (MIME ayrıştırma, sınıflandırma) öğenin hata sayacını artırır; dördüncü hatada öğe atlanır ve karantinaya alınır. Altyapı hataları (veritabanı, bus, zaman aşımı) boşaltmayı durdurur, sayaca yazılmaz.
- Öğe başına `ExamineMessage`: baş → yaş → boyut → defter aç → **prob işareti denetimi** → sınıflandır → teslim raporu hattı → alıntı temizle → kimlik → politika → konuşma servisine olay. Sınıflandırma, kimlik doğrulama hükmü, DSN ayrıştırma ve alıntı temizleme v1'in saf mantık modülleridir ve **kopyalanır** (`inbound/mail-classify.ts`, `mail-auth.ts`, `delivery-report.ts`, `dsn-provenance.ts`, `email-reply-text.ts`, `inbound-mail.types.ts`, `imap-target.ts`). "Saf" olmaları içe aktarmalarının temiz olduğu anlamına gelmez: nodemailer tipi, `dns`, `Date.now()` ve Prisma biçimli arayüzler kopyalama sırasında ayıklanıp porta çevrilir; her dosyanın düzenleme listesi planda yazılıdır. Bu modüller v1'de `strictNullChecks` kapalıyken yazıldı; `strict` altında çıkan hatalar davranış değiştirmeden düzeltilir.
- **Tekilleştirme anahtarı** her gelen postada vardır ve `(kiracı, posta kutusu, anahtar)` kapsamında benzersizdir. Message-ID varsa odur; yoksa `syn:` + özet(posta kutusu, klasör, INTERNALDATE, gönderen, konu, gövdenin ilk 4 KiB'ı) — UIDVALIDITY değişse de aynı kalır. `uidValidity:uid` yalnız defterin yeniden oynatma anahtarıdır. Tekilleştirmeye takılan öğe defterde `DUPLICATE_OF:<tur>` nedeniyle kapanır; sessiz kayıp olmaz.
- **Konuşma anahtarı** `(posta kutusu, karşı taraf adresi)`'dir; karşı taraf adresi doğrulanan `From` adresidir (aşağıdaki kural). `In-Reply-To` başka bir konuşmaya işaret ediyorsa bu yalnız `relatedConversationId` olarak saklanır ve operatöre gösterilir; AI geçmişine **karıştırılmaz** (bizim yanıtımızı bir meslektaşına ileten müşterinin verisi o meslektaşa sızmasın diye).
- **Yanıtın gideceği adres kanıtlanmış olmalıdır — her turda.** Karşı tarafın adresi her zaman doğrulanan `From` adresidir; başka alan adındaki bir `Reply-To` hiçbir zaman kişi kimliği ya da AI'ın hedef adresi olmaz (v1'in `Reply-To`'yu `From`'un yerine koyan dalı alınmaz). Her gelen postada:
  - Kimlik doğrulama hükmü `pass` ise ve `Reply-To` yoksa ya da doğrulanan gönderenin alan adındaysa → otomasyon serbest.
  - Hüküm `fail` ise ya da `Reply-To` başka alan adındaysa → tur saklanır, `automation: 'suppressed'` (`UNAUTHENTICATED_SENDER` ya da `REPLY_TO_UNVERIFIED`), operatörün dikkatine sunulur. Kişi daha önce yazışmış olsa da böyledir: aksi hâlde saldırgan, var olan bir müşterinin adını kullanarak AI'a o müşterinin geçmişiyle yanıt yazdırırdı.
  - Hüküm `unknown` ise: **ilk temasta** tur bastırılır (`FIRST_CONTACT_UNAUTHENTICATED`) ve insan yanıtlar; tanınan kişide AI yanıt verebilir, ama yalnız o kişinin kayıtlı adresine. "İlk temas", bu posta kutusundan o adrese daha önce hiç başarılı gönderim yapılmamış olmasıdır (posta servisi bunu kendi gönderim defterinden bilir; defter 180 gün saklandığı için daha uzun bir sessizlikten sonra kişi yeniden ilk temas sayılır).
  - Kendi adreslerimizden (posta kutusunun kendisi, SMTP/IMAP kullanıcısı, operatör e-postası, yapılandırılan iç adresler) gelen posta tur doğurmaz (`own-address`).
  - Posta kutusunun sunucusu hiç `Authentication-Results` damgalamıyorsa (bağlama ve prob sırasında denetlenir) pano "sahte gönderici koruması yok" der ve bütün ilk temaslar insana bırakılır.

  Bu kural olmadan AI, işletmenin imzasıyla, saldırganın seçtiği adrese saldırganın yönlendirdiği metni gönderen bir aktarıcıya dönüşürdü. İlk temasların saatlik sınırı konuşma servisindedir (§7.3).
- **Gelen politika varsayılanı `ALL_SENDERS`** (yukarıdaki kimlik kuralıyla). v1'in `REPLIES_AND_KNOWN` varsayılanı ilk kez yazan müşteriyi yanıtsız bırakırdı.
- Geri dönen postalar (bounce) yalnız kanıtlı gönderimler için bastırma yazar (adres gerçekten defterimizdeyse ve posta son 30 günde gönderildiyse; rapor başına en çok 10; yalnız kalıcı hata ve şikâyet). Rapor, belirlenimci Message-ID üzerinden defter satırına ve tura bağlanır; `bounce-recorded` olayı `turnId` taşır.

**Prob işareti.** Prob postası insan postası gibi görünür (Auto-Submitted, Precedence, List-* yok) ve imzalı `X-Jeeta-Probe` başlığı taşır: `v=1; kid; run; turn; d; ts; sig = HMAC(anahtar, v|run|turn|ts|from|to)`. `d` derinliktir (`transport | full`) ve imzaya girmez: değiştirilmesi yalnız probu başarısız kılar. Message-ID de imzaya girmez: prob sağlayıcısı onu yeniden yazabilir; `run`/`turn` tek kullanımlık olduğu için tekrar oynatma zaten engellenir. Posta servisi bunu sınıflandırmadan **önce** denetler ve yalnız şu koşulların hepsi sağlanırsa prob sayar: imza doğru, `ts` son 1 saat içinde, bu `run`/`turn` daha önce kullanılmamış, gönderen yapılandırılmış prob adresine eşit, postanın **kendi** `Authentication-Results` başlığında DKIM/DMARC geçiyor (posta kutusunun `authResultsPresent` bayrağı bu başlıktan güncellenir; prob kabulü bayrağın eski değerine bağlı değildir). Prob adresinden gelip işareti eksik ya da geçersiz olan posta konuşma servisine **verilmez**; defterde `probe-marker-missing` kapanır ve monitöre ayrı bir sinyal gider ("işaret yolda silindi"). HMAC anahtarını monitör üretir ve `v2.mail.cmd.set-probe-marker-keys` ile posta servisine verir (bu konuya yalnız monitör yayınlar); iki tarafta da mühürlü saklanır.

**Posta kutusu türü.** Açılışta parola (uygulama parolası) ile SMTP + IMAP desteklenir. v1'in Google/Microsoft OAuth bağlantısı yalnız gönderim iznidir; XOAUTH2 IMAP alıcısı sonraki bir fazdır (Microsoft 365'te temel kimlik doğrulamalı IMAP kapalıdır — iş posta kutusu orada ise bu faz öne alınmalıdır). Doğrulama (verify) SMTP girişini zorlar; yalnız kimlik bilgisi doğrulanmış kutu kaydedilir; "doğrulandı" damgası yalnız kimlik bilgisi reddinde silinir, erişilemezlikte silinmez (v1 kuralları).

**v1 ile aynı kutuyu paylaşma yasağı.** Bir posta kutusunu aynı anda hem v1 hem v2 dinlerse iki sistem de aynı postaya yanıt verir. v2'ye bağlanan kutu v1'de bağlı olmamalıdır; bağlama ekranı bunu sorar ve runbook'ta yazılıdır.

**Bus yüzeyi.** Komutlar: `send`, `cancel-send`, `connect-mailbox`, `update-mailbox`, `verify-mailbox`, `pause-mailbox`, `resume-mailbox`, `recover-mailbox`, `retry-inbound-item`, `set-probe-marker-keys` (yalnız monitor). Sorgular: `mailboxes`, `mailbox-health`, `ledger`, `send-status`. Olaylar: `inbound-received`, `send-settled`, `mailbox-registered`, `mailbox-removed`, `mailbox-state-changed`, `bounce-recorded`, `inbound-quarantined`, `probe-marker-missing`, `erasure-completed`. `mailbox-registered` hesabın rolünü, adresini ve prob karşı tarafını taşır; konuşma servisi hesap izdüşümünü ondan kurar. `mailbox-removed` açılışta yalnız prob adresi değiştiğinde yayınlanır; iş posta kutusu kaldırılmaz, duraklatılır.

**Kalp atışı alanları.** Servis düzeyinde `db`; posta kutusu başına `idle.state`, `imapProofAgeMs` (son başarılı NOOP'un yaşı), `lastServerActivityAgeMs`, `lastDrainAgeMs`, `lastInboundAgeMs`, `smtpReachable` (60 sn'de bir EHLO + STARTTLS + QUIT, **giriş yapmadan**), `smtpAuth` (15 dakikada bir ve yalnız o pencerede gerçek bir gönderim başarılı olmadıysa), `loginsLastHour`, `outbound.pending`, `oldestPendingAgeMs`, `unconfirmed`, `lastSentAgeMs`, `failureStreak`, `paused`, `quarantined`, `authResultsPresent`.

### 7.3 `conversation` — konuşma kaydı ve yönlendirme

**Amaç.** Kanaldan bağımsız tek doğru kayıt: kişi, konuşma, tur. Gelen zarfı tekilleştirip saklamak; AI'ın tetiklenip tetiklenmeyeceğine karar vermek; giden turu politika süzgecinden geçirip doğru kanal geçidine vermek; devralma durumunu tutmak; gönderim çitinin sahibi olmak.

**Yapmadıkları.** CRM yoktur: v1'in 50 sütunluk `Lead`'i, otomatik atama, atıf, aktivite kaydı, kredi ve kota taşınmaz. Yanıtın metnine burada karar verilmez (ajan verir). Operatör yeni konuşma başlatmaz; yalnız gelen konuşma yanıtlanır.

**Sahip olduğu veri.** `channel_accounts` (kanal servislerindeki hesapların izdüşümü: kanal, taşıma, rol `BUSINESS|PROBE`, prob karşı tarafı, AI açık mı; `mailbox-registered` ve `account-registered` olaylarından kurulur, açılışta `v2.mail.q.mailboxes` ve `v2.phone.q.accounts` sorgularıyla tazelenir), `contacts` (hesap + adres; adres türü `EMAIL | PHONE_E164 | IG_USERNAME | THREAD_KEY`, `optedOutAt`, `isProbe`, `mergedInto`), `conversations` (duraklatma alanları, `aiGeneration`, `attention`), `turns`, `reply_proposals` (ajan önerilerinin hüküm kaydı), `settings` (AI kipi, genel durdurma, AI bildirimi ve aydınlatma bağlantısı), `erasure_log`, `audit_log`, `jobs`, `outbox`, `consumed_events`, `processed_commands`.

**Değişmezler.**

- Bir kişiyle bir hesapta aynı anda **tek açık konuşma** vardır; kısmi benzersiz dizinle garanti edilir. Yalnız bire bir konuşmalar vardır; grup konuşması kişi modeline girmez.
- Her turun `externalMessageId` alanı doludur ve `(kiracı, hesap)` içinde benzersizdir.
- Tur yönü üç değerlidir: `INBOUND`, `OUTBOUND`, `ECHO` (hesaptan bizim göndermediğimiz bir mesaj çıktı).
- Giden tur durumu: `PENDING → SENT | FAILED | UNCONFIRMED | DELIVERY_FAILED`. Yeniden deneme beklemesindeki tur `PENDING` kalır (`attemptNo` ve `retryAt` ile); `FAILED` nihaidir. `SENT` sonradan `DELIVERY_FAILED` olabilir (geri dönen posta).
- **"Yanıtlanmış" tanımı:** bir gelen turdan sonra durumu `PENDING`, `SENT` ya da `UNCONFIRMED` olan herhangi bir giden tur (AI ya da operatör) ya da bir yabancı yankı (işletme sahibi telefondan kendisi yanıtlamış) varsa o tur yanıtlanmıştır. `FAILED` ve `DELIVERY_FAILED` yanıt sayılmaz.
- **Her gelen turun durumu açıklanabilir (B5).** 5 dakikadan eski her gelen tur için şunlardan biri doğrudur: (a) yanıtlanmıştır; (b) `noReplyReason` taşır; (c) `pendingReason` taşır (`AWAITING_LLM | AGENT_BACKLOG`; ajan `mark-waiting` ile yazar) ve tur, kanalın **en uzun yanıt gecikmesi** + 5 dakikadan gençtir. Hiçbiri doğru değilse tur `inboundWithoutReason` sayacına girer; sayaç sıfır olmalıdır (§9.4).
- **En uzun yanıt gecikmesi** kanal başına tek sayıdır (e-posta 4 saat, WhatsApp ve Instagram 1 saat; ayarlanabilir) ve üç yerde aynı anlamı taşır: AI bundan eski bir tura yanıt vermez (`TOO_LATE`); model sağlayıcısı bu süre boyunca dönmezse tur insana devredilir (§7.4); bir engel kalktığında yalnız bundan genç turlar yeniden tetiklenir.
- `noReplyReason` değerleri. Giriş anında yazılanlar: `AUTOMATION_SUPPRESSED{alt kod}` (kanalın bastırma nedeni ya da `FIRST_CONTACT_CAP`), `EMPTY_TEXT`, `OPTED_OUT`, `ACCOUNT_AI_OFF`, `AI_OFF`, `RESTORE_HOLD`, `PAUSED`, `CHANNEL_HUMAN_ONLY`, `SENDS_HALTED`. Sonradan yazılanlar: ajanın `DECLINE{kod}` ya da `HANDOFF{neden}` kararı; politikanın bir AI önerisini reddetme kodu (`STALE`, `TOO_LATE`, `PAUSED`, `RATE_LIMITED`, `LOOP_SUSPECTED`…); `SEND_FAILED{kod}`, `DELIVERY_FAILED{kod}`, `CANCELLED{PAUSED | STALE | OPTED_OUT | SENDS_HALTED | AI_OFF | ACCOUNT_AI_OFF | CLOSED}`. Alan yalnız tur yanıtsızken yazılır.
- Aynı tetikleyici tura ikinci bir AI turu yazılamaz (sütun `replyToTurnId`; ajan tarafında aynı tura `triggerTurnId` denir): `(conversationId, replyToTurnId)` üzerinde, `author = AI` ve durum `PENDING|SENT|UNCONFIRMED` için kısmi benzersiz dizin.
- Tur, her hop için zaman damgası taşır (`observedAt`, `ingestedAt`, `decidedAt`, `sendRequestedAt`, `settledAt`).

**Giriş: `IngestInboundTurn`.** Tekilleştir (hızlı yol + benzersiz dizin yarışı) → kişiyi bul/oluştur → açık konuşmayı bul/aç → turu yaz → vazgeçme denetimi → döngü denetimi → otomasyon kararı → aynı işlemde `turn-received` (AI tetiklenecekse) ve `turn-ingested` (kanal servisine onay) olaylarını outbox'a yaz. Zarf `subject` ve `text`'i ayrı taşır. `turn-received` yalnız kimlik taşır (`aiGeneration` dahil); ajan metni sorguyla alır.

- **Otomasyon kararı.** AI şu durumlarda tetiklenmez ve neden aynı işlemde yazılır: kanal turu bastırmış (`AUTOMATION_SUPPRESSED`); metin boş; kişi vazgeçmiş; hesapta AI kapalı; AI kipi `ON` değil; konuşma duraklatılmış; genel durdurma açık; ilk-temas sınırı dolmuş. Bastırılan ve insan gerektiren turlar operatörün dikkatine sunulur (aşağıda); devralınmış (duraklatılmış) bir konuşmaya gelen her yeni mesaj da (`PAUSED_INBOUND`).
- **İlk-temas sınırı.** Hesap başına saatte en çok 10 **yeni kişinin** ilk mesajı AI'ı tetikler (ayarlanabilir; her kanalda). Fazlası `AUTOMATION_SUPPRESSED{FIRST_CONTACT_CAP}` ile saklanır, operatöre düşer ve `P2` üretir. Yeni adreslerden gelen bir mesaj seli hesabın gönderim sınırını ve model bütçesini tüketemez.
- **Vazgeçme.** v1'in `detectOptOut` sözleşmesi aynen kullanılır (`inbound/optout-keywords.ts`): ifade listesi + tek sözcükler (`dur`, `stop`, `iptal`…) **yalnız mesajın tamamıysa** sayılır — "siparişimi iptal edin" vazgeçme değildir. Denetim alıntısı temizlenmiş metinde çalışır, konu satırında çalışmaz, her kanalda geçerlidir (WhatsApp ve Instagram için yanlış-pozitif testleriyle). `optedOutAt` ilk kez yazıldığında kişiye tek bir sabit onay metni gider (yazar `SYSTEM`, politika istisnası `OPT_OUT_ACK`); ajan çağrılmaz. Kişi sonradan yeniden yazsa da `optedOutAt` silinmez ve ikinci onay gitmez; yalnız operatör kaldırır (`clear-opt-out`).
- **Döngü koruması (`LoopGuard`, saf kural).** RFC 3834 başlıklarını takmayan bir otomatik yanıtlayıcı her AI yanıtını "insan" gibi yanıtlar. Şu durumlarda konuşma `LOOP_SUSPECTED` nedeniyle duraklar ve operatörün dikkatine sunulur. (a) Her kanalda: son 3 gelen turun metni birbirinin aynısıysa (otomatik yanıtlayıcı aynı metni yineler). (b) Yalnız e-postada: son 3 gelen turun her biri bir önceki giden turumuzdan 120 saniyeden kısa süre sonra geldiyse; ya da araya 10 dakikadan uzun gelen boşluğu girmeden art arda 4 AI yanıtı çıktıysa; ya da gelen konu bilinen bir otomatik yanıt önekiyle başlıyorsa ("Automatic reply", "Out of Office", "Otomatik yanıt"…). Zamana dayalı kurallar WhatsApp ve Instagram'da uygulanmaz: orada insanlar da saniyeler içinde yanıtlar. O kanallarda döngüyü (a) kuralı ve konuşma başına saatlik sınır keser; sınıra takılan konuşma operatörün dikkatine sunulur (`RATE_LIMITED`).

**Çıkış: `SendTurn`** (üç giriş: ajanın `propose-reply` kararı, operatörün `operator-send` komutu, sistemin vazgeçme onayı).

1. **Tek işlemde, satır kilidi altında:** konuşma satırı ve hesap satırı `SELECT … FOR UPDATE` ile kilitlenir, `ReplyPolicy` değerlendirilir, gerekiyorsa bildirim eki eklenir (aşağıda), tur `PENDING` yazılır. `pause-ai`, vazgeçme ve kapatma aynı kilidi alır; ikisi sıraya girer. (Kilit olmadan: politika "duraklatılmamış" okur, devralma işlenir, AI turu yazılır ve gider.)
2. `ReplyPolicy` (saf işlev; v1 kapı matrisi fikrinin kanaldan bağımsız hâli):
   - genel durdurma açık mı (`v2-control.sendsHalted`) — herkes için;
   - konuşma açık mı;
   - **AI için:** AI kipi `ON` **ve** hesapta AI açık **ve** konuşma duraklatılmamış (üçü birden); operatör yanıtı bu üçünü yok sayar;
   - AI için: tetikleyen tur konuşmanın **en yeni gelen turu** mu (değilse `STALE`) ve en uzun yanıt gecikmesinden genç mi (değilse `TOO_LATE`);
   - kişi vazgeçmiş mi (tek istisna: `OPT_OUT_ACK` turu);
   - **yanıt-öncelikli kural** — WhatsApp ve Instagram'da v2 asla konuşma başlatmaz; yalnız müşterinin son mesajından sonraki 24 saat içinde yazılır; operatörün elle yazdığı mesaj için de geçerlidir;
   - **sert sınırlar** — AI gönderimi konuşma başına saatte 6 ve günde 30, hesap başına saatte 40 ve günde 300 (her kanalda). Sayım, kayan pencerede `PENDING + SENT + UNCONFIRMED` AI turları üzerindendir ve aynı kilit altında yapılır. Sınırlar sabittir; "insan gibi görünmek" için rastgele gecikme eklenmez (§10.3);
   - `LoopGuard`;
   - kanal metin uzunluğu (WhatsApp 4.096, Instagram 1.000 — cihaz deneyleri doğrularsa; e-posta 20.000), bildirim eki dahil. Gövde yazılmadan önce normalleştirilir (sondaki boşluk ve satır sonları atılır).

   Politika bir AI önerisini reddederse kod, aynı işlemde tetikleyen turun `noReplyReason` alanına yazılır.
3. Kanal geçidine komut gider (`v2.mail.cmd.send` ya da `v2.phone.cmd.im-send`): `turnId`, `attemptNo`, `idempotencyKey = <turnId>:<attemptNo>` (§6.3) ve `notAfter` (e-posta: istekten 2 dakika sonra; telefon: 5 dakika sonra; her denemede yeniden hesaplanır). Komutun yanıtı defterdeki güncel durumdur.
4. `…send-settled` olayı tura işlenir. Kanal sonucu üç değerlidir: `SENT`; `UNCONFIRMED`; `FAILED{retriable, code}`. Eşleme: kanal kapısının reddi (`REFUSED`), iptal (`CANCELLED`) ve izin reddi → `retriable:false`; geçici taşıma hatası, süresi geçen komut (`EXPIRED`, `INTENT_EXPIRED`) ve izin sorgusunun zaman aşımı (`PERMIT_TIMEOUT`) → `retriable:true`; sonucu bilinmeyen → `UNCONFIRMED`. `UNCONFIRMED` otomatik yeniden denenmez; konsolda "gitti mi bilinmiyor" olarak görünür ve operatörün dikkatine sunulur.
5. **Yeniden deneme konuşma servisinindir.** `FAILED{retriable:true}` sonucu turu nihai yapmaz: tur `PENDING` kalır, `attemptNo` artar ve `retryAt` yazılır. En çok 3 yeniden deneme yapılır; gecikme `max(takvim adımı, retryAfterMs)`'dir (takvim: 30 sn, 2 dk, 10 dk). **Her denemede 1. adım baştan çalışır** (politika yeniden değerlendirilir); kanal aynı defter satırını, dolayısıyla aynı Message-ID'yi kullanır. Kanal servisleri kendi başına yeniden denemez.
6. **Nihai sonuç.** `turn-settled` yalnız nihai sonuçta yayınlanır (`SENT`, `UNCONFIRMED`, `FAILED`). Nihai `FAILED` (denemeler tükendi ya da `retriable:false`) ve sonradan gelen `DELIVERY_FAILED`, aynı işlemde tetikleyen tura `noReplyReason = SEND_FAILED{kod} | DELIVERY_FAILED{kod} | CANCELLED{…}` yazar ve konuşmayı operatörün dikkatine sunar. Ajan o tetikleyici için yeni deneme açmaz ve aynı adrese kendiliğinden yeniden yazmaz. `FAILED` konuşmanın bekleme saatini ilerletmez.
7. **Uzlaştırıcı asla kendi başına karar vermez.** Kanal bütçesi (posta 2 dk, telefon 7 dk) içinde sonuç gelmeyen deneme için `v2.<kanal>.q.send-status {turnId}` sorar ve yanıta göre işler. Kanal o `turnId`'yi hiç görmediyse önce `cancel-send` gönderir (kanal bir mezar taşı yazar; geç gelen komut reddedilir), sonra turu `FAILED{NEVER_ARRIVED}` ile nihai kapatır.

**Gönderim çiti (B1'in dayandığı kural).** Politika, komut kanala verilirken bir kez değerlendirilir; ama gerçek gönderim daha sonradır (posta SMTP oturumunu kurar, telefon cihaz kirasını bekler). Bu yüzden:

- Her kanal geçidi **geri dönüşü olmayan adımdan hemen önce** (posta: SMTP oturumu hazır olduktan sonra, `MAIL FROM`'dan hemen önce; telefon: Gönder'e dokunmadan önce) `v2.conversation.q.send-permit {turnId}` sorar. Konuşma servisi yalnız şu durumda `allow` der: tur hâlâ `PENDING`; genel durdurma kapalı; konuşma açık; kişi vazgeçmemiş (tek istisna: `OPT_OUT_ACK` turu); ve AI turuysa AI kipi `ON`, hesapta AI açık, konuşma duraklatılmamış, tetikleyen tur hâlâ konuşmanın en yeni gelen turu.
- `deny{kod}` → gönderim yapılmaz, sonuç `FAILED{retriable:false, kod}` (`PAUSED | STALE | OPTED_OUT | SENDS_HALTED | AI_OFF | ACCOUNT_AI_OFF | CLOSED | NOT_PENDING`). 2 saniyede yanıt yok → gönderim yapılmaz, sonuç `FAILED{retriable:true, PERMIT_TIMEOUT}`.
- `pause-ai`, vazgeçme, `close`, hesapta AI'ın kapatılması (`set-account-ai`), `disable-ai` ve genel durdurma, ilgili `PENDING` AI turları için kanala `cancel-send` gönderir; kuyrukta bekleyen gönderim hemen düşer. Duraklatma yanıtı, geri dönüşü olmayan adımı zaten geçmiş turları listeler.
- Bu kural her kanal geçidinin sözleşme testindedir: "iptal, taşıma denemesinden önce gelirse sıfır gönderim" ve "izin reddedilirse sıfır gönderim".

**Devralma.** `aiPaused` tek bit değildir: `pausedBy`, `pausedAt`, `pauseReason` (`OPERATOR_REPLY | MANUAL | KEYWORD_HANDOFF | MODEL_HANDOFF | EXTERNAL_REPLY | LOOP_SUSPECTED | LLM_UNAVAILABLE`) saklanır ve denetim kaydına düşer. Operatör yanıtı önce duraklatır, sonra gönderir. **Yabancı yankı AI'ı duraklatır** (telefon kanallarında: işletme sahibi telefondan kendisi yazdıysa `EXTERNAL_REPLY`). E-postada yabancı yankı açılışta **görülmez** (§4.2 T20): işletme sahibi e-postada konsoldan yanıtlar ya da önce "Devral"a basar; bu sınır runbook'ta ve konsolda yazılıdır.

**Yeniden tetikleme (`aiGeneration`).** Duraklatılmışken ya da gönderimler durdurulmuşken gelen turun nedeni yazılıdır; `unanswered` sorgusu onu döndürmez ve ajanın o tetikleyici için denemesi zaten kapanmış olabilir. Engel kalktığında AI'ın yeniden konuşabilmesi için: konuşmanın bir `aiGeneration` sayacı vardır ve ajanın denemesi `(conversationId, triggerTurnId, aiGeneration)` ile tektir. `resume-ai`, `global-resume` ve `enable-ai`, satır kilidi altında şunu yapar: konuşmanın en yeni gelen turu yanıtsızsa, nedeni kaldırılan engelin kendisiyse (sırasıyla `PAUSED`, `SENDS_HALTED`, `AI_OFF`) ve tur en uzun yanıt gecikmesinden gençse — `noReplyReason` temizlenir, `aiGeneration` artar, `turn-received` yeniden yayınlanır. Operatörün kendi yanıtı varsa tur zaten yanıtlanmıştır ve AI onun üstüne yazmaz. Daha eski turlar ve `RESTORE_HOLD` nedeni kendiliğinden yeniden açılmaz; konsolda "insan bekliyor" listesinde kalır.

**AI kipi.** `ON | OFF | RESTORE_HOLD`. Sahibi konuşma servisidir (`settings` tablosu; `v2-control.aiMode` anahtarı onun yansımasıdır). `disable-ai` hemen etkilidir; `enable-ai` step-up ister. **KVKK kapısı:** AI, bir **müşteri** turunu ancak aydınlatma bağlantısı kayıtlıysa ve **KVKK aktarım işlerinin tamamlandığı beyanı** (`settings.kvkkTransferConfirmedAt`, operatörün tarihli onayı, `set-notice-settings` ile girilir; §10.4) varsa yanıtlar. Beyan yokken müşteriden gelen tur giriş anında `AUTOMATION_SUPPRESSED{KVKK_NOT_CONFIRMED}` ile saklanır ve operatörün dikkatine düşer; `ReplyPolicy` ve gönderim çiti de aynı koşulu arar (`KVKK_NOT_CONFIRMED`). Prob konuşmaları (karşı taraf prob hesabı) bu kapıdan muaftır: M1–M2 kabul testleri ve problar hukuki işler bitmeden koşar, gerçek müşteri trafiği ise bitmeden yanıtlanmaz. Kip `ON` değilken gelen turlar `AI_OFF` ya da `RESTORE_HOLD` nedeniyle saklanır; ajan kipi KV'den izler ve deneme çalıştırmaz. `RESTORE_HOLD`'u geri yükleme adımı kurar (§12.6). Operatör yanıtları kipten etkilenmez.

**Genel durdurma.** `global-stop` komutu `v2-control.sendsHalted` anahtarını yazar, bütün `PENDING` AI turları için `cancel-send` gönderir ve panoda görünür. Her kanal geçidi bu anahtarı geri dönüşü olmayan adımdan önce ayrıca okur. Kaldırmak (`global-resume`) step-up ister. Konsola ulaşılamıyorsa makinede `jeeta stop-all` komutu aynı işi `breakglass` kullanıcısıyla yapar (§6.3); NATS de yoksa posta konteynerini ve telefon birimini durdurur.

**AI bildirimi ve aydınlatma bağlantısı.** Bu ek tek yerde, burada eklenir; ajan yalnız yanıt metnini üretir. AI turuna — konuşmanın ilk AI yanıtında, 24 saatten uzun sessizlikten sonraki ilk yanıtta ve insandan AI'a dönüşteki ilk yanıtta — kısa bir Türkçe bildirim ("Bu yanıtı yapay zekâ asistanımız yazdı; dilerseniz bir yetkiliye aktarabilirim.") ve aydınlatma bağlantısı eklenir. Konuşmanın ilk giden mesajı operatörden çıkıyorsa yalnız aydınlatma bağlantısı eklenir. İki metin `settings`'tedir (`set-notice-settings`). Ajan, yanıtın sığması gereken uzunluğu `history` sorgusunun yanıtındaki `maxReplyLength` alanından alır (kanal sınırı eksi ek).

**Operatörün dikkati (`attention`).** "Operatöre düşer" diyen her kural aynı düzeneği kullanır: konuşmaya `attention {kind, code, since}` yazılır ve `attention-requested` olayı yayınlanır (yalnız kimlik ve kod; metin yok). Konsol bunu "insan bekliyor" listesinde gösterir; monitör aynı olayı tüketip hız sınırlı bir bildirim gönderir (§9.4). Operatör yanıtlayınca, konuşmayı kapatınca ya da "gördüm" deyince (`dismiss-attention`) kalkar. Türler: `HANDOFF`, `SUPPRESSED_INBOUND`, `SEND_FAILED`, `UNCONFIRMED`, `DELIVERY_FAILED`, `LOOP_SUSPECTED`, `EXTERNAL_REPLY`, `WEAK_IDENTITY`, `MEDIA_ONLY`, `MESSAGE_REQUEST`, `PAUSED_INBOUND`, `RATE_LIMITED`.

**Kişi birleştirme.** `merge-contact {weakContactId, strongAddress}` komutunu yalnız `phone` yayınlar (zayıf kimlik güçlüye yükseldiğinde, §7.5). O güçlü adresle kişi yoksa zayıf kişi yerinde yükseltilir. Varsa zayıf kişinin turları güçlü kişinin açık konuşmasına taşınır (kimlikler ve zaman damgaları korunur) ve zayıf kişi `mergedInto` ile kapanır.

**Kanal sözleşmesi** (v1 `channel-adapter.interface.ts`'in düzeltilmiş hâli; kesin tipler `contracts.md` içinde):

- Geçit kayıt defteri `(kanal, taşıma)` çiftiyle anahtarlanır. Bugün `EMAIL/smtp-imap`, `WHATSAPP/phone`, `INSTAGRAM/phone` vardır. Yarın `WHATSAPP/meta-cloud-api` eklenirse çekirdek değişmez.
- Yetenekler yük taşır: çekirdek `transport`'a değil yetenek tanımına bakar (`inbound: push|observe`, `messageIds: provider|synthetic`, `echoes`, `canInitiate`, `receipts`, `maxConcurrentSends`, `maxTextLength`, `maxSettleMs`). Bunu bir mimari test korur; v1'de yetenek bayrakları hiçbir kodca okunmuyordu.
- Geçit hiç fırlatmaz; sonuç `SENT | FAILED{retriable, code} | UNCONFIRMED`'dır.
- Her geçit uygulaması ortak **sözleşme test takımını** geçmek zorundadır: fırlatmaz; `turnId` ile tek satır, deneme anahtarıyla idempotent; yeni deneme aynı satırı kullanır; kararlı kimlik; yankı kimliği eşitliği; üç değerli sağlık; metni değiştirecekse reddeder; izin reddinde, izin zaman aşımında ve erken iptalde sıfır gönderim; her nihai durumda `send-settled`.

**Silme.** `erase-contact` komutu kişiyi, konuşmalarını ve turlarını siler, `erasure_log`'a içeriksiz bir kayıt ekler ve `contact-erased` yayınlar; `mail`, `phone` ve `agent` kendi kopyalarını siler ve `erasure-completed` ile bildirir (§10.4).

**Bus yüzeyi.** Komutlar: `propose-reply` ve `mark-waiting` (yalnız agent), `merge-contact` (yalnız phone), `operator-send`, `pause-ai`, `resume-ai`, `close`, `dismiss-attention`, `set-account-ai`, `set-notice-settings`, `clear-opt-out`, `enable-ai`, `disable-ai`, `global-stop`, `global-resume`, `erase-contact`. Sorgular: `list`, `get`, `history`, `accounts`, `settings`, `unanswered` (yalnız agent), `send-permit` (yalnız kanal servisleri). Olaylar: `turn-received`, `turn-ingested`, `turn-settled`, `ai-paused`, `ai-resumed`, `attention-requested`, `conversation-opened`, `conversation-closed`, `contact-opted-out`, `contact-erased`, `ai-mode-changed`, `sends-halted`, `sends-resumed`.

**Kalp atışı alanları.** `db`, `aiMode`, `sendsHalted`, `oldestPendingOutboundAgeMs`, `unconfirmedOutbound`, `oldestUnansweredInboundAgeMs`, `inboundPending{count, oldestAgeMs}`, `inboundWithoutReason` (B5 ihlali sayacı; sıfır olmalı), `pausedConversations`, `attentionOpen`, `consumerLag`.

### 7.4 `agent` — AI yanıtlayıcı

**Amaç.** Gelen tura yanıt verilip verilmeyeceğine ve ne yazılacağına karar vermek. Kararı konuşma servisine **öneri** olarak verir; gönderip göndermemeye son sözü konuşma servisi söyler.

**Sahip olduğu veri.** `agent_profiles`, `brand_profile`, `knowledge_docs` (tam metin arama tetikleyicisiyle), `reply_attempts`, `llm_usage`, `audit_log`, `jobs`, `outbox`, `consumed_events`, `processed_commands`.

**v1'den alınanlar.** Bunlar v1'de enjekte edilen sınıfın özel yöntemleridir ve Anthropic SDK tiplerine bağlıdır; kopyalanmaz, alan katmanına **saf işlev olarak çıkarılır** (kendi tur tipiyle). Sistem istemi kurucusu (14 parça; e-posta ile sohbet üslubu ayrımı, "asla uydurma" satırı — `conversation-ai-engine.service.ts:1868-1974`), geçmiş kurucusu (son 12 tur — `:1987-2026`), ret kodları (`ai-decline-reason.ts`), devir anahtar sözcüğü kapısı, marka bloğu oluşturucu (`brand-brain/brand-context.service.ts:35-69`), bilgi arama (Postgres tam metin; "tüm terimler VE" yerine sıralı VEYA), hesap düzeyinde arıza devre kesicisi (`anthropic.service.ts`). CRM, kredi, kota, MCP hattı, randevu araçları, `capture_lead_fields` **alınmaz**.

**Deneme (`ReplyAttempt`) ve kirası.** v1'in sunucu hattında kilit ve idempotentlik yoktu; olay yeniden teslim edildiğinde iki yanıt çıkabiliyordu.

- `(conversationId, triggerTurnId, aiGeneration)` benzersizdir; konuşma başına aynı anda en çok bir deneme çalışır, ikincisi sıraya girer (düşürülmez).
- Durumlar: `QUEUED → RUNNING ⇄ WAITING_LLM → PROPOSED → ACCEPTED → CLOSED{REPLIED | DECLINED{kod} | HANDOFF{neden} | FAILED{kod}}`. `PROPOSED`: karar verildi, konuşma servisinin hükmü bekleniyor. `ACCEPTED`: yanıt turu yazıldı, nihai gönderim sonucu (`turn-settled`) bekleniyor.
- Kira 150 saniyedir, bir çit sayacı (`epoch`) taşır ve deneme kapanana kadar — model çağrısı sürerken, `PROPOSED` ve `ACCEPTED` durumlarında da — 40 saniyede bir yenilenir. Yenileme başarısızsa süren model çağrısı iptal edilir ve sonucu atılır. Model çağrısının zaman aşımı (60 sn) ve SDK yeniden deneme sayısı (1) açıkça ayarlanır; en kötü durum 120 saniyedir ve kiradan kısadır.
- **Karar tek komutla iletilir.** `propose-reply` yükü `decision: REPLY{text} | DECLINE{code} | HANDOFF{reason}` taşır; `idempotencyKey = attemptId`, ayrıca `epoch`. Konuşma servisi daha düşük `epoch`'u reddeder; aynı anahtarı ikinci kez görürse saklanan hükmü döner. (Hüküm `processed_commands`'ta değil, önerinin kendi satırında — `reply_proposals` — tutulur; böylece aynı `attemptId` daha yüksek `epoch` ile geldiğinde yeniden değerlendirilebilir.) Hükümler: `ACCEPTED{turnId}`; `REJECTED{code}` (politika reddi — kodu tetikleyen tura konuşma servisi yazar); `RECORDED` (`DECLINE` ve `HANDOFF` için). `DECLINE`'da konuşma servisi tetikleyen tura `noReplyReason = DECLINE{kod}` yazar. `HANDOFF`'ta konuşmayı aynı satır kilidi altında o nedenle duraklatır (`MODEL_HANDOFF | KEYWORD_HANDOFF | LLM_UNAVAILABLE`), `ai-paused` yayınlar ve operatörün dikkatine sunar. Ajan `pause-ai` yayınlamaz.
- **Hüküm gelene kadar vazgeçilmez.** Zaman aşımında ajan aynı anahtar ve `epoch` ile, 2 saniyeden başlayan geri çekilmeyle 120 saniye yeniden dener; sonra uzlaştırıcı 60 saniyeden eski her `PROPOSED` denemeyi aynı anahtarla yeniden önerir. Üst süre gerekmez: bayatlamış öneriyi politika (`STALE`, `TOO_LATE`) reddeder.
- **Kira, önerilen tur nihai sonuca varana kadar tutulur** (`SENT`, `FAILED`, `UNCONFIRMED`) ya da öneri reddedilene kadar. Müşteri, AI yanıtı gönderilirken yeniden yazarsa ikinci deneme bekler ve geçmişinde ilk yanıtı görür. Geçmiş kurucusu `PENDING` ve `UNCONFIRMED` giden turları "gönderilmiş" sayar; yalnız `FAILED` olanları atar.
- Aynı kayıt denetim izidir: istem sürümü, model, araç çağrıları, karar ve hüküm, gecikme, jeton sayısı.

**Sessizliğin her zaman bir nedeni vardır.** v1'de altı sessiz yol vardı. v2'de yanıt üretilmeyen her deneme bir `DECLINE{kod}` ya da `HANDOFF{neden}` kararıyla kapanır ve karar konuşma servisine iletilir; neden, turun `noReplyReason` alanında görünür ve sayacı artar. Model çağrısından önceki kapılar da aynı yoldan kapanır: devir anahtar sözcüğü (`HANDOFF{KEYWORD_HANDOFF}`); tetikleyen tur artık konuşmanın en yeni gelen turu değil (`DECLINE{STALE}`, model çağrılmadan).

**Beklemenin de nedeni vardır.** Bir deneme 60 saniye içinde karara varamayacaksa ajan `v2.conversation.cmd.mark-waiting {triggerTurnId, attemptId, reason}` gönderir: `AWAITING_LLM` (sağlayıcı hatası) ya da `AGENT_BACKLOG` (sıra). Konsol bunu turun üstünde gösterir; B5 sayacı bu turu saymaz (§7.3).

**Model sağlayıcısı çöktüğünde.** Geçici sağlayıcı hatasında deneme `WAITING_LLM`'de açık kalır ve devre kesici izin verdikçe geri çekilmeyle yeniden denenir; birikmiş denemeler en eskiden başlayarak boşalır. Tetikleyen tur, kanalın en uzun yanıt gecikmesini (e-posta 4 saat, WhatsApp ve Instagram 1 saat; §7.3) aşınca deneme `HANDOFF{LLM_UNAVAILABLE}` kararıyla kapanır (sırada beklerken aşılırsa da aynı kararla): konuşma duraklar, operatörün dikkatine sunulur. Devre kesici açıkken iki dakikada bir en küçük model çağrısı sağlığı yoklar. Pano, taşıma probu yeşilken bile "AI devre dışı" der.

**AI kipi.** Ajan `v2-control.aiMode` anahtarını izler; kip `ON` değilken deneme çalıştırmaz. Kipin sahibi konuşma servisidir (§7.3).

**Uzlaştırıcı.** Yalnız aldığı olaylara güvenmez. Açılışta ve 60 saniyede bir: (1) `v2.conversation.q.unanswered` ile AI'ın tetiklendiği, yanıtsız ve nedensiz turları çeker — denemesi olmayan tur için deneme açar (kaybolan olay); kapanmış denemesi olan tur için **yeni deneme açmaz**, o denemenin kararını aynı anahtarla yeniden iletir; (2) 60 saniyeden eski `PROPOSED` denemeleri yeniden önerir; (3) `ACCEPTED` denemelerin turunu sorar ve tur nihai durumdaysa denemeyi kapatır.

**Model isteği.** Her zaman kullanıcı turuyla biter; `stop_reason` okunur (`max_tokens`, `refusal`). Model kimliği yapılandırmadan gelir; koda gömülmez. (v1'in varsayılanı Haiku 4.5 için emeklilik duyurusu "15 Ekim 2026'dan önce değil" diyor; plan, güncel model ve fiyatı uygulama anında `claude-api` becerisinden doğrular.)

**Tek araç:** `request_human_handoff`. Model bu aracı çağırırsa karar `HANDOFF{MODEL_HANDOFF}` olur.

**İstem enjeksiyonuna karşı.** Müşteri metni istemde veri olarak işaretlenir; model çıktısı yalnız "yanıt metni / devir / sessiz kal" kararına indirgenir; ajan hiçbir araçla telefon ya da posta üzerinde serbest eylem yapamaz. Yanıtın gideceği adresi ajan seçmez; o adres kanal servisince kanıtlanmıştır (§7.2).

**Yanıt içeriği kuralları** (sistem isteminde ve çıktı denetiminde): yanıt sorulan konuda kalır, **tanıtım ya da kampanya eklemez** (§10.4); bilmediğini uydurmaz, insana devreder. AI bildirimini ve aydınlatma bağlantısını ajan eklemez; konuşma servisi ekler (§7.3).

**Prob turları iki derinliktedir.** `transport` derinliğinde LLM çağrılmaz; belirlenimci yanıtlayıcı probun tur kimliğini geri yazar (`PROBE-ACK <run>`). `full` derinliğinde gerçek model, tohumlanmış bir bilgi belgesindeki bilinen cümleyi içeren yanıt vermek zorundadır. Bir konuşmanın prob olup olmadığı **hesap rolünden** türetilir (karşı taraf yapılandırılmış prob adresi/numarası/kullanıcı adı mı), mesajdaki bir bayraktan değil. Prob konuşmaları müşteri sayaçlarına ve sınırlarına girmez; telefon servisinin kendi tavanına girer.

**Bus yüzeyi.** Komutlar: `update-profile`, `upsert-knowledge-doc`, `delete-knowledge-doc`. Sorgular: `profile`, `knowledge`, `attempts`. Olaylar: `reply-decided` (yalnız denetim; karar yolu `propose-reply` komutudur), `erasure-completed`.

**Kalp atışı alanları.** `db`, `aiMode`, `llm.lastSuccessAgeMs`, `llm.breaker` (`closed | open | half-open`), `llm.lastErrorCode`, `attemptsInFlight`, `attemptsWaitingLlm`, `attemptsProposed{count, oldestAgeMs}`, `oldestUnansweredAgeMs`, `declines5m` (koda göre), `reconcileLastOkAgeMs`.

### 7.5 `phone` — telefon kullanımı (WhatsApp ve Instagram kanalı)

**Amaç.** Makineye USB ile bağlı Android telefonun sahibi olmak; telefondaki WhatsApp Business ve Instagram uygulamalarını birer kanal geçidi olarak sunmak; prob hesaplarının adımlarını yürütmek; cihazın durumunu her saniye yayınlamak.

**v1'den fark.** v1'de sunucu telefona hiç ulaşmıyordu: komutlar Postgres'te kuyruklanıyor, masaüstündeki Electron köprüsü 2 saniyede bir çekip çalıştırıyordu; dokuz ham komut vardı, WhatsApp'ı ya da Instagram'ı bilen, gelen mesaj okuyan, "gönder"e basan, takılan telefonu kurtaran hiçbir şey yoktu. v2'de kuyruk, talep, köprü, API anahtarı ve Electron kalkar; doğrulama ve yürütme tek süreçte, telefon servisinin içindedir.

**v1'den taşınanlar** (kopya): komut doğrulayıcı (`backend/src/modules/marketing/devices/device-commands.ts`), arayüz dökümü ayrıştırıcı (`desktop/src/ui-dump.ts` — paket adı, tam kaynak kimliği, sınırlar, durum bayrakları, hiyerarşi ve kısaltılmamış metin eklenerek; v1 hâli etiketi 120 karakterde kesiyor ve 80 öğe tutuyor), adb sarmalayıcı (`desktop/src/adb.ts`, adaptör olarak; `ui-dump` ile birlikte taşınır).

**Sahip olduğu veri.** `devices`, `app_accounts` (cihaz, paket, Android kullanıcısı, kanal, rol `BUSINESS|PROBE`, kimlik), `threads` (kararlı konuşma anahtarı, güçlü kimlik, filigran), `thread_tombstones` (silinen kişilerin içeriksiz filigranı), `observed_messages` (gözlem defteri), `intents`, `action_journal`, `evidence` (dosya başvuruları), `validated_app_versions`, `audit_log`, `jobs`, `outbox`, `consumed_events`, `processed_commands`.

**Risk kabul kapısı.** `v2-control.metaRiskAccepted` anahtarı yokken telefon servisi yalnız cihazın canlılığını izler: telefon kanalları kapalıdır, bildirimlerden tur yayınlanmaz ve Meta uygulamalarına dokunan hiçbir akış (cihaz deneyleri dahil) çalışmaz (§10.3).

#### adb çağrıları

- Tek bir alıntılama kuralı vardır: metin taşıyan her komut `adb exec-out` ile ve **ham argüman dizisiyle** çağrılır; kaçışlamayı adb yapar (sözleşme testi bunu kanıtlar; kanıtlanmazsa adaptör kendisi alıntılar). `adb shell` argümanları kaçışlamaz, cihazdaki kabuk onları yeniden ayrıştırır; metin taşıyan komutlarda `shell` yasaktır. v2'de yanıt metnini bir model, müşterinin yazdığından üretir; bu kural olmadan o metin iş telefonunda komut olarak çalışabilirdi. Sözleşme testi, kabuk üst karakterleri (`;`, `'`, `$( )`, `&`) içeren bir metnin cihaza **birebir aynı baytlarla** ulaştığını doğrular. v1'in adb sarmalayıcısı bu düzeltme yapılmadan kopyalanmaz.
- `exec-out` cihazdaki komutun çıkış kodunu taşımaz. Hiçbir sonuç çıkış koduyla değerlendirilmez; her komutun olumlu bir başarı işareti vardır (`dumpsys notification`: `Current Notification Manager state` başlık satırı; `am start -W`: `Status: ok`). İşaret yoksa komut başarısızdır: bozuk bir bildirim dökümü "mesaj yok" değil, "okunamadı" demektir.

#### Otomasyon yığını

| Katman | Seçim | Neden |
|---|---|---|
| Arayüz sürme (birincil) | Appium 3 + `appium-uiautomator2-driver`, Node'dan WebdriverIO ile; Appium ana makinede, 127.0.0.1'de | Node istemcisi olan, bakımı süren, klavye kullanmadan tam Unicode yazabilen (`ACTION_SET_TEXT`) tek seçenek. |
| Arayüz sürme (yedek) | ham adb: `uiautomator dump` + `input tap` + ADBKeyboard (`ADB_INPUT_B64`) | Appium kilitlenirse çalışmaya devam eder. |
| Gelen mesaj | `dumpsys notification --noredact` saniyede bir, paket ailesi başına tek çağrı | Telefona hiçbir şey kurmadan gönderen, metin ve zaman okunur; arayüze dokunulmaz, okundu bilgisi gitmez. |
| Uzlaştırma | sohbet ekranından konuşma kuyruğunu okuma | Bildirimin kaçırdığını yakalar. |
| Gönderim | WhatsApp: `am start … -d "https://wa.me/<numara>?text=<metin>" -p com.whatsapp.w4b` + Gönder'e dokunma. Instagram: gelen kutusundaki satırdan sohbeti açma + yazı alanına `setValue` + Gönder | Metin WhatsApp'ta niyetle gelir, klavye yoktur. Her yol bir Gönder dokunuşu ister. |

Android aynı anda tek bir UiAutomation istemcisine izin verir. **Geçiş kuralı:** yedek yola geçmeden önce cihazdaki Appium sunucu paketleri zorla durdurulur (`io.appium.uiautomator2.server` ve `.test`), dökümün çalıştığı doğrulanır, sonra devam edilir. Akışın ortasında geçiş ancak günlükteki son işlenmiş adım `TAP_INTENDED`'dan **önceyse** kaldığı yerden sürer; değilse konuşma kuyruğu okunur ve sonuç `SENT` ya da `UNCONFIRMED` olarak kapanır. ADBKeyboard yalnız yedek yolda etkinleştirilir; akışın `finally` bloğu ve yeniden başlangıç kurtarması `ime reset` çalıştırır. Appium'a dönüş, art arda sağlıklı oturum kurulabildikten sonra (histerezisle) yapılır. Bildirim yoklaması UiAutomation kullanmaz; ikisiyle de yan yana ve **cihaz kirasının dışında** çalışır.

Reddedilenler: Maestro (Unicode yazamıyor), openatx uiautomator2 (Python), kendi Erişilebilirlik Servisi uygulamamız (Kotlin kod tabanı, Android 15+ kısıtlı ayarlar).

**Bildirim dökümü mesaj içeriğini vermezse** (cihaz deneyi, aşağıda) sırasıyla: (1) kendi bildirim dinleyici uygulamamız (`NotificationSource` portunun ikinci adaptörü; adb ile kurulan uygulamaya dinleyici izni verilebiliyorsa); (2) o da olmazsa sohbet listesinin kira altında 15 saniyede bir yoklanması — bu durumda B4 hedefi "≤ 20 sn" olarak gevşetilir ve okundu bilgisi yan etkisi kabul edilip günlüğe yazılır. Hangi dalın geçerli olduğu plan 05'teki cihaz deneyleriyle kararlaştırılır ve plan 11 o karara göre uygulanır.

#### Gelen mesaj

**Bildirim yetkili kaynaktır.** Bildirim okuyucu her saniye dökümü ayrıştırır, kaydı **tam `(paket, Android kullanıcısı)` çiftine** göre yönlendirir (dökümün paket süzgeci alt dizi eşlemesi gibi davranır: `com.whatsapp`, `com.whatsapp.w4b`'yi de döndürebilir; 2. deney doğrular) ve gözlem defterine yazar; yeni gözlem `im-inbound-observed` olarak yayınlanır. Bunun için cihaz kirası alınmaz, sohbet açılmaz. Her `(paket, kullanıcı)` çifti tam bir hesap rolüne aittir; hiçbir çifte uymayan kayıt atılır ve sayılır.

**Uzlaştırma** (sohbeti açıp konuşma kuyruğunu okumak) yalnız şu tetikleyicilerle yapılır: tam 1.024 karakterlik metin (kesilmiş olabilir); medya yer tutucusu; `android.messages` 25 girdiyle dolmuşsa ya da en eski girdisi defterdeki son satıra eklenmiyorsa (boşluk); görülmeden kaybolan bildirim; yalnız zayıf kimlik bilinen konuşma; ve 5 dakikalık süpürme. Ayrıca iş hesabının sohbetini açan **her akışın son adımı** kuyruğu yeniden okumaktır (sohbet açıkken gelen mesaj bildirim üretmez). Uzlaştırma okundu bilgisi gönderir ve bildirimi siler; bu günlüğe yazılır. Süpürme, okunmamış rozetine değil, sohbet listesindeki satırın son mesaj önizlemesi ve zamanının defterdeki son satırla **farkına** bakar (başka bir cihazdan okunmuş mesaj rozet bırakmaz).

| Bilinen kayıp | Karşılık |
|---|---|
| Sohbet ekranda açıksa bildirim gelmez | Her akışın sonunda kuyruk yeniden okunur ve ana ekrana dönülür; iş sohbeti açık bırakılmaz |
| Sessize alınmış sohbet bildirim vermeyebilir | Sessize alınmış iş sohbeti bir alarm durumudur (`P2`); uygulamanın sohbet listesindeki sessiz simgesi kayıtlı dökümden tanınabiliyorsa denetlenir, tanınamıyorsa (Instagram'da olabilir) kurulum runbook'u "hiçbir sohbeti sessize alma" kuralını koyar ve denetim yapılmaz |
| İki yoklama arasında silinen bildirim | 5 dakikalık süpürme |
| En çok 25 mesaj, mesaj başına 1.024 karakter | Yukarıdaki uzlaştırma tetikleyicileri |
| Özet (grup) bildirimi | Yok sayılır; çocuk kayıtlar okunur |

**Gözlem türü.** Her gözlemin türü vardır: `TEXT | MEDIA{tür, açıklama?} | EDIT{hedef} | DELETE{hedef} | REACTION | CALL | SYSTEM`. Yalnız `TEXT` ve açıklamalı `MEDIA` otomasyona uygun tur doğurur. Açıklamasız medya operatöre devredilir (kayıtlı nedenle). `EDIT` hedef satırı günceller, AI'ı uyandırmaz; `DELETE` satırı mezar taşı yapar; `REACTION`, `CALL` ve `SYSTEM` yalnız günlüğe yazılır. Göndereni boş ya da hesabın kendisi olan mesaj giden mesajdır ve yankı eşleştirmesine gider.

**Grup konuşmaları asla otomasyona girmez.** `android.isGroupConversation` doğruysa ya da sohbet başlığı katılımcı sayısı gösteriyorsa gözlem `automation: suppressed (GROUP_THREAD)` olarak yalnız günlüğe yazılır; gruba gönderim geçitçe reddedilir. Yayın listeleri, topluluklar, kanallar ve durumlar tümüyle yok sayılır.

**Gözlem defteri ve eşleştirme.** Telefondaki mesajların sağlayıcı kimliği yoktur. Her gözlem saf bir işlevle deftere karşı sınanır; eşleşme yoksa yeni satır açılır ve ona kalıcı bir `messageKey` verilir — konuşma servisine giden `externalMessageId` budur. Eşleştirme kuralı:

- Konuşma, **kararlı bir konuşma anahtarıyla** tutulur (bildirimdeki kısayol/konuşma kimliği, sohbet başlığındaki numara ya da Instagram konuşma kimliği); asla yalnız görünen adla tutulmaz.
- Sıra numarası **çapadan** sayılır: çapa, o konuşmada defterle eşleşmiş son mesajdır. (Bildirim yalnız son okunmamışları, ekran dünkü özdeş "Merhaba"yı da gösterir; mutlak sayım tutmaz.)
- Zaman, pencereyle eşleşir: ekrandaki dakika etiketi ± 1 dakika, cihazın saat diliminde, tarih ayraçları ayrıştırılarak.
- Metin, taraflardan biri kesilmişse (≥ 1.024 karakter ya da "devamını oku" düğümü) kısa olanın uzunluğunda önek eşitliğiyle karşılaştırılır; satır görülen en uzun metni tutar. Biçim işaretleri normalleştirmede atılır.
- Konuşma başına bir **filigran** vardır (eşleşmiş son balon); filigranda ya da öncesinde kalan balon hiçbir zaman yeni değildir.
- Defter, konuşma turları saklandığı sürece saklanır (yalnız ekran görüntüleri ve eylem günlüğü 30 günde silinir). Defter silinseydi, 35 günlük bir müşteri mesajı yeniden "yeni" görünür ve AI ona yanıt verirdi. Silme talebinde de aynı tuzak vardır: kişinin satırları silinir, ama konuşma başına içeriksiz bir filigran mezar taşı kalır (§10.4).
- **İlk eşitleme ve yeniden kurulum.** Filigranı olmayan bir konuşmanın ilk okunuşunda ve uygulama yeniden kurulduktan/oturum yeniden açıldıktan sonra gözlemler `automation: suppressed (FIRST_SYNC)` olarak kaydedilir (e-postanın ilk çalıştırma kuralıyla aynı). Yedekten dönüşte defter, diğer veritabanlarıyla aynı tutarlı anlık görüntüden gelir; aradaki mesajlar yeniden gözlenir ve konuşma servisi onları `RESTORE_HOLD` nedeniyle otomasyonsuz alır (§12.6).

Kendi gönderimlerimiz deftere **Gönder'e dokunulmadan önce** yazılır (tur kimliğiyle, beklenen giden gözlem olarak). Sonradan ekranda görülen giden balon bu satırla eşleşir ve yankı sayılmaz. Defterde karşılığı olmayan giden balon **yabancı yankıdır** → `im-echo-observed` → konuşma duraklar. İki istisna: (1) WhatsApp Business'ın kendi otomatik mesajları (karşılama, "dışarıdayım") kurulumda kapatılır (`doctor` denetler); açık bırakılırsa metinleri kaydedilir ve eşleşen balonlar `APP_AUTOMATION` sayılır; (2) kendi `TAP_INTENDED` adımımızdan sonraki ilk saniyelerde görülen eşleşmemiş giden balon, yankı ilan edilmeden önce ikinci bir uzlaştırmaya bırakılır.

**Karşı tarafın kimliği.**

- **WhatsApp yalnız E.164 numaraya gönderir.** Bildirim numarayı vermiyorsa (kayıtlı kişi), ilk uzlaştırma sohbetin kişi bilgisi ekranından numarayı okur; o zamana kadar — ve kişi bilgisi ekranı numarayı hiç göstermiyorsa süresiz — konuşma yalnız insana açıktır (`WEAK_IDENTITY`). Görünen ad benzersiz değildir: iki "Ahmet" aynı başlık denetiminden geçer ve mesaj yanlış kişiye gider. **Alıcı kanıtı:** sohbetin aynı akışta `wa.me/<E.164>` bağlantısıyla açılmış olması ve "WhatsApp'ta değil" diyaloğunun çıkmaması; bir kişiye ilk gönderimde ayrıca kişi bilgisi ekranındaki numara E.164 ile eşleştirilir ve o andaki başlık kaydedilir. Sonraki gönderimlerde başlık kayıtlı başlıktan farklıysa kişi bilgisi ekranı yeniden okunur. Görünen ad hiçbir zaman kimlik kanıtı sayılmaz.
- **Instagram yanıtı, gelen mesajı taşıyan gelen kutusu satırından açılan sohbete yazılır.** `ig.me` bağlantısı yalnız aynı akışta sohbet ya da profil başlığından doğrulanmış kullanıcı adıyla kullanılır. "Mesaj isteği" ekranı ayrı bir ekran sınıfıdır; kabulü operatör onayı ister (`accept-message-request`; istek operatörün dikkatine `MESSAGE_REQUEST` türüyle sunulur). İsteğin ilk mesajını kabulden sonra operatör yanıtlar; sonraki mesajlar olağan akışa girer.
- Zayıf kimlik güçlüye yükseldiğinde telefon servisi `v2.conversation.cmd.merge-contact` gönderir (§7.3). Görünen adı çakışan iki güçlü kimlik asla kendiliğinden birleştirilmez.

**Prob turunu tanıma.** Telefonda bir mesaj ancak şu ikisi birden sağlanırsa probdur: gönderenin güçlü kimliği yapılandırılmış prob hesabına eşit **ve** metin, monitörün verdiği, daha önce kullanılmamış bir işaret taşıyor (`PRB:<run>.<derinlik>.<imza>`). Telefon servisi anahtar tutmaz: işareti, monitörün `probe-send` komutuyla kendisine verdiği ve henüz tüketilmemiş işaretlerle eşleştirir. Prob hesabından gelen işaretsiz mesaj yok sayılır ve alarm üretir.

#### Gönderim: niyet, kira, günlük, kanıt

- Her gönderim bir **niyettir**; niyet `turnId` ile tektir, komutun `idempotencyKey`'i `<turnId>:<attemptNo>`'dur (§6.3). Durumlar: `QUEUED → RUNNING → VERIFYING → SENT | UNCONFIRMED | FAILED`. Süre sonu (5 dakika) yalnız `QUEUED` durumunda geçerlidir (`FAILED{retriable:true, INTENT_EXPIRED}`); `RUNNING` bir niyet süre dolduğu için başarısız olmaz. Konuşma servisinin yeni denemesi (`attemptNo + 1`) yalnız `FAILED{retriable:true}` niyeti yeniden `QUEUED` yapar; `SENT`, `UNCONFIRMED`, `FAILED{retriable:false}` ya da mezar taşlı niyet yeniden açılmaz. Duraklatma ve `cancel-send` yalnız `QUEUED` niyeti düşürür ve nihai durumu döner. **Telefon turunu yalnız telefon servisi sonuçlandırır.**
- Tek ekran = **tek cihaz kirası**. Öncelik: operatörün elle girdisi > kurtarma (yalnız adım sınırlarında araya girer) > müşteri yanıtı > uzlaştırma > K2 denetimi > prob. Tutma süresi sınırlıdır: prob 30 sn, yanıt akışı 120 sn (`VERIFYING` beklemesi kirayı yeniler), uzlaştırma 30 sn, kurtarma 180 sn, K2 denetimi 15 sn, operatör oturumu 5 dk (yenilemeyle, konsolda uyarıyla). Kira her akışın sonunda bırakılır.
- **Çit jetonunu adaptör denetler.** Cihazı değiştiren her adaptör çağrısı (`am start`, dokunma, `setValue`, tuş, zorla durdurma, klavye) kira jetonunu alır ve jeton güncel değilse reddeder; akışlar, kira süresi dolunca tetiklenen bir iptal sinyali altında çalışır. Bu olmadan: akış A bir Appium çağrısında takılır, kirası düşer, akış B başka müşterinin sohbetini açar, A'nın bekleyen `setValue`'su iner ve A'nın metni B'nin müşterisine gider.
- **Akış** belirlenimcidir ve her adımın son koşulu vardır:
  1. Uyandır (`KEYCODE_WAKEUP`), uyanık olduğunu doğrula; uygulama sürümünü oku. Sürüm doğrulanmamışsa ve karşı taraf yapılandırılmış prob hesabı değilse dur (`UNVALIDATED_APP_VERSION`); prob hesabıysa devam et (kanarya kipi, aşağıda).
  2. Sohbeti aç; ekran sınıfını doğrula; **açılan sohbet beklenen alıcının mı** (güçlü kimlikle: WhatsApp'ta yukarıdaki alıcı kanıtı, Instagram'da gelen kutusu satırı ya da doğrulanmış kullanıcı adı).
  3. Konuşma kuyruğunu oku ve çapayı kaydet. Yalnız AI turunda: tetikleyici turdan daha yeni bir gelen mesaj varsa dur (`STALE`). Operatör turu bu nedenle durmaz.
  4. WhatsApp'ta metin bağlantıyla gelmiştir: **yazı alanındaki taslak gövdeyle birebir aynı mı**; değilse alan temizlenir ve niyet `FAILED{retriable:false, TEXT_MISMATCH}` kapanır (hiçbir şey gönderilmedi).
  5. **Gönderim çiti:** `v2.conversation.q.send-permit` (§7.3). İzin reddedilirse ya da 2 saniyede gelmezse yazı alanı temizlenir, ana ekrana dönülür ve niyet `FAILED` kapanır (ret: `retriable:false`; zaman aşımı: `retriable:true, PERMIT_TIMEOUT`). Genel durdurma anahtarı da burada okunur. İzin ile bir sonraki adım arasında 5 saniyeden fazla geçerse izin yeniden sorulur.
  6. `TAP_INTENDED` adımını ve beklenen giden gözlemi **veritabanına işle** (işlenemezse devam etme). Bundan sonrası geri dönüşü olmayan bölümdür.
  7. Instagram'da metni yaz (`setValue`). **Yazma, çitten ve `TAP_INTENDED`'dan sonra yapılır:** uygulama yazılan metni kendiliğinden gönderebilir (Appium sondaki satır sonunu Enter'a çevirebilir), bu yüzden metin girmek geri dönüşü olmayan bölümün parçasıdır. Yazı alanındaki metin gövdeyle birebir aynı değilse alan temizlenir ve kuyruk okunur: çapanın altında yeni giden balon yoksa `FAILED{retriable:false, TEXT_MISMATCH}`, varsa `SENT`, okunamıyorsa `UNCONFIRMED`.
  8. Gönder'e dokun.
  9. Doğrula: çapanın **altında** yeni bir giden balon var mı ve sunucuya ulaşmış mı (WhatsApp'ta en az tek tik, Instagram'da "Gönderildi"). Saat simgeli balon (cihazda kuyrukta) 60 saniye `VERIFYING` kalır, sonra `UNCONFIRMED{QUEUED_ON_DEVICE}`.
  10. Kanıtı kaydet, kuyruğu son kez oku, ana ekrana dön, kirayı bırak.
  
  Model yalnız metni verir; gezinmeyi model yapmaz.
- **En çok bir kez.** `TAP_INTENDED` işlendikten sonraki **her** kesinti (süreç ölümü, USB kopması, adb hatası, Appium çökmesi, kiranın alınması) niyeti `UNCONFIRMED` yapar; niyet yeniden çalıştırılmaz (tek istisna, 7. adımdaki doğrulanmış metin uyuşmazlığıdır). Baştan deneme yalnız son işlenmiş adım `TAP_INTENDED`'dan önceyse yapılır. Kurtarma bir balonu ancak çapanın altındaysa ve çapanın altındaki özdeş giden metin sayısı defterdekinden fazlaysa bu niyetin sayar. v1'in "2 dakika sonra talebi kuyruğa geri koy" davranışı gerçek müşteriye çift mesaj demektir; taşınmaz. Kanıt yazılamazsa sonuç değişmez: Gönder'e dokunulduktan sonra sonucu yalnız balon doğrulaması belirler.
- Metin sadakati yasası: geçit, metni birebir yazamayacaksa değiştirip göndermez, `FAILED{retriable:false}` döner.
- **Bağımsız tavan.** Konuşma servisinin sınırlarından ayrı olarak telefon servisi uygulama başına saatte 60, günde 400 gönderimden fazlasına dokunmaz (problar dahil; `TAP_INTENDED` sayılır).
- **Kanıt.** Her gönderimin ekran görüntüsü (sohbet bölmesine kırpılmış) ve sayfa kaynağı makinede, özel dizinde saklanır (30 gün, 10 GB kota, eskiden başlayarak silinir), günlükte ilgili tura bağlanır. Makineden çıkmaz, hiçbir bulut kovasına yazılmaz, hiçbir konteynere bağlanmaz. Konsol kanıtı `v2.phone.q.evidence` sorgusuyla, en çok 400 KB'lık küçültülmüş bir görüntü olarak alır; her okuma denetim kaydına düşer. **Depo herkese açıktır:** gerçek ekran görüntüsü, arayüz dökümü ya da prob mesajı test verisi olarak işlenmez; test verileri arındırılmış ya da sentetiktir.

#### Sürücüler, diyaloglar ve sürüm kapısı

Her uygulama için bir sürücü: ekran sınıflandırıcı (ana ekran, sohbet listesi, sohbet, mesaj isteği, giriş ekranı, ayarlar/bağlı cihazlar/hesap ekranı, sistem diyaloğu, güncelleme istemi, kısıtlama ekranı), seçici zincirleri (kaynak kimliği → içerik açıklaması → metin → yapısal/geometrik; sırayla denenir), konuşma kuyruğu ayrıştırıcısı, akışlar. Seçiciler veri olarak tutulur.

- **Ekran sınıflandırıcı ve kısıtlama algılayıcı yalnız sistem ve uygulama çerçevesi düğümlerine bakar**, mesaj listesi kabının içindeki düğümlere asla bakmaz. Aksi hâlde "Hesabınız geçici olarak kısıtlandı" yazan bir müşteri mesajı kanalı herkes için durdururdu. Her kural, aynı metnin bir balonun içinde geçtiği kayıtlı dökümlerde de doğru sonuç vermek zorundadır.
- **Diyalog politikası** veri olarak, uygulama sürümü başına tutulur: bilinen diyaloğun tam bir izinli eylemi vardır ("Uygulama yanıt vermiyor": bir kez "Bekle", sonra "Kapat" + yeniden başlat; "Giriş bilgilerini kaydet": "Şimdi değil"). Bilinmeyen diyalogda bir kez GERİ; sürerse kanal yalnız-insan kipine geçer ve ekran görüntüsüyle `P2` üretilir. **Sınıflandırılmamış bir diyalogda otomasyon hiçbir düğmeye dokunmaz.** Onay isteyen güvenlik diyaloğu (başka bir anahtar için USB hata ayıklama, hesap/oturum istemi) hemen `P1` üretir ve hiçbir şeye dokunulmaz.
- Sürücü, ekran sınıfı ayarlar, bağlı cihazlar ya da hesap ekranıyken dokunmayı reddeder; operatörün elle girdisi de yalnız izinli ekran sınıflarında (sohbet listesi, sohbet, sistem diyaloğu) çalışır.
- **Kısıtlama ekranı** ("daha sonra tekrar deneyin", geçici engel, oturum kapatıldı, doğrulama isteniyor) görüldüğünde o kanal durdurulur ve `P1` üretilir. Durdurma **en az 24 saat** sürer ve yalnız operatörün gerekçeli komutuyla (`set-mode`, gerekçe zorunlu) kalkar; kendiliğinden kalkmaz, otomatik yeniden deneme ya da itiraz yoktur. Oturum kapanması önce edilgen yoldan fark edilir (aynı bildirim dökümündeki "oturum kapatıldı" bildirimi, ya da herhangi bir akıştaki sınıflandırıcı sonucu); etkin denetim yalnız 30 dakikadır hiçbir akış uygulamaya dokunmadıysa, müşteri trafiğinden düşük öncelikle yapılır.

Cihaz dili İngilizce'ye sabitlenir (kısıtlama metinleri de bu dilde kaydedilir); dört uygulamanın otomatik güncellemesi kapatılır. **Sürüm kapısı:**

- Sürüm 60 saniyede bir ve **her akışın başında** okunur; uyuşmazlık ilk değiştirici adımdan önce akışı durdurur.
- Doğrulanmamış sürümde kanal **kanarya kipindedir**: otomasyon yalnız prob ↔ iş hesabı turlarını gönderebilir; müşteriye her gönderim reddedilir (`UNVALIDATED_APP_VERSION`), konsoldan operatör gönderimi de reddedilir — operatör telefondan elle yanıtlar. Uzlaştırma yalnız gözlem kipinde çalışır: gözlemler günlüğe yazılır, yankı duraklatması üretmez.
- Bir sürüm, kanarya geçince ve arındırılmış test verileri eklenince doğrulanmış sayılır: ilk kurulumda en az 3 dakika arayla 100 prob turu, sonraki her güncellemede 20 tur; ölçüt ≥ %99 başarı ve sıfır yanlış gönderim. Kanarya trafiği telefon servisinin tavanına sayılır.
- Prob uygulamasının (`com.whatsapp`, `com.instagram.lite`) sürüm değişimi iş kanalını kanarya kipine sokmaz: yalnız o kanalın probu `unknown` olur ve prob tarafı 20 başarılı turla yeniden doğrulanır. Aynı paket iki rolde çalışıyorsa (Instagram Lite tutmayınca iş profilindeki ikinci Instagram kopyası), doğrulama rol başına ayrı tutulur: anahtar `(paket, sürüm, rol)`'dür.
- Perakende Android'de uygulama sürümü geri alınamaz. Güncelleme, **gözetimli haftalık pencerede** yapılır.

#### Prob hesapları

| Kanal | İş hesabı | Prob hesabı | Not |
|---|---|---|---|
| WhatsApp | WhatsApp Business (`com.whatsapp.w4b`), iş numarası | WhatsApp (`com.whatsapp`), ikinci numara (çift SIM ya da SIM + eSIM; prob SIM'i etkin kalmalı) | İki ayrı uygulama, iki süreç, ikisi de bildirim verir; hesap değiştirme yok |
| Instagram | Instagram (`com.instagram.android`) | Instagram Lite (`com.instagram.lite`) | Cihaz deneyinde doğrulanacak; tutmazsa iş profili/çift uygulama kopyası, o da tutmazsa aynı USB çoklayıcıda ikinci ucuz telefon |

Uygulama hesapları (iş ve prob) konsoldan değil, makinedeki `jeeta-phone account add|remove` komutuyla tanımlanır: hesap, telefonda elle açılmış bir oturuma karşılık gelir.

Uygulama içi hesap değiştirme her iki kanalda da reddedildi: iş gelen kutusunu keser ve yanlış hesaptan müşteriye yazma riski taşır. Prob, yanıtı **kendi bildiriminden** doğrular; arayüze yalnız göndermek için dokunur. Aynı telefondaki iki hesabı Meta'nın ilişkilendirmesi mümkündür; etkisi bilinmiyor ve risk listesindedir.

#### Cihazda doğrulanacaklar

Aşağıdakiler ancak gerçek telefonda deneyle kesinleşir; sürücüler bu deneylerin sonuçları üzerine yazılır. Geçme ölçütleri `docs/reports/v2-reference/research/android-messaging-automation.md` §6 ve `android-24x7-ops.md` §6'dadır.

**Kim, ne zaman.** Plan 05 yalnız 1–6. ve 9. deneyleri yapar; bunun için ürün koduna girmeyen, tek kullanımlık betikler kullanır (Appium birimi plan 05'te kurulur). 8. deney (yedek yol tatbikatı) plan 11'in kabul testidir: önce emülatörde sahte mesajlaşma ekranıyla, sonra plan 12 ve 13'te gerçek uygulamada. 7. deney (kanarya) plan 12 ve 13'ün kabul testidir. **Meta uygulamalarına dokunan her deney (2–6) risk kabul kaydından sonra yapılır** (§10.3); sahip kabulü ertelerse bu deneyler plan 11'in başına kayar ve M1 onlarsız tamamlanır.

1. Bildirim yoklaması saniyede bir çalışınca süre (p95 ≤ 400 ms) ve yan etki.
2. Bildirim dökümünde mesaj metni, zamanı ve kararlı konuşma kimliği hangi alanda; düzenleme, silme, tepki, cevapsız arama, sesli not ve grup mesajı nasıl görünüyor.
3. Sohbet açıkken ve sessizdeyken bildirim davranışı.
4. `wa.me` bağlantısının `-p com.whatsapp.w4b` ile iş uygulamasında açılması ve Türkçe + emoji metnin yazı alanına birebir gelmesi.
5. `setValue`'nun yazı alanlarında Gönder düğmesini etkinleştirmesi; yazı alanlarının en uzun metin sınırı.
6. Instagram Lite'ın sürülebilirliği.
7. Kanarya: kanal başına 100 prob turu, ≥ %99 başarı (plan 12 ve 13).
8. Yedek yol tatbikatı (plan 11; sonra 12 ve 13): gönderim ortasında Appium öldürülünce, `TAP_INTENDED` öncesindeyse akışın ham adb ile tamamlanması; sonrasındaysa `UNCONFIRMED` kapanması.
9. Pil tümüyle boşalıp elektrik gelince telefonun kendiliğinden açılıp açılmadığı.

**Bus yüzeyi.** Komutlar: `im-send`, `cancel-send`, `sync-thread`, `probe-send`, `device-recover`, `set-mode`, `manual-input`, `validate-app-version`, `accept-message-request`. Sorgular: `devices`, `accounts`, `screen`, `journal`, `evidence`, `send-status`, `probe-observe`. Olaylar: `im-inbound-observed`, `im-echo-observed`, `im-send-settled`, `account-registered`, `account-removed`, `device-state-changed`, `app-state-changed`, `evidence-accessed`, `erasure-completed`. `account-registered` hesabın kanalını, rolünü, kimliğini ve prob karşı tarafını taşır; konuşma servisi hesap izdüşümünü ondan kurar.

**Kalp atışı alanları.** `db`, `metaRiskAccepted`, `adbServer`, `appiumServer`, `device.state` (`absent | unauthorized | offline | online | ready`), `adbRoundTripMs`, `screenOn`, `battery{pct, charging, tempC, thermalStatus}`, `connectivity`, `foregroundPackage`, `uiAutomation` (`appium | raw-adb | down`), `notifPoll{lagMs, lastOkAgeMs}`, `lease{holder, ageMs}`, `intents{queued, oldestAgeMs}`, `unconfirmed`, `sendsLastHour`, `systemdRestarts{adb, appium}`, uygulama başına `{installed, versionName, validated, mode, loggedIn, muted}`, kanal başına `lastInboundAgeMs`, `lastSendAgeMs`.

### 7.6 `monitor` — gözetmen

**Amaç.** Sistemin her halkasının durumunu saniyede bir bilmek, bozulmayı saniyeler içinde görmek, uçtan uca döngünün gerçekten çalıştığını sentetik problarla kanıtlamak, bozulunca insanı uyarmak. Ayrıntılı model §9'da.

**Sahip olduğu veri.** `check_state` (denetim başına güncel durum, üzerine yazılır), `check_transitions` (durum değişimleri, yalnız eklenir), `incidents`, `alerts`, `probe_runs`, `probe_steps`, `rollups_1m`, `maintenance_windows`, `alert_channels` (mühürlü: Telegram bot jetonu ve sohbet kimliği, ntfy konusu, alarm e-postasının SMTP bilgisi, nabız servisinin dört ping adresi), `probe_secrets` (mühürlü: prob posta kutusu kimlik bilgisi, prob işareti anahtarı), `audit_log`, `consumed_events`, `processed_commands`. `outbox` yoktur: monitörün olayları en-iyi-çabayla yayınlanır (aşağıda).

**İçeride.** Saniyelik tık (tekdüze saate bağlı, kendini yeniden kuran zamanlayıcı + çakışma koruması; `@Cron` değil); kalp atışı toplayıcı; örnekleyiciler (TCP, HTTP sağlık, NATS izleme ucu, JetStream tüketici gecikmesi, disk/bellek/sıcaklık, saat); durum makinesi ve olay (incident) yöneticisi; alarm yönlendirici; prob zamanlayıcı ve prob senaryoları; ölü adam anahtarı; hop süresi toplayıcı (`v2.sys.hop.*`); ölü mektup izleyici; operatör bildirimi yönlendirici (`attention-requested`); `v2-control` izleyici; ana makinedeki işlerin (yedek, tatbikat, migrasyon adımı) durum dosyalarını okuyan denetim.

**Bellekte önce, veritabanına sonra.** Monitör, §6.3'teki "olay outbox'tan geçer" kuralının bilinçli istisnasıdır: durum makinesi, olay yöneticisi ve alarm kanalı **tümüyle bellekte** çalışır; alarm, herhangi bir şey kaydedilmeden **önce** gönderilir. Geçişler, olaylar ve alarmlar bellekteki bir arkadan-yazma tamponuna girer; veritabanı ayaktayken oraya, değilken yerel, sınırlı (50 MB) bir ek dosyasına boşaltılır. Alarm kanalı yapılandırması ve güncel denetim durumu da her değişiklikte (mühürlü hâliyle) yerel bir durum dosyasına yansıtılır; monitör veritabanı yokken bu dosyadan başlar. Monitör olayları NATS'a en-iyi-çabayla, alarmdan sonra yayınlanır. Böylece Postgres düştüğünde ya da disk dolduğunda — en önemli arızalarda — alarm yine gider. Sözleşme testi: Postgres ve NATS birlikte durmuşken `P1` 10 saniye içinde Telegram sahtesine ulaşır.

**Yeniden başlangıç.** Monitör açılışta `check_state` ve açık olayları veritabanından, veritabanı yoksa yerel durum dosyasından yükler; daha önce alarmı verilmiş olayı yeniden alarmlamaz; ısınma süresinden sonra `up` okunan denetimin olayını "düzeldi" ile kapatır. Kendi başlangıç zamanlarını yerel bir dosyada tutar.

**Bağımsızlık kuralı.** E-posta probunda monitör **müşteri rolünü kendi başına oynar**: prob posta kutusuna kendi SMTP/IMAP istemcisiyle bağlanır (v1 canlı döngü testindeki `deliver()` + `readMailbox()` düzeneğinin kopyası). Posta servisinin koduna güvenmez; böylece posta servisi bozuksa prob da aynı biçimde kör olmaz. Telefon problarında tek ekran olduğu için prob adımları telefon servisinin cihaz kirasından geçmek zorundadır (§7.5).

**Durdurulmuşken prob çalışmaz.** Monitör `v2-control` kovasını izler: gönderimler durdurulmuşken (`sendsHalted`), AI kipi `ON` değilken ya da prob edilen hesapta AI kapalıyken prob turu başlatmaz; K3 denetimi `unknown` olur (`SENDS_HALTED` / `AI_OFF` / `ACCOUNT_AI_OFF`) ve alarm üretmez. Kanalın dış nabzı bu sürede gönderilmez; nabız servisinin gecikme uyarısı, durdurmanın hâlâ sürdüğünü hatırlatır.

**HTTP istisnası.** Monitör, sağlık uçlarına ek olarak salt-okunur `GET /snapshot` ve onun SSE'sini sunar. Gateway, bus bağlantısı koptuğunda panoyu buradan besler; pano o zaman NATS denetimini kırmızı gösterir. Başka hiçbir servis HTTP ile çağrılmaz.

**Bus yüzeyi.** Sorgular: `snapshot`, `incidents`, `probe-runs`, `timeline` (bir konuşma turunun hop süreleri), `dlq`, `alert-channels` (sırlar maskelenmiş). Komutlar: `ack-incident`, `set-maintenance`, `run-probe`, `test-alert`, `set-alert-channel` ve `set-probe-mailbox` (ikisi de step-up), `dlq-redrive`. Tükettiği olaylar: `conversation.evt.attention-requested` (operatör bildirimi için) ve `mail.evt.probe-marker-missing` (`MARKER_LOST` sınıfı için); ikisi de metin taşımaz. Olaylar: `check-state-changed`, `incident-opened`, `incident-closed`, `probe-run-finished`, `alert-sent`. Canlı tık: `v2.monitor.live` (saniyede bir, kalıcı değil).

### 7.7 `gateway` — tek dış kapı

**Amaç.** Konsolun konuştuğu tek HTTP ucu. Oturum çerezlerini yönetir, REST isteklerini bus komut/sorgularına çevirir, canlı akışı tarayıcıya taşır, konsolun statik dosyalarını sunar. Veritabanı ve sır tutmaz.

**Tasarım.**

- Erişim ve yenileme jetonlarının ikisi de `httpOnly; Secure; SameSite=Strict` çerezdedir; tarayıcıdaki JavaScript jeton görmez. Erişim çerezi `__Host-` önekiyle (`Path=/`, `Domain` yok), yenileme çerezi `__Secure-` önekiyle ve `Path=/api/auth` ile verilir; böylece kardeş bir alt alan çerezi gölgeleyemez ve yenileme jetonu her isteğe binmez. Konsol, v1'den ayrı bir kayıtlı alan adında barınmalıdır.
- Durum değiştiren istekler üç şey ister: özel başlık, `Origin` = konsol kökeni, `Sec-Fetch-Site: same-origin`.
- Her istekte erişim jetonu yerelde doğrulanır (anahtarlar KV kovasından, yerel dosyada yedeğiyle) ve Cloudflare Access'in imzalı başlığı (`Cf-Access-Jwt-Assertion`) denetlenir; Access yanlış yapılandırılırsa gateway kendi başına reddeder.
- **Step-up denetimi buradadır.** Sözleşme paketinde step-up bayrağı taşıyan komut, jetondaki `stepUpAt` 300 saniyeden eskiyse `STEP_UP_REQUIRED` ile reddedilir; konsol TOTP sorar ve yeni jetonla yeniden dener (§7.1).
- **İptal edilen oturum hemen düşer.** Gateway bellekte iptal edilmiş oturum kümesi tutar: açılışta `v2.auth.q.revoked-sessions {since: şimdi − 75 dk}` sorgusuyla doldurur (jeton ömrü + salt-okunur kipin 60 dakikası + pay), sonra `auth.evt.session-revoked` olayının kalıcı tüketicisinden sürdürür; her istek ve her açık akış bu kümeye karşı denetlenir. Sorgu başarısız olursa (auth düşük) gateway bunu kalp atışında bildirir ve en çok bir jeton ömrü (10 dk) boyunca eksik kümeyle çalışır.
- **Tek çoklanmış SSE akışı** (`GET /api/stream`, tarayıcının yerleşik `EventSource`'u ile; kimlik çerezden): sağlık tıkı, konuşma olayları ve cihaz durumu aynı bağlantıdan akar. Gateway, konsola taşıdığı olayları kendi kalıcı tüketicileriyle alır; bunlar yalnız kimlik taşıyan olaylardır, metni konsol sorguyla çeker. Sözleşme: kimlikler `<gatewayBaşlangıçKimliği>-<sıra>`; bağlanınca önce anlık görüntü, sonra artımlar; sağlık dışı son 500 çerçevelik halka tampon; bilinmeyen ya da tampon dışı `Last-Event-ID` yeni bir anlık görüntü alır; yeni açılan bağlantıda aynı değer `?lastEventId=` parametresiyle de verilebilir; `retry: 2000`; çerçeveler **durumun kendisini** taşır. Akış, jetonun süresi dolduğunda ve oturum iptalinde kapatılır; konsol yeniler ve yeniden bağlanır. Yavaş istemci için **son durum kazanır**: sağlık çerçeveleri kuyruklanmaz, üzerine yazılır (NestJS'in `@Sse()` yardımcısı yavaş istemcide sınırsız kuyruklar; adaptör bunu kendisi çözer).
- **Bus yokken.** Gateway panoyu monitörün HTTP anlık görüntüsünden besler. Yenileme `BUS_UNAVAILABLE` ile başarısız olursa (bus'a ya da auth'a ulaşılamıyor; geçersiz jeton değil) oturum 60 dakikaya kadar **salt-okunur** kipte, yalnız monitör uçları için sürdürülür; operatör kesintinin ortasında panodan atılmaz.
- Güvenlik başlıkları: `Content-Security-Policy: default-src 'self'; script-src 'self'; object-src 'none'; frame-ancestors 'none'; base-uri 'none'`, `X-Content-Type-Options: nosniff`.
- Gateway kendi durumunu da yayınlar: bağlı SSE istemci sayısı, bus bağlantısı, son çerçeve yaşı, iptal kümesinin yaşı.

### 7.8 `console` — operatör konsolu

**Amaç.** İzlemek ve müdahale etmek. Dört ekran, Türkçe, tek operatör.

| Ekran | Gösterdiği | Müdahale |
|---|---|---|
| **Canlı pano** | Her halkanın durumu (yeşil / sarı / kırmızı / **gri = bilinmiyor**), yaşı, son değişim, yeniden başlama sayısı; TCP port tablosu; telefonun durumu; son prob turları ve hop süreleri; açık olaylar; ölü mektuplar; "gönderimler durduruldu" ve "AI devre dışı" göstergeleri | olayı onayla, bakım modu, probu şimdi çalıştır, alarmı dene, ölü mektubu yeniden sür, **genel durdurma** |
| **Konuşmalar** | Kanal rozetiyle konuşma listesi; **"insan bekliyor" listesi** (`attention`); tur akışı; her turun durumu (`SENT`, `FAILED` + neden, `UNCONFIRMED`, "ulaşmadı"); AI neden sustu (`noReplyReason`) ya da neyi bekliyor (`pendingReason`); turun hop zaman çizelgesi; ilişkili konuşma bağlantısı | devral, bırak, operatör olarak yaz, "gördüm", konuşmayı kapat, vazgeçmeyi kaldır, mesaj isteğini kabul et, kişiyi sil |
| **Telefon** | Cihaz durumu, öndeki uygulama, pil, son ekran görüntüsü, eylem günlüğü (adım adım, kanıt görüntüsüyle), uygulama hesapları (iş / prob), uygulama sürümü ve kipi | duraklat (sıradaki işleri düşürür ve bunu söyler), kurtarma adımı çalıştır, sürümü doğrula, denetimli elle girdi |
| **Kurulum** | Posta kutuları (iş / prob), AI profili ve bilgi belgeleri, AI bildirimi ve aydınlatma bağlantısı, AI kipi, alarm kanalları, operatör 2FA, Meta riski kabul kaydı | bağla, doğrula, düzenle, AI'ı kapat / aç |

Kurallar (v1 ekranlarından alınan dersler; her biri kabul ölçütüdür):

- **Tıkı tarayıcı üretmez.** Durumu, yaşı ve zaman damgasını monitör hesaplar; konsol yalnız çizer. Akış koptuğunda pano "bağlantı koptu, şu andan beri bayat" der ve değerleri soluklaştırır; sessizce donmaz.
- "Çevrimiçi" ile "çalışıyor" ayrı iddialardır. Bildirilmeyen bir hat **bilinmiyor**dur, bozuk değil.
- `FAILED` bir mesaj asla gönderilmiş gibi görünmez; başarısız gönderimde taslak silinmez; gönderim sürerken ikinci tıklama yeni gönderim başlatmaz (operatör gönderimi konsolun ürettiği taslak kimliğini `idempotencyKey` olarak taşır).
- Neden kodları ham basılmaz, cümleye çevrilir.
- Telefonun kendi başına davranması açılmadan önce onay istenir; duraklat bir durdurmadır.
- Bir kurulum adımı ancak ilk başarılı probdan sonra "tamam" sayılır.
- **Müşteriden gelen içerik yalnız metin düğümü olarak çizilir.** E-postanın HTML'i hiç gösterilmez, yalnız çıkarılan metin. Veriden kurulan her bağlantı tek bir `SafeLink` bileşeninden ve bir izin listesinden geçer; mimari test, tur verisinden ham `href` kurulmasını yasaklar. (Konsoldaki bir betik çalıştırma açığı operatörün kendisi gibi davranır; `httpOnly` çerez bunu engellemez.)

**Yapım.** `v2/console` ayrı pakettir. v1'in tasarım sistemi kopyalanır: tasarım belirteçleri (`frontend/src/index.css`, `tailwind.config.js`), 37 bileşen değişmeden + 4 küçük düzenlemeyle (`frontend/src/components/ui/`), tema. Sürümler v1 ile aynı sabitlenir (React 18, Tailwind 3.4, Vite 5, Vitest 2, React Query 5). Konuşma görünümü, v1'den 2026-08-29'da silinen konuşma merkezli bileşenlerden (`git show 47fcb8af:frontend/src/pages/marketing/inbox/ThreadPane.tsx`) kurulur ve sonradan eklenen davranışlar taşınır; o bileşendeki veriden bağlantı kuran satırlar `SafeLink`'e çevrilir. Akış istemcisi yeniden yazılır (yerleşik `EventSource`, kimlikle devam, bekçi, görünür bağlantı durumu). Eklenen yeni parçalar: "bilinmiyor/bayat" tonlu durum hapı, tek saatten beslenen yaş etiketi. Yazı tipleri makinede barındırılır.

---

## 8. Uçtan uca akışlar

### 8.1 Gelen e-posta → AI yanıtı

```mermaid
sequenceDiagram
    participant C as Müşteri
    participant M as mail
    participant V as conversation
    participant A as agent
    C->>M: e-posta (IMAP IDLE duyurusu)
    M->>M: SyncFolder → ExamineMessage (defter, prob işareti, sınıflandırma, kimlik kuralı)
    M-->>V: evt inbound-received
    V->>V: IngestInboundTurn (tekilleştir, kişi, konuşma, tur, vazgeçme, döngü)
    V-->>M: evt turn-ingested (onay)
    V-->>A: evt turn-received (yalnız kimlikler)
    A->>A: ReplyAttempt (kira, epoch) → kapılar → istem → LLM
    A->>V: cmd propose-reply (decision = REPLY, idempotencyKey = attemptId)
    V->>V: tek işlem: satır kilidi → ReplyPolicy → bildirim eki → tur PENDING
    V->>M: cmd send (turnId, attemptNo, notAfter)
    M->>M: defter QUEUED → Message-ID → SMTP oturumu hazır
    M->>V: q send-permit (çit)
    V-->>M: allow
    M->>M: DISPATCHING → MAIL FROM … DATA (tek deneme)
    M->>C: yanıt (In-Reply-To / References doğru)
    M-->>V: evt send-settled (SENT)
    V-->>A: evt turn-settled (nihai) → deneme kapanır, kira bırakılır
```

Her servis hop işaretini `v2.sys.hop.<servis>` konusuna yayınlar; monitör süreleri oradan ölçer. Hedef süreler (izlenir, alarm eşiği olur): duyurudan `inbound-received`'a ≤ 5 sn; `turn-received`'dan karara ≤ 30 sn (LLM); karardan SMTP kabulüne ≤ 15 sn.

### 8.2 Telefonda gelen mesaj → AI yanıtı

```mermaid
sequenceDiagram
    participant C as Müşteri
    participant P as phone
    participant V as conversation
    participant A as agent
    C->>P: WhatsApp / Instagram mesajı
    P->>P: bildirim dökümü (1 sn, kira yok) → gözlem defteri → messageKey
    P-->>V: evt im-inbound-observed
    V-->>A: evt turn-received
    A->>V: cmd propose-reply (decision = REPLY)
    V->>V: satır kilidi → ReplyPolicy (yanıt-öncelikli, sınırlar, vazgeçme) → PENDING
    V->>P: cmd im-send (turnId, attemptNo, notAfter)
    P->>P: niyet QUEUED → cihaz kirası → sohbeti aç → alıcıyı doğrula → kuyruğu oku
    P->>V: q send-permit (çit)
    V-->>P: allow
    P->>P: TAP_INTENDED işle → (Instagram: yaz, metni doğrula) → Gönder → balonu ve tiki doğrula → kanıt → kuyruğu oku → ana ekran
    P-->>V: evt im-send-settled (SENT | UNCONFIRMED | FAILED)
```

Bildirim yetkili kaynaktır; sohbet yalnız yanıt yazılırken ve §7.5'teki uzlaştırma tetikleyicilerinde açılır. Böylece AI duraklatılmışken gelen mesaj okundu olarak işaretlenmez.

### 8.3 Devralma

Operatör "Devral"a basar → `conversation.cmd.pause-ai` (`MANUAL`) → konuşma satır kilidi altında duraklar, olay yayınlanır, o konuşmanın `PENDING` AI turları için kanala `cancel-send` gider. O sırada:

- AI henüz karar veriyorsa: `propose-reply` geldiğinde `ReplyPolicy` reddeder (`REJECTED{PAUSED}`), neden tetikleyen tura yazılır, deneme kapanır.
- AI turu kanal kuyruğundaysa: `cancel-send` düşürür; düşüremezse (zaten çalışıyorsa) geri dönüşü olmayan adımdan önceki `send-permit` reddeder.
- Geri dönüşü olmayan adım zaten geçildiyse: duraklatma yanıtı o turu listeler ("bu mesaj çıktı").

Operatör yazınca tur `OPERATOR` yazarıyla aynı gönderim hattından geçer. "Bırak" → `resume-ai` → yeniden tetikleme kuralı (§7.3): konuşmanın en yeni gelen turu yanıtsızsa, nedeni `PAUSED` ise ve yeterince gençse AI onu yanıtlar; operatör zaten yanıtladıysa AI yazmaz. Telefon kanallarında işletme sahibi telefondan kendisi yazarsa (`ECHO`), konuşma `EXTERNAL_REPLY` nedeniyle kendiliğinden duraklar. E-postada bu yoktur: işletme sahibi konsoldan yanıtlar ya da önce "Devral"a basar.

Kabul testi: sahte taşıma, gönderimi izin sorgusundan **önce** tutarken, üç yarış koşulunun her birinde (karar sırasında, kanal kuyruğunda, yeniden deneme beklemesinde) 100 denemede sıfır AI mesajı çıkar.

### 8.4 Sentetik prob turu (e-posta)

1. Monitör bir tur açar (`probe-run`) ve tur kimliğini (`run`) üretir; prob posta kutusundan iş posta kutusuna, §7.2'deki imzalı `X-Jeeta-Probe` başlığı ve `X-Auto-Response-Suppress: OOF, AutoReply` ile, **insan postası gibi** posta atar. Kendi gönderdiği postanın tel üstündeki Message-ID'sini önce kendi "Gönderilenler" kopyasından, o yoksa iş tarafındaki kayıttan (`v2.mail.q.ledger {probeRunId}`) öğrenir.
2. Posta servisi işareti sınıflandırmadan ve politikadan önce doğrular; olay `probe: {runId, turn, depth}` taşır.
3. Konuşma servisi karşı tarafı hesap rolünden prob olarak tanır; tur müşteri sayaçlarına girmez.
4. Ajan: `transport` derinliğinde belirlenimci yanıt (`PROBE-ACK <run>`), `full` derinliğinde gerçek model.
5. Yanıt **gerçek gönderim hattından** geçer; `X-Jeeta-Probe-Echo` başlığı taşır.
6. Monitör prob posta kutusunu kendi IMAP istemcisiyle okur: yanıt geldi mi, `In-Reply-To` prob postasının Message-ID'si mi, içerik beklenen mi. Çok turlu probda zincirin (`References`) büyüdüğünü doğrular.
7. Her hop'un süresi `probe_steps`'e yazılır; tur, başarısızlık sınıfıyla (§9.6) birlikte `probe-run-finished` olayıyla kapanır.

Telefon probları aynı kalıptadır: "müşteri" rolünü prob hesabının uygulaması oynar, işaret metnin içindedir (`PRB:<run>.<derinlik>.<imza>`), prob yanıtı kendi bildiriminden doğrular (§7.5).

### 8.5 Genel durdurma

Operatör panodan "gönderimleri durdur"a basar (ya da makinede `jeeta stop-all` çalıştırır; bu komut `breakglass` kullanıcısıyla bağlanır, §6.3) → `conversation.cmd.global-stop` → `v2-control.sendsHalted` yazılır → her kanal geçidi bu anahtarı geri dönüşü olmayan adımdan önce okur ve `send-permit` her isteği reddeder → bekleyen AI gönderimleri iptal edilir → pano "gönderimler durduruldu" gösterir; monitör prob çalıştırmayı bırakır. Hedef: komuttan sonra 1 saniye içinde hiçbir yeni gönderim başlamaz. Almaya devam edilir; mesajlar `noReplyReason = SENDS_HALTED` ile saklanır. Kaldırmak (`global-resume`) step-up ister ve yalnız konsoldan yapılır; kaldırılınca her konuşmanın en yeni, yeterince genç yanıtsız turu yeniden tetiklenir (§7.3), daha eskileri "insan bekliyor" listesinde kalır.

---

## 9. Gözetim modeli ("her saniye")

### 9.1 Üç katman, tek kural: örnekle ve değerlendir

"Her saniye" gerçektir, ama her şeyi her saniye yapmak sağlayıcıyı kızdırır: v1'in kod yorumları, tekrarlanan SMTP girişlerinin sağlıklı bir posta kutusuna 535 yanıtı verdirebildiğini ve sınırsız IMAP yeniden denemesinin günde ~1.700 girişe çıktığını kaydediyor. Bu yüzden üç katman vardır ve hangi denetimin hangi katmanda olduğu açıkça yazılıdır.

Her denetim iki parçadır: bir **örnekleyici** (IO yapar; kendi kadansı `c`, zaman aşımı `< c`, üst üste binmez) `{değer, gözlem zamanı}` yazar; bir **değerlendirici** (saf işlev) saniyelik tıkta yalnız bu belleği okur. Değerlendirici, örnek `2c`'den eskiyse denetimi `unknown` yapar; derecesi `P1` olan bir denetim `10c`'den uzun `unknown` kalırsa `P2` "kanıt yok" üretilir (K3 probları hariç; onların kanıt yaşı kuralı ayrıdır). Böylece takılan bir NOOP ya da `dumpsys` çağrısı, son iyi değeri sonsuza kadar yeşil gösteremez.

| Katman | Kadans | Ne denetlenir | Nasıl |
|---|---|---|---|
| **K1 — canlılık** | **1 sn** | Her servisin kalp atışı ve yaşı; Compose ağındaki her TCP portu (bağlan-kapat); her servisin kendi veritabanına `SELECT 1`'i (servis kendisi yapar, kalp atışındaki `db` alanıyla bildirir; monitör başkasının veritabanına bağlanamaz); NATS izleme ucu; JetStream tüketici gecikmesi; ölü mektup sayısı; adb'de cihaz durumu (telefon servisi `track-devices` olayından öğrenir, kalp atışında bildirir); tutulan IMAP bağlantısının durumu ve son başarılı NOOP'un yaşı; kuyruk derinlikleri, en eski bekleyen işin yaşı; bildirim okuyucunun gecikmesi; disk/bellek/sıcaklık; pil; saat sapması | Yalnız **yerel ve kimlik doğrulamasız** sinyaller. Hiçbir K1 örnekleyicisi dış sağlayıcıya giriş yapmaz. |
| **K2 — işlevsel** | 30 sn – 15 dk | Tutulan IMAP bağlantısında NOOP (30 sn, 10 sn zaman aşımı); SMTP'ye giriş yapmadan EHLO + STARTTLS + QUIT (60 sn); SMTP kimlik doğrulaması (15 dk, yalnız o pencerede gerçek gönderim başarılı olmadıysa); telefonda işlevsel gidiş-dönüş (son 60 saniyedeki herhangi bir başarılı ekran okuması yeter; kira doluysa `unknown`); uygulama sürümü (60 sn); uygulama oturumu (edilgen, §7.5); alarm kanallarının kendisi (5 dk); LLM sağlayıcısı (edilgen; devre açıkken 2 dakikada bir etkin) | Servisin kendisi yapar, sonucu kalp atışında gözlem zamanıyla bildirir. |
| **K3 — uçtan uca prob** | dakikalar | Tam konuşma turu: e-posta, WhatsApp, Instagram | Monitörün prob senaryoları (§8.4). |

Varsayılan prob sıklıkları (gerekçesi ve sınır kaynakları `docs/reports/v2-reference/research/supervision-stack.md` içinde):

| Prob | `transport` | `full` (gerçek LLM) |
|---|---|---|
| E-posta | 20 dk (Google Workspace, Microsoft 365) · 60 dk (deneme hesabı, Yandex, cPanel, bireysel hesap) | 6 saatte bir, 3 turlu |
| WhatsApp | 30 dk | günde 2 |
| Instagram DM | 60 dk | günde 2 |

- E-posta kuralı: prob trafiği iş posta kutusunun belgelenmiş günlük gönderim sınırının **%5'ini geçmez** (Workspace'te günde 2.000 → en çok 100; 20 dakikada bir 72 + tam problarda 12 = 84).
- Başarısız prob bir kez hemen, sonra 5 dakikada bir, en çok 12 kez yeniden denenir (kesintiyi tek bir kayıptan ayırmak için). Yeniden denemeler de günlük prob bütçesine sayılır; bütçe (e-postada günlük sınırın %5'i) önceliklidir ve dolunca yeniden deneme durur.
- Kanıtın yaşı: son başarılı tur kadansın 2 katından eskiyse `P2`, 4 katından eskiyse `P1`. İki istisna: son başarısız turların hepsi `PROBE_SIDE` ise (§9.6) kanıt yaşı `P2`'de kalır — bozuk olan gözetimin kendisidir, kanal değil; gönderimler durdurulmuşken ya da AI kapalıyken prob çalışmaz ve kanıt yaşı alarm üretmez (§7.6).
- Bir prob, cihaz kirasını müşteri yanıtından **düşük** öncelikle alır; müşteri trafiği varken ertelenir. Telefon problarında sıklık bilerek düşüktür: prob da otomatik trafiktir ve hesap riskini artırır (§10.3).

### 9.2 Kalp atışı

Her servis her saniye `v2.sys.hb.<servis>` konusuna şunu yayınlar: `service`, `instance`, `version`, `startedAt`, `seq`, `at`, ve `checks[]` (her biri: `name`, `state: up|down|unknown`, `since`, `observedAt`, `detail`, `metrics{}`). Kalp atışı **tık anında IO yapmaz**; yalnız örnekleyicilerin belleğe yazdığını okur.

Tek kural: son atış 3 saniyeden eskiyse servis **bayat** (sarı), 5 saniyeden eskiyse **düşmüş** (kırmızı); yeniden **ayakta** sayılması için art arda 3 atış gerekir.

### 9.3 Durum makinesi ve olaylar

- Kalp atışı dışındaki K1 denetimlerinde `up → down` iki koşuldan biriyle olur: art arda 5 kötü örnek, ya da son 60 saniyedeki örneklerin yarısından fazlası kötü. `down → up` art arda 30 iyi örnek ister. İki istisna, tek örnekle `down` olur: başarısız tek bir IMAP NOOP (bağlantı zaten kapatılıp yeniden kurulur) ve olayla gelen cihaz durumu (`absent | unauthorized | offline`). K2'de 2 kötü / 2 iyi. K3'te art arda 2 başarısız tur `down`, 1 başarılı tur `up` yapar.
- `unknown` kırmızı değildir; ama kanıt yokluğu yukarıdaki kurallarla ayrı bir alarmdır.
- **Isınma yalnız monitörün kendi başlangıcına uygulanır** (60 saniye); bir servisin yeniden başlaması ısınma açmaz. Yeniden başlama, kalp atışındaki `instance`/`startedAt` değişiminden sayılır: 5 dakikada 1'den fazla → `P2`; 10 dakikada 3 ve üzeri → `P1` "çökme döngüsü". (Aksi hâlde her 20 saniyede çöken bir servis hiç sararmadan sonsuza kadar "sağlıklı" görünürdü.)
- **Bağımlılık grafiği** sözleşme paketinde veri olarak durur: `nats → her kalp atışı`; `postgres → *.db`; `adb sunucusu → cihaz → uygulama → telefon probları`; `imap oturumu → e-posta probu`; `ana makine ağı → posta kutusu denetimleri`; `agent kalp atışı → B5 sayacı`; `<servis>.db → o servisin kendi veritabanından örneklenen her denetim` (Postgres düşerken bu denetimler ayrı "kanıt yok" alarmı üretmez); ayrıca her denetim, onu bildiren servisin kalp atışına bağlıdır. Üst düğüm düşükken alt düğümler onun olayına eklenir, ayrı alarm üretmez (NATS düştüyse yedi servis ayrı ayrı alarm üretmez). Üst düğüm düzeldikten 2 dakika sonra hâlâ düşük olan alt düğüm kendi olayını açar.
- Durum değişimi `check_transitions`'a yazılır. Her uyarı, nedenini taşıyan bir satıra bağlanır (defter satırı, deneme kaydı, eylem günlüğü). "Neden" her zaman bir tıklama uzağındadır.

### 9.4 Alarm

- Kanallar izlenen kanallardan **bağımsızdır**: Telegram botu, ntfy, ve iş posta kutusundan **farklı** bir sağlayıcıdan e-posta. Bozulan kanalın bozulduğunu o kanaldan söyleyemeyiz.
- Önem derecesi denetim kimliğine göre sözleşme paketinde tablodur. Özeti:

| Derece | Örnekler | Davranış |
|---|---|---|
| `P1` | bir servis 60 saniyeden uzun düşük; posta alınamıyor ya da gönderilemiyor; telefon erişilemiyor; kısıtlama ekranı; prob kanıtı kadansın 4 katından eski; NATS ya da Postgres düşük; çökme döngüsü; disk ≥ %90; ölü mektupta gelen mesaj; iletilemeyen gelen öğe (`FORWARD_FAILED`); yanıtsız ve nedensiz tur 15 dakikadan eski (B5); onay isteyen güvenlik diyaloğu; pil ≤ %30 | hemen; asla susturulmaz; çözülene kadar 30 dakikada bir hatırlatılır (onay yalnız yükseltmeyi durdurur) |
| `P2` | bir servis düştü (ilk 60 saniye; yeniden başlatma çoğu zaman toparlar); kanıt bayatlıyor; prob hesabı bozuk (gözetim kör); doğrulanmamış uygulama sürümü; saat atladı; disk ≥ %80; şarj olmuyor; ilk-temas sınırı doldu; B5 sayacı sıfır değil (`inboundWithoutReason`; ajan düşükken ajanın olayına eklenir) | Telegram'a bildirim; 4 saatte bir hatırlatılır |
| `P3` | bilgi | günlük özet ve pano |

- **Yükseltme.** Telegram hemen → 10 dakika onaylanmazsa ntfy (en yüksek öncelik) → 30 dakikada bağımsız sağlayıcıdan e-posta. Bir teslim başarısız olursa (2xx değil ya da 10 sn zaman aşımı) onay süresi beklenmeden hemen sonraki kanala geçilir. Onay, Telegram'dan uzun yoklamayla (dışa doğru bağlantı; tünel gerekmez) ve konsoldan alınır. Operatör yalnız **geçişlerde** uyarılır; çözülünce "düzeldi" bildirimi gider. Bir `P2` olayı sonradan `P1`'e yükselirse merdiven yükselme anından başlar ve önceki onay düşer.
- **Alarm içeriği müşteri verisi taşımaz:** yalnız olay ya da konuşma kısa başvurusu, kanal, neden kodu ve konsol bağlantısı. Telegram mesajları biçimlendirmesiz ve konsol bağlantısı dışında bağlantısız gönderilir. Operatör bildirimleri ("insan bekliyor": devir, bastırılan ilk temas, başarısız ya da belirsiz gönderim; kaynağı `attention-requested` olayı) konuşma başına saatte 1, toplamda saatte 20 ile sınırlıdır; fazlası özet olur.
- **Ölü adam anahtarı** (healthchecks.io, dört denetim): "monitör yaşıyor" ve kanal başına "uçtan uca tur başarılı" (e-posta, WhatsApp, Instagram; süre = kadans). "Monitör yaşıyor" nabzı bir zamanlayıcıdan değil, **değerlendirme tıkının sonundan**, en çok 30 saniyede bir gönderilir (nabız servisinde periyot 60 sn, tolerans 60 sn; kanal denetimlerinde periyot = prob kadansı, tolerans = kadansın yarısı) ve yalnız şunlar doğruysa: son 30 tık çalıştı, her servisin kalp atışı değerlendirildi ya da açıkça düşmüş sayıldı, alarm kanalı bozuk değil. Monitör 10 dakikada 3 kez yeniden başladıysa ya da bütün alarm kanalları bozuksa nabız servisine **başarısızlık** bildirilir; dışarıdaki servis kendi kanallarından operatörü arar. Makine, elektrik ya da internet giderse nabız kesilir ve 1–2 dakika içinde alarm gelir.
- **Bakım modu** listelenen denetim kimlikleriyle sınırlıdır, yalnız `P2`/`P3`'ü susturur, zorunlu bitiş zamanı vardır (en çok 2 saat). `P1` hiçbir zaman susturulmaz; tek istisna planlı telefon çalışmasıdır: kayıt oturumu ve gerçek uygulamada tatbikat için telefon servisi durdurulurken (tek UiAutomation istemcisi) `set-maintenance` yalnız `monitor.service-down:phone` ve `phone.*` denetimlerini susturabilir, yine en çok 2 saat. Panoyu hiçbir şey susturmaz.

### 9.5 Kendi kendini iyileştirme merdiveni

| Basamak | Kim | Ne |
|---|---|---|
| L0 | servisin kendisi | yeniden bağlan (IMAP, NATS, Postgres, adb), geri çekilmeyle; takılan işçi döngüsünü yeniden kur |
| L1 | monitör → servis komutu (en-iyi-çaba; asla tek basamak değil) | `mail.cmd.recover-mailbox`, `phone.cmd.device-recover`: IMAP izleyiciyi yeniden kur, adb'yi yeniden bağla, uygulamayı zorla durdur-aç, ekranı uyandır |
| L2 | süreç bekçisi | servis kendini kurtaramıyorsa süreçten çıkar; Docker ya da systemd yeniden başlatır. Monitör Docker soketine **erişmez**. |
| L3 | telefon servisi | adb sunucusunu yeniden başlat; USB yetkilendirmesini sıfırla; donanım destekliyorsa USB portunu güç döngüsüne sok; cihazı yeniden başlat (günde en çok 3) |
| L4 | insan | alarm; pano ne denendiğini ve neyin işe yaramadığını gösterir |

Her otomatik kurtarma adımı günlüğe yazılır ve hız sınırlıdır (aynı adım saatte en çok 3 kez); sonsuz yeniden başlatma döngüsü bir olaydır, çözüm değil. Kurtarma adımları cihaz kirasını alır. `unauthorized` cihaz durumu, termal uyarı ve ≤ %20 pil kurtarma denemeden doğrudan insana gider.

### 9.6 Prob başarısızlığını doğru yere yazmak

Başarısız bir prob turu, ulaştığı en uzak hop'a göre sınıflanır:

| Sınıf | Belirti | Sonuç |
|---|---|---|
| `PROBE_SIDE` | prob gönderimi reddedildi; prob hesabı oturumdan düşmüş; prob kutusu okunamıyor | `P2` "gözetim kör: prob hesabı"; K3 durumu `unknown` olur, `down` değil |
| `SYSTEM_SIDE` | prob gönderimi kabul edildi; iş tarafı o sırada sağlıksızdı, ya da posta alındığı hâlde sonraki bir hop başarısız oldu | `P1` |
| `MARKER_LOST` | prob adresinden posta geldi ama işareti yok (aktarıcı başlığı silmiş) | `P2` "işaret yolda silindi"; kesinti değildir |
| `AMBIGUOUS` | prob sağlayıcısı kabul etti; iş kutusunun IMAP oturumu tur boyunca sağlıklıydı ama posta gelen kutusuna hiç düşmedi | `P2` + "gereksiz klasörünü / MX'i denetle" ipucu |

Prob bacaklarının kendi K2 denetimleri vardır: monitörün tuttuğu prob IMAP oturumunda NOOP; telefon kalp atışında prob uygulamasının oturumu ve sürümü.

### 9.7 Disk ve saklama

- Saniyelik ham örnekler veritabanına yazılmaz (denetim başına günde 86.400 satır eder). Bellekte son 15 dakika tutulur. Kalıcı olanlar: güncel durum, durum değişimleri, olaylar, prob turları, 1 dakikalık özetler. Saklama: değişimler ve özetler 90 gün, prob turları 30 gün, olaylar süresiz.
- **Disk bütçesi** (hepsi tek diski paylaşır): konteyner günlükleri boyut sınırlı (servis başına 5 × 20 MB); JetStream dosya deposu en çok 5 GB; kanıt dizini 10 GB; yedek geçici dizine yazılıp dış kopyadan sonra silinir. Disk ≥ %80 `P2`, ≥ %90 `P1`; ≥ %95'te zorunlu olmayan yazıcılar durur (kanıt yakalama yalnız metin günlüğüne döner).
- Her servis ayrıca `/metrics` (Prometheus biçimi) sunar; dışarıdan bir toplayıcı istenirse eklenir, açılışta yoktur.

---

## 10. Güvenlik ve uyum

### 10.1 Kimlik ve yetki

- İnsan: tek operatör, parola + zorunlu TOTP, dönen oturum; kimlik bilgisi değiştiren işlemler için yükseltilmiş doğrulama (§7.1). Konsol yalnız Cloudflare Access'in arkasından erişilir ve gateway Access başlığını kendisi de denetler (iki bağımsız kapı).
- Servis: her servis NATS'a kendi anahtarıyla bağlanır; izinler sözleşme paketinden üretilir, en az yetkiyle; komut konuları yayıncıya göre ayrılır (§6.3). Tek ortak servis sırrı yoktur.
- Operatör kimliğini yalnız gateway öne sürer; gateway'in ele geçirilmesi operatörün ele geçirilmesidir. Bu yüzden gateway veritabanı ve sır tutmaz, kanıt dizinine erişmez.
- **Denetim kaydı.** Her servisin kendi, yalnız eklenen `audit_log` tablosu vardır (kim, ne, hedef kimliği, ne zaman). Satırlar yalnız kimlik taşır; mesaj metni ya da adres taşımaz, böylece silme talebinden sonra da kalabilir. Kaydedilenler: giriş başarı/başarısızlık, oturum iptali, step-up, devralma/bırakma, her AI gönderimi, her telefon eylemi, her kanıt okuması, her yapılandırma değişikliği, genel durdurma. Saklama **3 yıl**.

### 10.2 Sırlar

- Posta kutusu parolaları, prob kimlik bilgileri, prob işareti anahtarı, TOTP tohumu ve imzalama anahtarları sır kutusuyla (AES-256-GCM) mühürlenir. **Servis başına ayrı anahtar** vardır (auth, mail, monitor; ayrıca conversation ve phone — silme kayıtlarındaki HMAC için), her biri ayrı bir dosyadır ve yalnız o servise verilir. Ek veri (AAD) `kiracı|servis|tablo|sütun|satır|anahtar kimliği`'dir; bir satırın mühürlü değeri başka bir satıra taşınamaz.
- Sırlar **yalnız makinededir**; depoya şifreli bile konmaz (depo herkese açık). Her sır dosyası, onu okuyan servisin kullanıcısına aittir, kip 0400.
- **Yedek, makine kaybolduğunda işe yaramalıdır.** Sır paketi, özel anahtarı sahibin elinde **makine dışında** (kâğıt + parola yöneticisi) duran bir alıcıya (age) şifrelenir ve yedekle birlikte dışarıda saklanır; yedek deposunun parolası da sahibin elindedir. Anahtar makinede dursaydı, makine çalındığında ya da yandığında dışarıdaki kopya açılamazdı; yedeğin yanında dursaydı, depoya ulaşan her şeyi okurdu.
- Üç ayda bir **temiz makine tatbikatı**: yalnız dış depodan ve sahibin çevrimdışı anahtarından yeniden kurulur; giriş, mühür açma ve prob kanıtlanır. Anahtar döndürme işi satırları yeni anahtar kimliğine yeniden mühürler ve sayıları kaydeder.
- adb yetki anahtarı (`adbkey`) telefonun gerçek kimlik bilgisidir; sır paketine dahildir.

### 10.3 Meta şartları ve hesap riski — açık söz

**Bu tasarımın WhatsApp ve Instagram kısmı Meta'nın şartlarına aykırıdır ve hiçbir önlem onu uyumlu hâle getirmez.**

- WhatsApp Business Uygulaması Şartları (2026-09-23'te yürürlüğe giren metin), önceden yazılı izin olmadan "Business App hizmetleriyle etkileşen uygulama geliştirmeyi ya da kullanmayı" yasaklıyor. WhatsApp Hizmet Şartları otomatik mesajlaşmayı, Instagram Şartları izinsiz otomatik erişimi yasaklıyor.
- Yaptırım hesabın kısıtlanması ya da kapatılmasıdır. Kapatılan WhatsApp numarasının sohbet geçmişine yasak süresince erişilemez; yasak kesinleşirse geçmiş kaybolur.
- Aşağıdaki korkuluklar yaptırım olasılığını ve zararını **azaltır**, sıfırlamaz. Kaynak metinler ve bağlantılar `docs/reports/v2-reference/research/im-automation-risk.md` içindedir.

Sahibin telefon kanalını açmadan önce bu riski **yazılı olarak kabul etmesi** gerekir. Kabul kaydı auth servisinde tutulur (§7.1); telefon servisi o kayıt olmadan telefon kanallarını açmaz ve Meta uygulamalarına dokunan hiçbir akışı — cihaz deneyleri dahil — çalıştırmaz.

Yapısal korkuluklar (hepsi kodda, çoğu alan katmanında saf kural):

| Korkuluk | Nerede |
|---|---|
| **Yanıt-öncelikli:** WhatsApp ve Instagram'da konuşmayı v2 başlatmaz; yalnız müşterinin son mesajından sonraki 24 saat içinde yazar. İnsan için de geçerli. Tek istisna prob ↔ iş hesabı trafiğidir. | `ReplyPolicy` (conversation) |
| **Sert sınırlar:** AI gönderimi konuşma başına saatte 6 / günde 30, hesap başına saatte 40 / günde 300. Telefon servisinde ikinci, bağımsız tavan: uygulama başına saatte 60 / günde 400 (problar dahil). | conversation + phone |
| **Vazgeçme:** her kanalda anında etkili; tek bir sabit onay mesajından sonra AI susar; yalnız operatör kaldırır. | conversation |
| **Devralma ve gönderim çiti:** tek tık; kuyruktaki ve yeniden denenecek AI mesajı da gitmez. | conversation + mail + phone |
| **Grup yok:** grup, yayın listesi, topluluk ve kanallara otomasyon yazmaz. | phone |
| **Döngü koruması:** başka bir otomatik yanıtlayıcıyla karşılıklı yazışma en çok birkaç turda durur. | conversation |
| **AI bildirimi:** müşteri bir yapay zekâyla yazıştığını bilir. | conversation |
| **Tanıtım yok:** AI yanıtına kampanya/tanıtım eklemez. | agent |
| **Kısıtlama ekranında dur:** kanal en az 24 saat durur, alarm verilir; yalnız insan açar; otomatik itiraz yok. | phone |
| **Sürüm kapısı:** doğrulanmamış uygulama sürümünde müşteriye otomasyonla yazılmaz. | phone |
| **Genel durdurma:** tek komutla bütün gönderimler ≤ 1 saniyede durur; makineden de verilebilir. | conversation + mail + phone |
| **Tam denetim izi:** her gönderim, kanıtıyla. | phone + conversation |

**Yapılmayacaklar.** Algılanmayı atlatmaya yönelik hiçbir özellik tasarlanmaz ve yazılmaz: insan taklidi yapan rastgele gecikme, parmak izi gizleme, cihaz/kimlik sahteciliği, emülatörde gerçek hesap. Sınırlar dürüst hız sınırlarıdır, kamuflaj değil.

**Resmî API'ye geçiş.** Kanal geçidi `(kanal, taşıma)` ile anahtarlandığı için resmî adaptörler çekirdeğe dokunmadan eklenebilir. Bu, sahibin 1(a) kararını ("Meta API'si yok") **yeniden açan bir öneridir**; sahibin onayı olmadan yapılmaz ve bu belgedeki planların hiçbiri onu içermez (plan 12 ve 13 yalnız telefon yoludur). Öneri:

- Geçiş şu durumlarda **önerilir**: herhangi bir uyarı ya da kısıtlama görüldüğünde; günde 50'den fazla yeni gelen konuşmada. Şu durumlarda **zorunludur**: v2 ikinci bir işletmeye hizmet verecekse ya da "WhatsApp otomasyonu" olarak pazarlanacaksa (WhatsApp, "başkalarına yardım eden" şirketlere karşı hukuki işlem tehdidinde bulunuyor).
- **Instagram:** resmî Mesajlaşma API'sinin, işletmenin kendi hesabı için uygulama incelemesi gerektirmediği yönünde bir Meta belgesi var; başka bir Meta sayfası ise gelişmiş erişim ve işletme doğrulaması istiyor. Çelişki ancak denenerek çözülür. İnceleme gerçekten gerekmiyorsa Instagram için resmî yol telefon yolundan hem güvenli hem sağlamdır. Onaylanırsa ayrı bir plan olarak yazılır; Meta'nın web kancası için Cloudflare Access'te yalnız o yola özel bir geçiş kuralı ve gateway'de imza doğrulaması gerekir.
- **WhatsApp:** Cloud API "birlikte kullanım" (coexistence) kipi numarayı ve telefondaki uygulamayı korur; bir çözüm sağlayıcı (BSP) gerektirir.

### 10.4 Türk mevzuatı (hukuki görüş değildir; bir hukukçuyla doğrulanmalıdır)

- **6563 / İYS.** Müşterinin sorusuna, konuda kalarak verilen yanıtın ticari elektronik ileti onayı gerektirmediği yorumu makuldür, ama dar bir yorumdur. Yanıta tanıtım eklendiği anda ileti ticari iletiye döner ve İYS onayı gerekir. Bu yüzden AI'ın yanıta tanıtım eklemesi yasaktır (§7.4). v2 pazarlama iletisi göndermez. Instagram DM için İYS anahtarı yoktur; orada pazarlama hiç yapılmaz.
- **KVKK.** (a) Aydınlatma: konuşmanın ilk yanıtında — AI da yazsa, operatör de yazsa — aydınlatma metni bağlantısı verilir (§7.3). (b) Yurt dışına aktarım: mesaj içeriğinin yurt dışındaki bir dil modeli sağlayıcısına gönderilmesi aktarımdır; Kurul'un standart sözleşmesi gerekir ve imzadan sonra 5 iş günü içinde Kurul'a bildirilir. Bu, telefon kanalından bağımsızdır; **e-posta için de geçerlidir** ve ilk gerçek müşteri mesajından önce tamamlanmalıdır. Alarm kanallarına (Telegram, ntfy, nabız servisi) müşteri verisi **gitmez** (§9.4); bu yüzden onlar için ayrı aktarım doğmaz. Bu yüzden AI, operatörün tarihli "aktarım işleri tamamlandı" beyanı ve aydınlatma bağlantısı kayıtlı olmadan hiçbir müşteri turunu yanıtlamaz (§7.3); beyan konsolun Kurulum ekranından girilir ve denetim kaydına düşer. (c) Kurul'un Kasım 2025 üretken yapay zekâ rehberi, kullanıcının bir yapay zekâyla konuştuğunu açıkça bilmesini istiyor. (d) Ekran görüntüleri ve arayüz dökümleri üçüncü kişilerin kişisel verisidir: makineden çıkmaz, sohbet bölmesine kırpılır, 30 günde kime ait olduğuna bakılmaksızın silinir, her okuma denetim kaydına düşer; iş uygulamalarında ekran üstü (heads-up) bildirimler kapatılır.
- **Silme talebi.** `conversation.cmd.erase-contact` kişiyi ve turlarını siler ve `contact-erased` yayınlar (olay yalnız kimlik taşır: kişi ve konuşma kimlikleri; kanal servisleri kendi satırlarını, `turn-ingested` onayıyla öğrendikleri bu kimliklerle bulur); `mail` (gelen/giden defter satırları), `phone` (gözlem defteri, niyetler, kanıt dosyaları) ve `agent` (deneme kayıtları) kendi kopyalarını siler ve `erasure-completed` olayıyla bildirir. Konuşma servisi üç onayı `erasure_log`'da izler; 10 dakikada gelmeyen onay `P2` üretir.
  - **Silinen geri gelmemelidir.** Kaynakta (posta kutusunda, telefondaki sohbette) mesajlar durmaya devam eder; defter satırı silinince aynı mesaj yeniden "yeni" görünebilir. Bu yüzden kanal servisleri içeriksiz **mezar taşı** bırakır: `mail`, silinen öğelerin tekilleştirme anahtarlarının HMAC'ini (bastırma kaydının özetiyle birlikte); `phone`, konuşma başına bir filigran mezar taşını (kararlı konuşma anahtarının HMAC'i + son eşleşmiş balonun tarih, dakika ve sıra bilgisi). Mezar taşına uyan öğe ya da filigranda/öncesinde kalan balon yeniden alınmaz ve tur doğurmaz. Kişi sonradan yeniden yazarsa bu yeni bir kişidir. Runbook, silme talebinde sohbetin uygulamadan ve postanın kutudan da silinmesini ister.
  - **Silme günlüğü yedekten bağımsızdır.** `erasure_log` (silme kimliği, kişi ve konuşma kimlikleri, kişinin kanal adresinin HMAC'i, zaman; içerik ve adres yok) ayrıca yalnız eklenen bir dosyaya yazılır; dosya her değiştiğinde dış depoya, veritabanı yedeklerinin saklama politikasından bağımsız ayrı bir yola gönderilir. Geri yüklemeden sonra konuşma servisi dosyadaki her kaydı yeniden uygular ve `contact-erased`'ı yeniden yayınlar — kişi satırı geri yüklenen veritabanında artık olmasa da, kanal servislerindeki kopyalar o kimliklerle silinir. Böylece silinmiş kişi eski bir yedekle geri gelmez.
  - Olay akışları 72 saatte kendiliğinden boşalır. Yedeklerdeki kopya, yedeğin süresi dolunca (en çok 12 ay; aydınlatma metninde yazılır) yok olur. Denetim kaydında yalnız silme işleminin kendisi kalır.

### 10.5 Fiziksel güvenlik ve makinenin sertleştirilmesi

Telefon kilit ekranı olmadan çalışır (PIN'li telefonda yeniden başlatmadan sonra uygulamalar, biri kilidi açana kadar çalışmaz). Sonuç: **telefonu eline alan, işletmenin hesaplarına erişir.** Makine ve telefon kilitli bir yerde durmalıdır. Buna ek olarak kurulumda zorunlu olan ve `jeeta-phone doctor`'ın denetlediği maddeler:

- İki WhatsApp numarasında da iki adımlı doğrulama PIN'i (SIM değiştirilip numaranın başka telefona taşınmasını engeller).
- Instagram'da iki aşamalı doğrulama, **bu telefonda olmayan** bir doğrulayıcıyla.
- Operatörde SIM değişimi / numara taşıma kilidi (her iki numara için).
- Uzaktan kilitleme ve silme (Find My Device) açık; telefonda Play hesabı dışında iş verisi taşıyan hesap yok.
- Makinenin diski şifreli (LUKS), TPM ile kendiliğinden açılır: gözetimsiz elektrik kesintisi kurtarması korunur, sökülen disk okunamaz.
- adb sunucusu yalnız `localhost`'u dinler, asla `-a` ile çalıştırılmaz; `jeeta-adb`, `jeeta-appium` ve `jeeta-phone` birimlerinin üçü de `jeeta-phone` kullanıcısıyla çalışır ve adb ile Appium portlarına yalnız bu kullanıcı bağlanabilir (güvenlik duvarı kuralı kullanıcıyı ölçüt alır). Konteynerler ana makinenin döngü adresine ulaşamaz.
- Telefon birimleri kısıtlı izinlerle çalışır (`ProtectSystem=strict`, `NoNewPrivileges`, yazma yalnız kanıt dizinine ve birimin kendi durum dizinine). Konteynerdeki her servisin kendi kullanıcısı vardır.
- Cihazın `unauthorized` durumuna düşmesi ve 30 saniyeden uzun USB kopması `P1` üretir. Kurtarma merdiveninin kendi başlattığı USB güç döngüsü ve cihaz yeniden başlatması sırasında bu sayaç en çok 180 saniye duraklar; kurtarma başarısızsa `P1` yine gider.

### 10.6 Açık depo kuralı

Depo herkese açıktır. Gerçek ekran görüntüsü, arayüz dökümü, bildirim dökümü, prob postası, telefon numarası ya da müşteri metni test verisi olarak işlenmez ve CI çıktısı olarak yüklenmez. Test verileri arındırılır ya da sentetik üretilir; arındırma betiği ve işleme öncesi tarama (telefon numarası, e-posta, uzun serbest metin) plan 01'in CI'ındadır. Planlar ve bu belge, canlıdaki v1'in zayıflıklarını istismar ayrıntısıyla anlatmaz; v2'nin gereksinimini yazar.

---

## 11. Veri ve migrasyon

### 11.1 Veritabanı düzeni

Tek PostgreSQL 16 örneği, **servis başına ayrı veritabanı ve ayrı rol**: `v2_auth`, `v2_mail`, `v2_conversation`, `v2_agent`, `v2_phone`, `v2_monitor`. Bir servis yalnız kendi veritabanına bağlanabilir. Servisler arası başvuru yalnız kimlikle (`tenantId` + kimlik) yapılır; yabancı anahtar servis sınırını geçmez. Servis **içindeki** başvurular gerçek yabancı anahtardır (v1'de aynı veritabanında bile "yumuşak" dize başvuruları vardı ve silinince yetim satır bırakıyordu).

Her servis kendi `prisma/schema.prisma` dosyasına, kendi `prisma.config.ts` dosyasına ve kendi üretilmiş istemcisine sahiptir (Prisma 7, tam sabit; §4.2 T4). Depo erişimi yalnız `adapters/outbound/` içindedir; uygulama katmanı Prisma'yı görmez.

Her satırda `tenantId` vardır ve her bileşik benzersiz anahtara girer. Açılışta tek kiracı vardır; çok kiracılı özellik yazılmaz, ama kiracı sütunu sonradan eklemek pahalı olduğu için ilk günden konur. Her serviste, v1'in kiracı kapsamı mimari testinin kopyası çalışır.

Ortak tablolar role göre vardır: olay yayınlayan serviste `outbox` (benzersiz `(tenantId, idempotencyKey)`), olay tüketen serviste `consumed_events`, komut işleyen serviste `processed_commands`, zamanlanmış iş çalıştıran serviste `jobs`; hepsinde `audit_log`. (Örnek: auth olay tüketmez; monitörün `outbox`'ı yoktur, §7.6.)

Servisler arası işlem yoktur. v1'de mesaj satırı, outbox olayı ve konuşma sayaçları tek işlemde yazılıyordu; v2'de bunlar servis sınırlarının iki yanındadır ve **sonunda tutarlıdır**. Tutarlılığı şunlar sağlar: outbox + tekilleştiren tüketici; idempotent komutlar; gönderim çiti; kaynak defteri uzlaştırıcıları (kanal → konuşma, konuşma → kanal, konuşma → ajan); ölü mektubun görünür ve yeniden sürülebilir olması (§6.3).

### 11.2 Geri alınabilir migrasyon sözleşmesi

Sahibin kuralı: her şema migrasyonu ve her veri tohumu, ileri (up) ve geri (down) çifti olarak gelir. v1'in biçimi korunur, ama v1'in alışkanlığı değil kuralı uygulanır (v1'de 187 migrasyonun yalnız 59'unda `down.sql` var ve yalnız beş çift gerçekten çalıştırılarak sınanıyor).

- Yerleşim: `prisma/migrations/<damga>_<ad>/migration.sql` + `down.sql`.
- `migration.sql` mümkün olduğunca idempotent (`IF NOT EXISTS`); `down.sql` idempotent ve dar kapsamlı: yalnız up'ın eklediğini kaldırır, zaten geri alınmışsa zararsızdır, işletim verisine dokunmaz.
- Tohumlar da migrasyon çiftidir: sabit anahtarlı satırlar eklenir, down aynı anahtarları siler. Betikle çalışan tohum (ilk operatör) için eşli bir geri alma komutu vardır.
- Prisma `down.sql`'i çalıştırmaz; `@jeeta/persistence-pg` içindeki **geri alma çalıştırıcısı** çalıştırır ve `_prisma_migrations` satırını da siler.
- **Genişlet / daralt kuralı.** Her migrasyon, bir önceki sürümün imajıyla da okunup yazılabilir olmalıdır: yalnız sütun ya da tablo eklenir; yeniden adlandırma ve silme, kod artık kullanmadıktan sonraki bir sürümde yapılır. Aksi hâlde "önceki imaja dön" adımı, yeni şemaya karşı çöken eski imajı başlatır. Güncelleme betiği, imajı geri almadan önce az önce uygulanan migrasyonların `down.sql`'ini çalıştırır.
- CI'da servis başına üç kapı: (1) her migrasyon dizininde iki dosya da var; (2) **bütün zincir** boş veritabanında up → down (ters sırada, iki kez) → up çalışır ve katalog anlık görüntüleri eşleşir; (3) Prisma şeması ile migrasyonlar arasında ileri eşlik.
- Migrasyon, servisin başlatma komutunun içinde değil, **ayrı tek seferlik adımda** çalışır; monitör bu adımı görür.

### 11.3 Saklama

Konuşma turları ve gözlem defteri süresiz (silme talebi dışında); gönderim ve inceleme defterleri (posta defterleri, telefon niyetleri) 180 gün; silme mezar taşları ve silme günlüğü süresiz; telefon eylem günlüğü ve kanıt dosyaları 30 gün; deneme kayıtları 90 gün; denetim kaydı 3 yıl; olay akışları 72 saat; outbox'ın gönderilmiş satırları 24 saat; `consumed_events` 7 gün; `processed_commands` 30 gün; monitör verisi §9.7'deki gibi. Saklama işleri gözetim altındaki işlerdir (kendi kalp atışları vardır); her servis kendi işini kendi planında kurar.

---

## 12. Dağıtım ve işletim

### 12.1 Topoloji

| Nerede | Ne | Nasıl |
|---|---|---|
| Docker Compose (tek köprü ağı) | PostgreSQL, NATS, cloudflared, `auth`, `mail`, `conversation`, `agent`, `monitor`, `gateway` (+ konsolun statik dosyaları) | `restart: unless-stopped`, sağlık denetimi, `init`, servise göre `stop_grace_period`, kök olmayan kullanıcı, salt-okunur kök dosya sistemi, boyut sınırlı günlük; imajlar özetle (`@sha256`) sabit |
| Ana makinede systemd | `jeeta-adb` (adb sunucusu: `adb -L tcp:localhost:5037 server nodaemon`, sabit `HOME`, sabitlenmiş platform-tools), `jeeta-appium`, `jeeta-phone` | `Restart=always`, `RestartSec=2`, başlatma sınırı yok; üçü de `jeeta-phone` kullanıcısıyla çalışır. `jeeta-phone` bekçiyle beslenen `WatchdogSec` kullanır; Docker'dan ve NATS'tan önce başlayabilir, ilk bağlantıyı bekler (§6.4'teki bekçi kuralı ona da uygulanır). Üçü de aynı platform-tools kurulumunu kullanır; ana makinede sabit bir Node 24 sürümü vardır |

- `phone` servisinin kurtarma merdiveni kök yetkisi ister; bunun için dar izinler verilir: `jeeta-phone` kullanıcısının yalnız `jeeta-adb` ve `jeeta-appium` birimlerini yeniden başlatmasına izin veren bir polkit kuralı; USB yetkilendirmesi ve çoklayıcı güç döngüsü için udev kuralları.
- `phone` servisinin tek derleme hattı vardır: CI imajı üretir; makinedeki güncelleme betiği uygulamayı imajdan çıkarıp birimi yeniden başlatır ve bir önceki sürümü geri dönüş için saklar. Telefon yığınının konteynere alınması, "USB'yi 20 kez çıkar-tak" deneyi konteynerde de 20/20 geçerse yeniden değerlendirilir.
- Hiçbir konteyner Docker soketine, kanıt dizinine ya da ana makinenin döngü adresine erişmez.

### 12.2 Donanım (sahibin sağlayacağı)

- Sürekli açık Linux makine (Ubuntu Server LTS, TPM'li), elektrik gelince kendiliğinden açılacak biçimde ayarlı.
- Kesintisiz güç kaynağı; **USB çoklayıcı da ona bağlanır** (makine ayakta kalıp telefon pilden çalışmasın).
- Android telefon. Öneri: **Pixel 8a ya da daha yenisi** — şarjı %80'de sınırlama özelliği (7/24 prizde duran pilin şişmemesi için), uzun güncelleme desteği, arka planda uygulama öldürmeyen sade Android. Satın alınan modelde şarj sınırının tuttuğu 72 saatlik deneyle doğrulanır.
- Port başına güç anahtarlamalı, kendi adaptörü olan USB çoklayıcı (isteğe bağlı ama önerilir): telefon servisi takılan USB bağlantısını portun gücünü kesip açarak kurtarabilir.
- İki numara: iş numarası (WhatsApp Business) ve prob numarası (WhatsApp); prob SIM'i etkin kalmalıdır.
- İş posta kutusu (SMTP + IMAP, uygulama parolasıyla) ve **farklı bir sağlayıcıda** prob posta kutusu; alarm e-postası için üçüncü, bağımsız bir hesap.

### 12.3 Telefonun bir kerelik kurulumu

Adım adım liste plan 05 ve runbook'tadır. Özü: fabrika ayarı → kilit ekranı yok → geliştirici seçenekleri + USB hata ayıklama, bu makinenin anahtarına kalıcı izin (`adb_allowed_connection_time=0`; varsayılan 7 günde izni düşürür) → sistem dili İngilizce → şarj sınırı %80 → Play ve sistem otomatik güncellemeleri kapalı → ekran zaman aşımı 60 sn, şarjdayken açık kalma kapalı (ekran her akışın başında uyandırılır) → animasyonlar kapalı → dört uygulama kurulur ve hesaplara girilir → bildirimler açık, iş sohbetleri sessizde değil, ekran üstü bildirim kapalı → WhatsApp Business'ın karşılama ve "dışarıdayım" otomatik mesajları kapalı → ADBKeyboard kurulu ve etkin (varsayılan değil) → §10.5'teki güvenlik maddeleri.

`jeeta-phone doctor` komutu makineden okunabilen her ayarı okur ve sapmayı raporlar; `doctor --fix` düzeltilebilenleri düzeltir. adb ile okunamayan maddeler (şarj sınırı, Play otomatik güncellemesi, WhatsApp Business otomatik mesajları, hesaplardaki iki adımlı doğrulama, SIM kilidi, uzaktan silme, disk şifreleme) **operatör beyanıdır**: `doctor` sorar, yanıtı tarihiyle kaydeder ve 90 günde bir yeniden sorar. Okunabilen ayarlar varsayılmaz, denetlenir; aynı denetimler K2 katmanında sürekli çalışır.

Pil ve ısı eşikleri: prizdeyken 5 dakikadan uzun şarj olmuyorsa `P2`; pil ≤ %30 ya da sıcaklık ≥ 40 °C ya da termal durum "ciddi" ise `P1`. Tümüyle boşalan telefon elektrik gelince kendiliğinden açılmayabilir (modele göre; deneyle saptanır); açılmıyorsa pano "telefon kapalı — elle açılmalı" der.

### 12.4 Ağ ve erişim

Ağ modeli §5.3'tedir. Makineye dışarıdan gelen port açılmaz. Konsola erişim: tarayıcı → Cloudflare (Access ile kimlik) → tünel → gateway. Yönetim (SSH) için ayrı bir VPN (Tailscale). E-posta IMAP ile, telefon adb ile okunur; ikisi de makineden dışarı doğru bağlantıdır, web kancası gerekmez.

### 12.5 Güncelleme

- CI her servisin imajını üretir, işleme özetiyle etiketler ve **imzalar** (cosign, anahtarsız; yalnız v2 iş akışından ve korumalı `jeeta2-*` etiketlerinden gelen imza geçerlidir).
- Makinede kendi barındırdığımız bir CI koşucusu **kurulmaz**: depo herkese açıktır ve çekme isteklerindeki kod canlı telefona ve posta kutularına ulaşabilirdi.
- Makinedeki `update.sh` çekme tabanlıdır ve **yalnız operatör çalıştırdığında** çalışır (zamanlayıcı yok): açık bir sürüm etiketi alır → özetlere çözer → her imzayı ve imzalayan kimliği doğrular → çeker → her servisin migrasyonunu tek seferlik adım olarak çalıştırır → servisleri sırayla yeniden başlatır → **monitörün anlık görüntüsü** yeşile dönene kadar en çok 180 saniye bekler (yeşil: yeniden başlatılan her servisin kalp atışı `up` ve o servisin K1 denetimlerinden hiçbiri `down` değil; `unknown` engel sayılmaz) → dönmezse az önceki migrasyonların `down.sql`'ini çalıştırır ve önceki imaja döner.
- v2 sürüm etiketleri `v` ile başlamaz (§13.3).

### 12.6 Yedek ve geri yükleme

- Saatlik, **küme düzeyinde tutarlı** fiziksel yedek (`pg_basebackup`, WAL dahil): altı veritabanı aynı ana aittir. Ek olarak günlük mantıksal döküm (`pg_dump`, veritabanı başına) — sürüm yükseltme ve tek bir veritabanını inceleme için; olağan geri yükleme fiziksel yedekten yapılır. İkisi de restic ile şifreli dış kopyaya gider; saklama politikası saatlik 48, günlük 30, aylık 12. Sır paketi §10.2'deki gibi; silme günlüğü dosyası ayrı yolda ve süresizdir (§10.4).
- Aylık **otomatik geri yükleme tatbikatı** (aynı makinede boş bir Postgres'e) ve üç ayda bir temiz makine tatbikatı (§10.2). Sınanmamış yedek, yedek değildir (v1'de hiç yedek yok).
- **Geri yükleme sırası.** (1) Küme tek bir tutarlı yedekten geri yüklenir; servisler arasında zaman farkı yoktur ve özel bir yeniden kurma komutu gerekmez. (2) Servisler başlamadan önce geri yükleme adımı AI kipini `RESTORE_HOLD` yapar (konuşma servisinin tek seferlik komutu): yedek anından sonra AI'ın gönderdiği yanıtlar kayıtlarımızda yoktur ve aynı mesaja ikinci kez yanıt verilmemelidir. (3) Servisler başlar; olağan düzenekler aradaki farkı kapatır: posta, geri yüklenen imleçten sonrasını kutudan yeniden okur; telefon, ekrandan yeniden gözler (yedek anından sonra bizim gönderdiğimiz mesajlar yabancı yankı görünür ve o konuşmaları duraklatır); uzlaştırıcılar yoldaki olayları tamamlar. Bu sırada gelen her tur `RESTORE_HOLD` nedeniyle otomasyonsuz saklanır ve kendiliğinden yeniden açılmaz. (4) Silme günlüğü yeniden uygulanır. (5) Operatör "insan bekliyor" listesini gözden geçirir ve AI'ı açar (`enable-ai`, step-up).
- Yedek ve tatbikat gözetim altındaki işlerdir: her iş sonucunu bir durum dosyasına yazar; monitör o dizini salt-okunur okur ve her işi kendi denetimi ve alarmıyla izler (§7.6).
- NATS akışları ve kanıt dosyaları yedeklenmez (akışlar geçicidir; kanıtlar 30 günde silinir).

### 12.7 Elektrik kesintisi ve yeniden başlatma

Hedef: elektrik gelince, insan dokunmadan, 3 dakika içinde her servis sağlıklı ve telefon probu yanıt verir durumda. Bunun için: makine kendiliğinden açılır, disk TPM ile açılır, bütün birimler açılışta etkindir, telefon kilit ekranı olmadan açılır ve uygulamalar kendiliğinden başlar, JetStream her yazıyı diske eşitler (onaylanmış olay kaybolmaz). Bu hedef plan 14'teki tatbikatla doğrulanır.

### 12.8 Runbook'lar (`v2/docs/runbooks/`)

Makine kurulumu; telefon kurulumu; posta kutusu bağlama; gündelik bakış; olay müdahalesi (halka başına "kırmızıysa ne yap"); ölü mektup; uygulama güncelleme penceresi; migrasyon geri alma; yedekten geri yükleme; sır kutusu anahtarı döndürme; operatör 2FA kurtarma; genel durdurma (konsoldan ve makineden); hesap kısıtlamasında yapılacaklar ve sohbet dışa aktarma; telefon kanalını resmî API'ye taşıma.

---

## 13. Test stratejisi

### 13.1 Katmanlar

| Katman | Neyi kanıtlar | Araç | CI'da |
|---|---|---|---|
| 0. Mimari uygunluk | Bağımlılık yönü, çerçevesiz çekirdek, yasak içe aktarmalar | dependency-cruiser + kaynak tarayan Jest testleri (v1 `*.arch.spec.ts` tekniği) | her itmede |
| 1. Alan | Saf kurallar: sınıflandırma, zincir başlıkları, `ReplyPolicy`, `LoopGuard`, gözlem eşleştirme, ayrıştırıcılar, durum makineleri | düz birim testi, sahte saat | her itmede |
| 2. Uygulama | Kullanım senaryoları, bellek içi adaptörlerle | her port için betikli sahte | her itmede |
| 3. Adaptör sözleşmesi | Gerçek şeye karşı: Postgres, NATS, GreenMail (SMTP/IMAP), Android emülatörü (yalnız adb/arayüz adaptörü, sahte bir mesajlaşma ekranıyla) | `@jeeta/test-kit`, süit başına şema | her itmede; emülatör hattı yalnız `v2/services/phone/**` değişince çalışır ve o zaman zorunludur |
| 4. Servis bileşeni | Bir servis, tek başına, gerçek veritabanı + sahte dış dünya | servisin kendi bağlama işlevi | her itmede |
| 5. Compose duman testi | Bütün servisler birlikte: posta girer → konuşma → betikli LLM → yanıt gerçek hattan çıkar → doğru zincir başlıklarıyla geri okunur; IDLE yolu; devralma üç yarış koşulunda AI'ı durdurur; genel durdurma | compose + GreenMail | her itmede |
| 6. Canlı prob | Gerçek hesaplarla uçtan uca | monitörün prob senaryoları (aynı kullanım senaryosu, gerçek adaptörlerle) | üretimde, sürekli |

Kurallar:

- **Her depo portunun tek bir sözleşme test takımı vardır** ve hem bellek içi sahteye hem Postgres adaptörüne karşı çalışır. v1'de sahte, Prisma'nın reddettiği bir sorguyu sekiz hafta kabul etmişti.
- **Her kanal geçidinin tek bir sözleşme test takımı vardır** (§7.3): e-posta ve telefon geçitleri aynı takımı geçer.
- Sözleşme ve duman hatları, altyapı eksikse CI'da **başarısız olur, atlamaz**. (v1'de Redis'siz geçen bir Redis testi var.)
- Duman testinde prob postası GreenMail'e betikli bir SMTP ön ucundan girer; ön uç, gerçek sağlayıcının damgalayacağı `Authentication-Results` (`dkim=pass; dmarc=pass`) başlığını ekler — yoksa prob kabul kuralı (§7.2) her probu `MARKER_LOST` yapardı. Gerçek sağlayıcıyla prob yalnız üretimde kanıtlanır.
- Saat, kimlik ve zamanlayıcı ilk işlemeden itibaren porttur; 1 saniyelik tık sahte saat ilerletilerek sınanır, gerçek zamanlayıcıyla değil.
- Posta adaptörleri açık bağlantı yapılandırması alır (`secure`, isteğe bağlı CA); sözleşme testleri GreenMail'e rastgele döngü portundan bağlanır. GreenMail'in IDLE ve STARTTLS desteği belirsizdir; IDLE ve yeniden bağlanma senaryoları için gerekirse ikinci bir test sunucusu (Dovecot) kullanılır.
- v1'in gerçek sunuculu döngü testindeki 13 senaryo ve gelen posta testindeki 25 senaryo taşınır; v1'in posta değişmezleri denetim listesi (`docs/reports/v2-reference/v1-maps/prior-decisions.md`, 47 madde) plan 06'da madde madde bir teste bağlanır.
- **v1'in hiç kanıtlamadığı şey ilk duman testidir:** AI'lı bir e-posta konuşmasının uçtan uca dönmesi.
- WhatsApp ve Instagram arayüz otomasyonu CI'da gerçek hesapla sınanamaz. Sürücüler arındırılmış arayüz dökümleri üzerinde birim testiyle, adb/arayüz adaptörü emülatörde sahte bir mesajlaşma ekranıyla, gerçeği ise yalnız üretimdeki prob hesapları kanıtlar. Emülatöre gerçek hesap girilmez. Bu sınır açıkça kabul edilir.

### 13.2 Mimari uygunluk kuralları (hepsi otomatik)

1. `domain/` ve `application/` yalnız izinli paketleri içe aktarır (§6.1).
2. Orada saat, ortam değişkeni, zamanlayıcı kullanılmaz.
3. Servisler arası içe aktarma yoktur.
4. v1 dizinlerinden içe aktarma yoktur.
5. `child_process`, nodemailer, imapflow, Anthropic SDK, WebdriverIO, NATS istemcisi ve üretilmiş Prisma istemcisi her serviste tek bir adaptörden içe aktarılır (tek istisna: `@jeeta/platform`'un systemd bekçi bildirimi).
6. Kiracıya ait her sorgu `tenantId` taşır.
7. Her migrasyon dizininde iki yarı da vardır.
8. Telefonda "Gönder"e basabilen kod yolu tek dosyadır; cihazı değiştiren her çağrı kira jetonu alır.
9. Çekirdek, kanal `transport` değerine göre dallanmaz; yalnız yeteneklere göre.
10. Her servisin env şeması ile compose/systemd şablonu eşleşir.
11. Konsolda tur verisinden ham `href` kurulmaz; `dangerouslySetInnerHTML` yoktur.
12. `PROBE` rolündeki posta kutusu için posta servisinde IMAP oturumu açılmaz.
13. Depoda gerçek kişisel veri taşıyan test verisi yoktur (tarama).
14. `process.env` yalnız `composition/config.ts` (ve `@jeeta/platform`'un ortam yükleyicisi) içinde okunur; portlar `application/ports/` altında arayüzdür.

Her kuralın kendi algılayıcı testi vardır ve muafiyetler sayıyla sabitlenir (v1 tekniği); muafiyet listesi boş başlar.

### 13.3 CI

Ayrı bir iş akışı dosyası (`.github/workflows/v2-ci.yml`), `v2/**` yol süzgeciyle, Node 24 üzerinde. v1'in `ci.yml` dosyasına dokunulmaz. Hatlar: tip denetimi + lint, mimari uygunluk, birim, sözleşme (Postgres + NATS + GreenMail), migrasyon gidiş-dönüş, compose duman, konsol birim + Playwright, emülatör; `jeeta2-*` etiketlerinde ayrıca sürüm işi (imaj üretimi ve imzalama, §12.5).

**Sürüm etiketi tuzağı.** v1'in üretim dağıtımı `v*.*.*` etiketiyle tetiklenir ve GitHub'da `*` "`/` dışında her karakter" demektir. `v2-0.1.0` gibi bir etiket **v1'i üretime dağıtır.** v2 etiketleri `v` ile başlamaz; biçim `jeeta2-<sürüm>` olur (ör. `jeeta2-0.1.0`).

---

## 14. Yol haritası

Her alt proje kendi başına çalışan, sınanabilir yazılım üretir ve kendi plan dosyasına sahiptir (`docs/superpowers/plans/2026-10-02-jeeta-v2-NN-<ad>.md`). Sıra, sahibin önceliğini izler: önce gözetim omurgası (telefonun canlılığı dahil) ve e-posta, sonra Instagram, sonra WhatsApp.

Planlar yazılmadan önce geçilen kapı: `docs/v2/contracts.md` bu belgeyle uzlaştırılır (çelişkide bu belge geçerlidir). Plan 01 büyük olduğu için sırayla yürütülen üç dosya hâlinde yazılır: `01a` (çalışma alanı ve saf kütüphaneler, sözleşme paketi), `01b` (bus, kalıcılık, platform, altyapı, servis şablonu), `01c` (mimari kurallar, test düzenekleri, CI). Planların dizini ve yürütme sırası `…-00-roadmap.md` dosyasındadır.

| # | Plan | Ürettiği | Bağlı olduğu |
|---|---|---|---|
| 01 | Temel | Araç zinciri kanıtı, `v2/` çalışma alanı, ortak kütüphaneler (kanal geçidi sözleşme test takımı dahil), compose altyapısı (Postgres, NATS + izinler), servis şablonu, mimari testler, migrasyon araçları, CI (test verisi taraması dahil) | — |
| 02 | Auth servisi | Operatör girişi, TOTP, dönen oturumlar, step-up (`stepUpAt`), JWT + anahtar yayını ve döndürme, risk kabul kaydı | 01 |
| 03 | Monitör servisi | Kalp atışı toplama, örnekleyici/değerlendirici, durum makinesi, bağımlılık grafiği, olaylar, bellek-önce alarm, alarm kanalları (`alert_channels`), ölü adam anahtarı, ölü mektup izleme ve yeniden sürme, hop süresi toplayıcı ve `timeline` sorgusu, HTTP anlık görüntü | 01 |
| 04 | Gateway + konsol kabuğu | Giriş (çerezler, Access denetimi, step-up), tünel + Access kurulumu, tek SSE akışı, canlı pano, Kurulum ekranının ilk bölümleri (alarm kanalı kurulumu ve denemesi, 2FA, Meta riski kabul kaydı) | 02, 03 |
| 05 | Telefon canlılığı ve cihaz deneyleri | `jeeta-adb` ve `jeeta-appium` birimleri, `phone` servisi iskeleti (cihaz durumu, pil, sıcaklık, adb gidiş-dönüşü, risk kabul kapısı; ürün kodunda arayüz otomasyonu yok), `doctor`, telefon kurulum runbook'u, §7.5'teki 1–6. ve 9. deneylerin tek kullanımlık betiklerle yapılıp sonuçlarının kaydedilmesi | 01, 03; 2–6. deneyler için 04 (risk kabul kaydı) |
| | **Kilometre taşı M1 — gözetim omurgası canlı:** konsolda her halka ve telefon saniyelik görünür; bir konteyner durdurulunca (yeniden başlatılmadan) ≤ 8 sn'de konsolda kırmızı; bir süreç 10 dakikada 3 kez öldürülünce ≤ 60 sn'de Telegram `P1`; USB çekilince ≤ 6 sn'de kırmızı; makine kapatılınca nabız servisi alarm verir | | |
| 06 | Posta servisi | Posta kutusu bağlama, gelen hat (tutulan bağlantı, NOOP kanıtı, süpürme, kimlik kuralı, prob işareti), giden hat (defter, deneme günlüğü, çit, tipli sonuç), posta kutusu sağlığı, silme tüketicisi ve mezar taşı | 01 |
| 07 | Konuşma servisi | Kişi, konuşma, tur; giriş ve otomasyon kararı; `SendTurn` ve yeniden deneme; `ReplyPolicy`, `LoopGuard`; gönderim çiti; devralma ve yeniden tetikleme; AI kipi; genel durdurma ve `jeeta stop-all`; bildirim eki; operatörün dikkati; silme (`erase-contact`, silme günlüğü) | 01, 06 (sözleşme) |
| 08 | Ajan servisi | Deneme + kira + epoch, karar komutu (`REPLY / DECLINE / HANDOFF`), `mark-waiting`, istem/geçmiş kurucuları, bilgi + marka, LLM portu, ret kodları, `WAITING_LLM`, uzlaştırıcı, silme tüketicisi, yanıt kalitesi değerlendirme takımı | 01, 07 |
| 09 | E-posta uçtan uca | Monitörde e-posta probları ve başarısızlık sınıflaması; konsolda konuşma ekranı ("insan bekliyor" listesi dahil), devralma, genel durdurma düğmesi, hop zaman çizelgesi, posta kutusu kurulumu, AI profili, bildirim metinleri ve bilgi belgeleri; compose duman testi | 03–08 |
| 10 | İşletim temeli | Makine kurulum runbook'u, sırlar ve çevrimdışı anahtar, sürüm iş akışı (imaj üretimi ve imzalama), `update.sh` (imza doğrulama, geri alma), yedek + geri yükleme tatbikatı (silme günlüğü dahil), disk bütçesi, internete bakan yolun güvenlik gözden geçirmesi | 01–09 |
| | **Kilometre taşı M2 — e-posta konuşması uçtan uca (sahibin 1. önceliği):** müşteri yazar, AI aynı zincirde yanıtlar, operatör devralır (üç yarış koşulunda sıfır AI mesajı); prob döngüyü kanıtlar; en az bir bilgi belgesi konsoldan yüklenmiş; yedek geri yüklenmiş. **Gerçek müşteri trafiğinden önce:** KVKK yurt dışı aktarım işleri (§15.3) | | |
| 11 | Telefon mesajlaşma çekirdeği | Appium + ham adb adaptörleri, cihaz kirası (çitli), niyet + önceden-yazılan günlük, gözlem defteri ve eşleştirme, bildirim okuyucu, diyalog politikası, sürüm kapısı ve kanarya kipi, kanıt deposu, silme tüketicisi ve filigran mezar taşı, konsolda telefon ekranı; sürücü çatısı ve yedek yol tatbikatı (sahte mesajlaşma ekranıyla emülatörde kanıtlanır) | 05, 07 |
| 12 | Instagram DM | Instagram sürücüsü (cihaz deneylerinde kaydedilen arındırılmış dökümlerden), mesaj isteği kabulü, prob (Instagram Lite), kanarya ve gerçek uygulamada yedek yol tatbikatı | 08, 11 |
| | **Kilometre taşı M3 — Instagram DM (2. öncelik)**; önkoşul: Meta riski kabul kaydı (en geç plan 05'in 2–6. deneylerinden önce alınır) | | |
| 13 | WhatsApp | WhatsApp Business sürücüsü, prob (WhatsApp), kanarya ve gerçek uygulamada yedek yol tatbikatı | 08, 11 |
| | **Kilometre taşı M4 — WhatsApp (3. öncelik)** | | |
| 14 | Sağlamlaştırma | Kurtarma merdiveninin tamamı (USB güç döngüsü dahil), elektrik kesintisi tatbikatı, temiz makine tatbikatı, alarm ayarı, 72 saatlik dayanıklılık testi, sır kutusu anahtarı döndürme, runbook'ların tamamı | hepsi |
| | **Kilometre taşı M5 — 7/24 işletime hazır** | | |

Sıralama notları:

- Sahip Instagram'ı WhatsApp'tan önce saydı, sıra öyle bırakıldı. Teknik olarak WhatsApp daha kolaydır (metin bağlantıyla gelir, kimlik telefon numarasıdır); cihaz deneyleri Instagram Lite'ın sürülemediğini gösterirse 12 ile 13'ün yer değiştirmesi mantıklıdır ve yalnız bu iki planı etkiler.
- Plan 05 telefonun **canlılığını** M1'e taşır (sahibin ilk cümlesi telefonu bağlayıp 7/24 izlemektir) ve cihaz deneylerini erkene alır; deneylerin sonucu plan 11–13'ün dallarını belirler (§7.5). Meta uygulamalarına dokunan deneyler risk kabul kaydını bekler; kabul ertelenirse o deneyler plan 11'in başına kayar ve M1 onlarsız tamamlanır.
- Her servis planı kendi saklama işini (§11.3) kurar; silme talebinin her servisteki yarısı o servisin planındadır (06, 07, 08, 11).
- Planlar ayrıntı düzeyinde eşit değildir ve bunun nedeni bilinçlidir: 01–10 bugün bilinenlerle adım adım yazılabilir. 12 ve 13'teki seçiciler ve ayrıştırıcılar plan 05'te kaydedilen (arındırılmış) arayüz dökümlerinden türetilir; henüz görülmemiş bir ekranın seçicisini plana yazmak uydurmak olurdu. O planlar, dökümü nasıl kaydedeceğini, nasıl arındıracağını ve seçici zincirini ondan nasıl türeteceğini adım adım tarif eder.

---

## 15. Riskler ve açık varsayımlar

### 15.1 Riskler

| # | Risk | Olasılık / etki | Azaltma |
|---|---|---|---|
| R1 | WhatsApp iş numarası ya da Instagram hesabı Meta tarafından kısıtlanır/kapatılır | orta / yüksek | §10.3 korkulukları; yazılı risk kabulü; resmî API önerisi; sohbet dışa aktarma prosedürü |
| R2 | Uygulama güncellemesi seçicileri bozar; yanlış sohbete yazma ya da mesaj kaçırma | kesin (zaman içinde) / yüksek | sürüm kapısı ve kanarya kipi, alıcı ve metin doğrulama, seçici zincirleri, kayıtlı dökümlerle test, gözetimli güncelleme penceresi |
| R3 | Müşteriye çift mesaj ya da yanlış kişiye mesaj | düşük / yüksek | önceden yazılan günlük, `UNCONFIRMED` yeniden denenmez, çitli cihaz kirası, yalnız güçlü kimliğe gönderim, gözlem defteri, deneme kirası ve benzersiz dizinler |
| R4 | Tek makine tek hata noktası (makine, elektrik, internet, telefon) | orta / yüksek | dış nabız servisi, UPS, yedek + tatbikat, kendiliğinden açılma; telefon için kurtarma merdiveni |
| R5 | Telefonun fiziksel sağlığı: 7/24 şarjda pil şişmesi, ısı | orta / orta | %80 şarj sınırı, sıcaklık izleme ve alarm, aylık gözle denetim |
| R6 | Sağlayıcı, sık giriş yüzünden posta kutusunu kilitler | düşük / yüksek | K1'de giriş yok; tek tutulan bağlantı; saatte en çok 12 giriş; kimlik doğrulama hatasında gönderim hattı durur |
| R7 | Prob trafiği spam ya da otomasyon sinyali sayılır; prob hesabı kapanır ve gözetim kör kalır | orta / orta | düşük sıklık, yalnız prob ↔ iş çifti, e-postada günlük sınırın ≤ %5'i; prob kaybı ayrı sınıflanır ve ayrı alarmdır |
| R8 | İstem enjeksiyonu ya da sahte gönderici: AI, saldırganın seçtiği adrese saldırganın metnini gönderir | orta / yüksek | yanıt adresi kanıtlanmış olmalı, ilk-temas kuralı ve sınırı, metin veri olarak işaretlenir, tek araç, ajan serbest eylem yapamaz |
| R9 | AI yanlış ya da uydurma bilgi verir | orta / orta | bilgi tabanına dayandırma, "bilmiyorsan devret", yanıt kalitesi değerlendirme takımı, operatör devralması |
| R10 | Sır kutusu anahtarı ya da makine kaybolur | düşük / yüksek | sahibin elindeki çevrimdışı anahtara şifreli dış yedek; temiz makine tatbikatı; disk şifreli |
| R11 | Model emekli olur ya da API kesilir | orta / orta | model kimliği yapılandırmada, devre kesici, `WAITING_LLM` + en uzun gecikme sonunda insana devir |
| R12 | v1 ile aynı posta kutusu ya da aynı telefon iki sistemce kullanılır | düşük / yüksek | bağlama ekranında soru + runbook; telefon v1 köprüsüyle eşleştirilmez |
| R13 | Açık depoya müşteri verisi sızar (test verisi, CI çıktısı) | düşük / yüksek | arındırma betiği, CI'da tarama, CI çıktısı yüklememe |
| R14 | KVKK yurt dışı aktarım yükümlülüğü atlanır | orta / yüksek | ilk gerçek müşteri mesajından önce tamamlanacak işler listesinde (§15.3) |
| R15 | E-postada işletme sahibi kendi istemcisinden yanıtlar; AI da yanıtlar (çift yanıt) | orta / düşük | açılışta kabul edilen sınır (§4.2 T20); konsolda ve runbook'ta yazılı; sonraki fazda "Gönderilenler" eşitleme |
| R16 | Kapsam tek kişi için büyük: yedi servis, on dört plan | orta / orta | fazlama; her kilometre taşı kendi başına değer üretir; M2 (e-posta) telefon mesajlaşması olmadan da tamdır |
| R17 | Yeni araç sürümleri (Prisma 7, pnpm, NATS istemcisi) v1'de sınanmamış | orta / düşük | Temel planından önce araç zinciri gerçekten çalıştırılarak kanıtlandı; sürümler tam sabit |
| R18 | Telefonu eline alan hesaplara erişir (kilit ekranı yok) | düşük / yüksek | fiziksel güvenlik; §10.5'teki zorunlu maddeler; uzaktan silme |

### 15.2 Denenerek doğrulanacak varsayımlar

Bu tasarım kaynak koddan ve belgelerden çıkarıldı; araç zinciri dışında hiçbir şey gerçek telefonda ya da hedef makinede çalıştırılmadı. Aşağıdaki varsayımlar ilgili planın **ilk görevlerinde** deneyle doğrulanır; geçme ölçütleri araştırma notlarındadır. Bir ölçüt bu belgeyle çelişirse bu belge geçerlidir (örnek: kısıtlama ekranı metinleri, cihazın sabitlendiği dilde — İngilizce — kaydedilir).

| Alan | Örnek varsayımlar | Nerede |
|---|---|---|
| Telefonda mesajlaşma | Bildirim dökümü mesaj metnini ve kararlı konuşma kimliğini veriyor; `wa.me` bağlantısı iş uygulamasında açılıyor ve Türkçe metin birebir geliyor; `setValue` Gönder'i etkinleştiriyor; Instagram Lite sürülebiliyor | `research/android-messaging-automation.md` §6 → plan 05 |
| Cihazın 7/24 işletimi | adb yetkisi yeniden başlatmadan ve 8 günden sonra da duruyor; şarj sınırı tutuyor; kilit ekransız yeniden başlatmada uygulamalar kendiliğinden çalışıyor; USB güç döngüsü cihazı geri getiriyor | `research/android-24x7-ops.md` §6 → plan 05, 14 |
| Platform | En az yetkili NATS kullanıcıları belgelenen akışları yürütebiliyor; outbox aktarıcısı öldürülünce olay tam bir kez işleniyor; SSE tünelden gecikmesiz akıyor; elektrik kesintisinden sonra her şey 3 dakikada sağlıklı | `research/platform-stack.md` §6 → plan 01, 04, 10, 14 |
| E-posta gözetimi | Ağ kesilince 45 saniyede kırmızı, bağlantı dönünce kaçan postalar bir kez alınıyor; 30 saniyelik NOOP ve 60 saniyelik EHLO sağlayıcıyı rahatsız etmiyor; prob postası gereksiz klasörüne düşmüyor; aktarıcılar prob başlığını silmiyor | `research/supervision-stack.md` §6 → plan 06, 09 |
| Uyum | Devralma yarışında (üç koşul) 100 denemede 0 AI mesajı; vazgeçme tek onayla susturuyor; genel durdurma 1 saniyede durduruyor | `research/im-automation-risk.md` §6 → plan 07, 09 |

### 15.3 Sahibin yapması ve karar vermesi gerekenler

Kod yazımını engellemez; ilgili kilometre taşından önce gerekir.

| Ne | Ne zaman |
|---|---|
| Sürekli açık makine ve UPS | M1'den önce |
| Telefon (öneri Pixel 8a+) ve güç anahtarlamalı USB çoklayıcı | M1'den önce (plan 05) |
| Telegram botu, ntfy konusu, healthchecks.io hesabı, alarm e-postası için bağımsız bir hesap | M1 |
| v1'den ayrı bir alan adı (ya da alt alan) + Cloudflare Tunnel ve Access | M1 (plan 04) |
| Dış yedek deposu (S3 uyumlu) ve çevrimdışı saklanacak şifreleme anahtarı | M2'den önce (plan 10) |
| Anthropic API anahtarı | M2 |
| İş posta kutusu (SMTP + IMAP parolası) ve farklı sağlayıcıda prob posta kutusu; iş kutusu v1'den ayrılmış olmalı | M2 |
| **KVKK: dil modeli sağlayıcısıyla standart sözleşme ve Kurul bildirimi; aydınlatma metni** | ilk gerçek müşteri mesajından önce |
| Prob için ikinci numara (SIM/eSIM), Instagram prob hesabı; hesaplarda iki adımlı doğrulama | M3'ten önce |
| **Meta şartlarına aykırılık riskinin yazılı kabulü** (§10.3) | Meta uygulamalarına dokunan ilk cihaz deneyinden önce (plan 05); ertelenirse o deneyler plan 11'in başına kayar |
| Karar: resmî Instagram/WhatsApp API'si önerisi (§10.3) kabul ediliyor mu | istenildiği zaman; kabul edilirse ayrı plan yazılır |

---

## 16. Bilinçli olarak yapılmayanlar ve genişleme noktaları

**Yapılmayanlar:** çok kiracılı özellikler; operatörün yeni konuşma başlatması (yalnız gelen konuşma yanıtlanır); CRM (lead, satış hattı), kampanyalar, reklam, sosyal yayın, telefon/çağrı, faturalama, siteler, kurslar, MCP bağlayıcısı; v1 verisinin taşınması; Meta resmî API adaptörleri (öneri, §10.3); OAuth ile posta alma (XOAUTH2); e-postada "Gönderilenler" klasörü eşitleme (dış yanıtı görme); pazarlama iletisi; grup konuşmaları; medya gönderimi; Kubernetes; Redis; ayrı metrik/pano yığını (Prometheus + Grafana); iOS; algılanmayı atlatma teknikleri.

**Genişleme noktaları (kod yazılmadan açık bırakılan kapılar):**

- Kanal geçidi kayıt defteri `(kanal, taşıma)` ile anahtarlıdır → `WHATSAPP/meta-cloud-api` ve `INSTAGRAM/meta-messaging` sonradan eklenir; v1 adaptörlerinin içi (`whatsapp-cloud.adapter.ts`, `meta-messaging.adapter.ts`) o gün kopyalanır.
- `NotificationSource` portu → kendi bildirim dinleyici uygulamamız.
- `MailTransport` ve `MailboxReader` portları → Gmail API / Graph / XOAUTH2; `SyncFolder` klasörle parametrelidir → "Gönderilenler" eşitleme (v1'in yankı kuralları: `inbound/email-sent-poll.service.ts`).
- `LlmPort` → başka model ya da yerel çıkarım.
- Cihaz kayıt defteri birden çok cihazı destekler → ikinci telefon (prob cihazı ya da ikinci işletme).
- Yeni bir servis (ör. raporlama) kendi izdüşümünü, sahibi olan servisin sorgu arayüzünden kurar, sonra akışı izler (akışlar 72 saatliktir; geçmiş oradan okunmaz).

---

## Ek A. v1'den taşıma haritası (özet)

Ayrıntı — dosya, satır aralığı, her dosyanın düzenleme listesi — `docs/reports/v2-reference/v1-maps/` altındaki on bir haritada ve ilgili planlardadır. Taşıma her zaman **kopyadır**; v1 dosyası değişmez. Bir planın yürütülebilmesi için haritalar gerekmez; kaynak her zaman v1 dosyasının kendisidir.

| Hedef | v1 kaynağı | Biçim |
|---|---|---|
| `@jeeta/kernel` | `backend/src/common/retry.util.ts`, `util/with-timeout.ts`, `util/email-address.ts`, `marketing/utils/lead-normalize.ts` | `Clock`/`Sleeper` alacak biçimde, strict düzeltmeleriyle |
| `@jeeta/crypto` | `backend/src/common/crypto/secret-box.helper.ts` | anahtar enjeksiyonu, anahtar kimliği + ek veri |
| `@jeeta/persistence-pg` | `backend/src/modules/outbox/*`, `marketing/scheduling/scheduled-job*.ts`, `common/scheduling/advisory-lock.ts` | ürün politikası SQL'i silinir, benzersiz dizin eklenir, tıkı saniyeye iner |
| `@jeeta/platform` | `backend/src/common/logging/*`, `modules/metrics/*`, `modules/health/*`, `common/middleware/request-id.middleware.ts` | `service` etiketi, üç değerli sağlık, örnekleyici/değerlendirici |
| `@jeeta/test-kit` | `backend/test/e2e/email-live-loop.realdb.e2e-spec.ts` (docker, GreenMail, posta üreticileri), `*.arch.spec.ts` (tarayıcı araçları), `migration-roundtrip.realdb.e2e-spec.ts` | genelleştirilir |
| auth | `modules/platform/services/platform-auth.service.ts`, `prisma/seed-platform-operator.ts`, `marketing/util/totp.ts`, `modules/mcp-oauth/mcp-oauth-token.service.ts` (algoritma), `mcp-oauth.crypto.ts` | kullanım senaryosu + portlara ayrılır |
| mail (giden) | `channels/outbound/{mail-class,smtp-error,outbound-mail.types}.ts`, `email-message-id.ts`, `email-oauth.sender.ts:95-296` (RFC 822 kurucu), `message-sender.service.ts:60-71,526-576`, `outbound/mail-log.service.ts`, `adapters/email.adapter.ts:170-350`, `compliance/suppression.service.ts` | saf modüller kopya; servisler porta çevrilir |
| mail (gelen) | `channels/inbound/*`, `email-imap-poll.service.ts:559-905`, `email-imap-idle.service.ts`, `adapters/email.adapter.ts:395-461` (gelen ayrıştırma), `imap-target.ts`, `mailbox-health.service.ts:97-125`, `email-reply-text.ts`, `email-config.util.ts` | algoritma aynen, durum makinesi ve kimlik kuralı yeni |
| conversation | `channels/conversation-ingress.service.ts:122-228,486-784`, `message-sender.service.ts:145-426`, `conversations.service.ts:197-244`, `channel-adapter.interface.ts`, `message-receipt.service.ts:37-59`, `inbound/optout-keywords.ts` | sıra korunur, Lead/kredi/kota çıkarılır, çit ve kilit eklenir |
| agent | `conversation-ai-engine.service.ts` (istem ve geçmiş kurucuları, kapılar), `ai-decline-reason.ts`, `ai/knowledge.service.ts`, `brand-brain/brand-context.service.ts:35-69`, `ai/anthropic.service.ts` (devre kesici) | saf işlev olarak çıkarılır |
| phone | `devices/device-commands.ts`, `desktop/src/ui-dump.ts`, `desktop/src/adb.ts` | genişletilir; alıntılama kuralı ve başarı işaretleri eklenir |
| console | `frontend/src/components/ui/*`, `index.css`, `tailwind.config.js`, `features/marketing/api/marketingApi.ts` (tek uçuşlu yenileme), `git 47fcb8af:…/inbox/ThreadPane.tsx`, `settings/devices/DevicesPage.tsx`, `accounts/EmailChannelDialog.tsx`, `settings/EmailHealthCard.tsx` | kopya + düzenleme |

## Ek B. Sözlük

- **Kanal:** müşteriyle konuşma yolu — `EMAIL`, `WHATSAPP`, `INSTAGRAM`. **Taşıma:** kanala nasıl ulaşıldığı — `smtp-imap`, `phone`.
- **İş hesabı / prob hesabı:** müşterinin yazdığı hesap / yalnız döngüyü sınamak için kullanılan ikinci hesap.
- **Tur:** tek mesaj. **Yankı (ECHO):** hesaptan çıkan, bizim göndermediğimiz mesaj.
- **Hop:** bir turun bir servisten ötekine geçişi; süresi ölçülür.
- **Port / adaptör:** uygulama çekirdeğinin sahip olduğu arayüz / onun teknolojiye özel uygulaması. Ağ portu kastedildiğinde "TCP portu" yazılır.
- **Defter:** bir işin kaydı — gönderim defteri, inceleme defteri, gözlem defteri, eylem günlüğü. "Neden" sorusunun yanıtı her zaman bir defter satırındadır.
- **Kira:** tek tutanı olan, süreli hak — cihaz kirası, yanıt denemesi kirası. **Çit (fencing):** kirası düşmüş birinin geç kalan işini reddeden sayaç.
- **Niyet:** telefonda yapılacak bir işin kalıcı kaydı; körlemesine yeniden oynatılmaz.
- **Gönderim çiti:** geri dönüşü olmayan adımdan hemen önce konuşma servisinden alınan izin.
- **Yanıtsızlık nedeni (`noReplyReason`) / bekleme nedeni (`pendingReason`):** bir gelen turun neden yanıtlanmadığının ya da neyi beklediğinin kaydı. **Dikkat (`attention`):** konuşmanın insan beklediğinin kaydı.
- **Mezar taşı:** silinen ya da iptal edilen bir şeyin, geri gelmesini engelleyen içeriksiz izi.
- **Örnekleyici / değerlendirici:** IO yapan ölçüm / belleği okuyan saf hüküm.
