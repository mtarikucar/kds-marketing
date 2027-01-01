# Jeeta

Bir işletmenin müşteri yolculuğunu, aday bulmaktan satış sonrası desteğe kadar, ajanların ve kişilerin
birlikte çalıştığı modüllerle yürüten platform. Parantez içi, kavramın koddaki adıdır.

Ekranlar yalnızca İngilizcedir; bir kavramın ekrandaki adı `rust/panel/src/i18n/en.json`'dadır. Buradaki
Türkçe adlar tarik ile yazışırken ve konu başlıklarında kullanılır.

## Language

### Yapı

**Çalışma alanı** (`workspace`):
Bir işletmenin Jeeta'daki kapalı alanı; her kayıt tek bir çalışma alanına aittir.
_Avoid_: hesap, tenant, müşteri

**Modül** (`module`):
Tek bir işin veritabanı ve işlevleri. Başka hiçbir **Modül** olmadan da çalışır.
_Avoid_: sayfa, bölüm, özellik

**Akış** (`flow`):
**Modüllerin** birbirini nasıl beslediğini gösteren grafik. İki **Modül** arasındaki ok, birinin yazdığı
**Konuyu** ötekinin dinlemesinden doğar.
_Avoid_: otomasyon, workflow

**Görünüm** (`flow view`):
**Akışın** yalnız bir işe bakan hâli: adı ve içindeki **Modüller**. Gerçekten geçen **Kayıtlardan**
kendiliğinden bulunur ya da biri kaydeder; **Modüllerin** yaptığı işi değiştirmez.
_Avoid_: süzgeç, iş (o, tek bir çalışmadır)

**Parça** (`piece`):
**Akıştan** geçen tek bir şey (bir fikir, aday, dosya, sipariş): birbirinden yapılmış **Kayıtların** sonuncusu.
Yolu, **Kayıtların** hangi **Kayıttan** yapıldığından okunur.
_Avoid_: iş (o, tek bir çalışmadır), öğe

**Kayıt** (`flow record`):
Bir **Konuya** yazılan, **Türü** belli tek iş parçası (fikir, materyal, aday, satış…). Kimin
okuyacağını yazan bilmez.
_Avoid_: event, mesaj

**Kendi alanı** (`own field`):
İşletmenin bir **Modülün** kaydına eklediği alan: adı, türü ve sırası. Modülün kodu onu tanımaz; listeden
çıkarılan alanın yazılmış değerleri durur, geri konunca geri gelir.
_Avoid_: özel alan, etiket

**Konu** (`topic`):
**Kayıtların** yazıldığı adlı kanal (Aday, Ham aday, Fuar ziyaretçisi…). İsteyen **Modül** yazar,
isteyen dinler; yazan ile dinleyen birbirini adıyla tanımaz. Bir türün birden çok konusu olabilir.
_Avoid_: kuyruk, kanal (o, müşteriyle konuşulan yerdir)

**Tür** (`type`):
Bir **Kaydın** alanlarının ortak tanımı (aday: ad, telefon, e-posta…). **Modüllerin** dışında durur ve
yalnızca isteğe bağlı alan eklenerek değişir.
_Avoid_: format, şema

**Giriş, çıkış** (`port`):
Bir **Modülün** bir **Konudaki** ucu: giriş dinler, çıkış yazar. Hazır modüllere de eklenir ve sökülür.
Bir **Ajanın** ya da bağlı bir aracın da modülsüz, kendi adına ucu olur.
_Avoid_: bağlantı (o, dışarıdaki bir hesaptır)

**Servis** (`service`):
Adı, istek **Türü** ve cevap **Türü** belli bir soru. Soran, kimin cevapladığını bilmez; cevaplayan (bir
**Modül**, bir **Ajan** ya da bağlı bir araç) değişince soran değişmez.
_Avoid_: hizmet, uç nokta

**İş** (`job`):
Süren, ilerlemesini söyleyen ve durdurulabilen tek çalışma: bir **Servise** sorulan soru, elle istenen bir
araştırma ya da bir materyal üretimi.
_Avoid_: görev (o, bir kişinin yapacağıdır), süreç

**Ajan** (`agent`):
Jeeta'ya dışarıdan bağlanıp **Modüllerin** işini yapan yapay zekâ (Claude, Codex, Gemini…).
_Avoid_: bot, asistan

**Kaynak** (`source`):
Bir **Modülün** bir **Konusunu** tek yönlü besleyen ya da ondan alan dış hizmet ya da araç: API, MCP
sunucusu, veri tabanı. Modüle değil, konunun üstüne konur; kod değişmeden başkasıyla değiştirilir.
_Avoid_: entegrasyon, eklenti

**Bağlantı** (`connection`):
Bir **Modülün** adına iş gördüğü dış hesap (Instagram, e-posta kutusu, reklam hesabı). Bir **Konuyu**
getirir, birini götürür: Gelen kutusunda mesaj gelir, cevap gider.
_Avoid_: kaynak (o, tek yönlüdür), entegrasyon

**Yer** (`seat`):
Bir **Modülde** işi yapanın oturduğu yer; bir **Ajan** ya da bir **Kaynak** oturur.
_Avoid_: atama, rol

**Kendi modülü** (`own module`):
Bir işletmenin **Ajanının** yalnız o işletme için yazdığı **Modül**. Kapalı bir kutuda çalışır.
_Avoid_: eklenti, özel kod, script

**Öneri** (`proposal`):
**Kendi modülünde** yapılacak, kopyada denenmiş ama sahibinin henüz evet demediği değişiklik.
_Avoid_: taslak, sürüm

**Uyarı** (`alert`):
Bir **Kendi modülünün** şu an doğru olduğu sürece gösterdiği, bir kişinin bir şey yapmasını isteyen satır.
_Avoid_: bildirim, hata

**Vitrin** (`showcase`):
**Akışa** eklenecek bütün **Modüllerin** durduğu yer: Jeeta'nın hazır modülleri ve işletmelerin birbirine
sunduğu kendi modülleri. Sunulan **Modülün** tarifi ve varsa kodu gider, **Kayıtlar** gitmez; her sürüm onaycının
evetiyle çıkar. Ekrandaki adı **Store**.
_Avoid_: pazar yeri

**Denetim** (`inspection`):
Bir **Vitrin** sürümünün onaycıdan önce kendiliğinden geçtiği, herkes için aynı olan kıstaslar. Kalan gönderilemez,
geçen onaycıyı bekler; makinenin karar veremediği satırları onaycı okur.
_Avoid_: inceleme (o, onaycının işidir)

**Durdurulan sürüm** (`stopped version`):
Kendi kodunu çalıştıran bir **Vitrin** **Modülünün**, onaycının nedenini yazarak bütün işletmelerde birden
durdurduğu sürümü. **Kayıtlar** kalır; onaycı izin verince ya da yeni sürüm gelince yine çalışır.
_Avoid_: kaldırılan, geri çevrilen (bunlar satışı bitirir, çalışanı durdurmaz)

**Sürümünde kalan modül** (`kept version`):
Alan işletmenin yeni sürümlerini kendiliğinden almadığı, **Vitrinden** gelen **Modül**. Öbürlerine, yapabileceği
artmayan yeni sürüm kendiliğinden gelir; artanı sahibin evetini bekler.
_Avoid_: sabitlenen modül (o, menüde duran modüldür)

**Tanınan satıcı** (`known seller`):
Kim olduğunu onaycının bir kez doğruladığı satıcı işletme. Kendi kodunu çalıştıran **Modülü** ancak o zaman **Vitrine**
çıkar. İşletmeye yeni bir sahip gelince yeniden doğrulanır; o güne kadar yeni sürümleri kendiliğinden gitmez.
_Avoid_: onaylı satıcı

**Kalan kayıtlar** (`kept records`):
**Vitrinden** gelen bir **Modülün** işletmede tuttuğu kayıtlar. **Modül** kaldırılınca 30 gün daha durur, okunur ve
yeniden alınırsa ona geri döner; sonra bütün kopyalarıyla silinir.

**Kendi başına yeterlik** (`quality`):
Her **Modülün** cevapladığı aynı 22 soru: tek başına ayakta kalıyor mu, tek başına geri alınıyor mu, **Kayıtları**
dışarı çıkıyor mu gibi. Cevap var, kısmen, yok ya da denenmedi (`unproven`: yapıldı, gerçek kullanımda görülmedi)
olur ve nedenini söyler. Hazır **Modüller** için Jeeta, **Kendi modülü** için altı soruyu yapan işletme (`maker`) cevaplar.
_Avoid_: puan, kalite skoru

**Pay** (`share`):
Bir **Modülün** ortak kaynaktan (veritabanı bağlantıları) aynı anda en çok kullanabildiği kısım. Payı dolan
**Modülün** işi sırasını bekler, öbürleri beklemez.
_Avoid_: kota, limit

**Kurulum** (`copy`):
Bir **Modülün** aynı işletmede bir kez daha, ötekilere kapalı duran hâli: kendi kayıtları, müşterileri, hesapları,
**Bilgi bankası** ve kuralları var. Sayısı sınırsızdır. İçeriden bakınca bir **Oda**dır. Birinde olan, ötekine yalnız
bir kişinin kurduğu bir **Hat** ile geçer.
_Avoid_: marka, kopya çalışma alanı, ikinci kurulum

**Oda** (`room`):
Bir **Kurulumun** durduğu yer: işletmenin altında, kendi başına bir çalışma alanı. İşletmenin kişileri ve **Ajanları** orada da
çalışır; oda onları okur, değiştiremez.
_Avoid_: alt işletme, kiracı

**Hat** (`wire`, `link`):
Bir kişinin iki **Modül** ya da iki **Kurulum** arasına çektiği bağ: birinin ürettiği bir kayıt türü ötekine onun üzerinden
gider. Çekilmemişse hiçbir şey geçmez.
_Avoid_: entegrasyon, senkronizasyon

**Kayıt görüntüsü** (`snapshot`):
Bir yerleşik **Modülün**, geri konabilen kayıtlarının bir andaki hâli. Her gün ve istenince alınır, 30 gün durur. Geri
koymak eksik kaydı ekler, değişeni eski hâline çevirir; hiçbir şey silmez, göndermez.
_Avoid_: yedek (bütün veritabanınındır), paket

**Modül sürümü** (`module version`):
Bir yerleşik **Modülün** yaptığı işteki tek değişiklik: 1, 2, 3… **Modül**, öbürleri ve program yerinde dururken önceki
sürümüne döner ve yeniden ilerler; bunu işletme kendisi için, onaycı her yer ya da bir işletme için yapar.
_Avoid_: Jeeta sürümü (bütün programın numarası), anlık görüntü (**Modülün** kayıtları)

**Sabitlenen modül** (`pinned module`):
Menüde herkes için duran **Modül**. Kalanı "Tümü"nün içindedir; sabitlemek **Modülün** yaptığı işi değiştirmez.
_Avoid_: favori, kısayol

**Teklif** (`quote`):
Bir işletmenin **Vitrindeki** bir **Modül** için istediği, satıcının verdiği fiyat ve alıcının ona cevabı.
_Avoid_: sipariş, pazarlık

**Modül siparişi** (`module order`):
Fiyatı belli bir **Vitrin** **Modülünün** satın alınması: ödemesi, kurulumu, satıcının payı ve iadesi.
_Avoid_: teklif, abonelik

**Deneme süresi** (`trial`):
Ücretli bir **Modülün** satın alınmadan önce bir kez, 7 gün için eklenmesi.
_Avoid_: demo

### Modüller

**Bilgi bankası** (`strategy`):
**Ajanların** işletme hakkında bildiği her şey.
_Avoid_: strateji

**Fikir ve kampanya** (`ideas`):
Bilgi bankasından, geçmiş sonuçlardan ve notlardan çıkan içerik fikirleri.

**Materyal** (`materials`):
Fotoğraf, video ve biten içeriklerin ortak deposu.
_Avoid_: medya, dosyalar

**Stüdyo** (`content`):
Bir hedefi yayına hazır **İçerik paketine** çeviren üretim yeri.

**Takvim** (`social`):
Hazır içeriğin planlandığı, yayınlandığı ve izlendiği yer.

**Reklam** (`ads`):
Hedef ve bütçeden yayındaki reklama giden iş.
_Avoid_: kampanya

**Gelen kutusu** (`inbox`):
Bütün kanallardaki müşteri görüşmelerinin ortak merkezi: mesajlar, yorumlar, şikâyetler, krizler ve
telefonda bitecek işler tek listede.

**Aday havuzu** (`prospects`):
Araştırmayla bulunan, henüz konuşulmamış işletmeler.
_Avoid_: lead listesi

**Kampanyalar** (`outreach`):
İzinli kişilere giden e-posta ve mesaj akışları. Reklam kampanyası değildir.

**Aramalar** (`calls`):
Telefon görüşmeleri, sıraları ve sonuçları.

**Tasarım** (`design`):
Yazıyla tarif edilen parçadan ölçülmüş, atölyeye hazır dosyalar.

**Satış ve sipariş** (`sales`):
Kazanılan satıştan teslime kadarki iş.

**Geçmiş sonuçlar** (`results`):
Hangi reklam, paylaşım ve kanalın ne getirdiği.
_Avoid_: analitik, raporlar

### İş kayıtları

**Olay** (`olay`):
İçerik üretmeye değer, olmuş ya da olacak bir şey: açılış, sipariş, özel gün. Kodda da `olay` yazılır,
çünkü `event` sistem olayları için kullanılır.
_Avoid_: event, etkinlik

**İçerik paketi** (`content_package`):
Bitmiş içerik ve platformlara göre sürümleri.
_Avoid_: gönderi

**Hazır paylaşım** (`post_draft`):
Metni ve dosyaları tamam, Takvim'de saatini bekleyecek tek paylaşım; hangi modül yazarsa yazsın.
_Avoid_: gönderi

**Paylaşım** (`post`):
Bir hesapta yayına çıkmış ya da yeri ayrılmış içerik.
_Avoid_: gönderi

**Aday** (`lead`, `prospect`):
Yazmaya değer görülen ama henüz görüşülmemiş işletme ya da kişi.
_Avoid_: müşteri, potansiyel

**Kişi** (`person`):
Jeeta'nın tanıdığı, en az bir iletişim kimliği olan insan.
_Avoid_: contact, müşteri

**Yolculuk** (`journey`):
Bir **Kişinin** ilk temastan kazanılan ya da kaybedilen satışa kadarki tek seferi.
_Avoid_: deal, fırsat, pipeline
