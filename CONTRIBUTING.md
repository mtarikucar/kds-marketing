# Jeeta'ya katkı

Jeeta'yı [Matt Pocock'un yöntemiyle](https://github.com/mattpocock/skills) geliştiriyoruz: önce ne
yapılacağında anlaşılır, iş küçük ve tek başına görülebilir parçalara bölünür, her parça testiyle
yazılır, sonra gözden geçirilir. Kodu ajanlar da insanlar da aynı yoldan yazar.

## Başlarken

1. Depoyu fork'la. **"Copy the `main` branch only" işaretini kaldır**: canlıdaki kod `main`'de değil,
   `design/jeeta-refinement` dalında.
2. Fork'unda `design/jeeta-refinement`'ten kendi dalını aç.
3. Kurulum: [`rust/README.md`](rust/README.md) içindeki "Önkoşullar" ve "Yerelde çalıştırma".
   `backend/` ve `frontend/` eski sistemdir, onlara dokunma.
4. Ajan kullanıyorsan onu depo kökünde başlat. Claude Code `CLAUDE.md`'yi ve `.claude/skills/`
   içindeki becerileri kendisi yükler; `/setup-matt-pocock-skills` zaten yapıldı, tekrar çalıştırma.

## Bir işin yolu

| Adım | Ne yapılır | Komut |
| --- | --- | --- |
| 1. Anlaş | Ajan seni sorularla sıkıştırır; kelimeler [`GLOSSARY.md`](GLOSSARY.md)'ye, zor geri dönülen kararlar [`docs/adr/`](docs/adr/)'ye yazılır | `/grill-with-docs` |
| 2. Yaz | Konuşma bir GitHub issue'suna, yani spec'e dönüşür. Kodlama tarik onaylayınca başlar | `/to-spec` |
| 3. Böl | Spec, her biri baştan sona çalışan küçük işlere ayrılır; hangisinin hangisini beklediği yazılır | `/to-tickets` |
| 4. Yap | Her iş için yeni bir oturum: önce kırmızı test, sonra onu geçiren kod, sonunda gözden geçirme | `/implement #123` |
| 5. Gönder | Pull request | |

Tek oturumda bitecek küçük iş için 2 ve 3'ü atla. Hata için `/diagnosing-bugs` ile başla. Hangi komutun
uyduğunu bilmiyorsan `/ask-matt`.

Hazır işler [`ready-for-agent`](https://github.com/mtarikucar/kds-marketing/issues?q=is%3Aissue+is%3Aopen+label%3Aready-for-agent)
etiketinde. Birini alırken altına "bunu ben alıyorum" yaz ki iki kişi aynı işi yapmasın.

## Pull request

- Hedef dal **`design/jeeta-refinement`**; `main` değil.
- Bir pull request tek bir davranışı değiştirir ve şablondaki kanıtı taşır: önce nasıldı, şimdi nasıl.
- Göndermeden önce çalıştır: `rust/` içinde `make fmt lint` ve değiştirdiğin yerin testi; paneli
  değiştirdiysen `rust/panel` içinde `pnpm typecheck` ve `pnpm test`. Bütün testleri CI koşar; fork'tan
  gelen ilk pull request'te CI tarik'in onayını bekleyebilir.
- Gözden geçirirken [`CODING_STANDARDS.md`](CODING_STANDARDS.md)'ye bakılır.
- **Birleştirmek canlıya çıkarmaktır.** Bu yüzden katkı pull request'lerini yalnız tarik onaylar;
  onayı olmadan hiçbir ajan da birleştirmez.

## Depo herkese açık

Koda, issue'ya, pull request'e ve ekran görüntüsüne müşteri adı, mesajı, telefonu, anahtar ya da sunucu
bilgisi koyma.
