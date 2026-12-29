# RGB Kontrol: devir notu

Bu dosya, işi kullanıcının kendi bilgisayarında sürdürecek Claude oturumu içindir.
Kullanıcıyla Türkçe, kısa ve sade konuş. Her seferinde tek bir şey iste.

## Şimdiki iş

**Kasa fanlarının ışığını RGB Kontrol'den yönetmek.** Fanlar 1.3'teki fan testinden sonra çalıştı, bilgisayar
yeniden açılınca koptu: uygulamada görünüyor ama renk değişmiyor. 1.4 buna karşı yazıldı, gerçek kartta denenmedi.

Bitti sayılması için: kullanıcı seçtiği rengi ve hareketli bir efekti kasa fanında gözüyle görmeli.
Ardından yeni sürüm derlenip GitHub'da Releases'a konacak.

## Donanım

- Anakart: NZXT N9 X870E, ışık denetleyicisi USB `1E71:2025`
- Fanlar: anakarttaki 3 pinli 5V ARGB girişi > ASUS TUF Gaming ARGB hub > kasa fanları
- RAM: OpenRGB üzerinden

## Bilinenler

| Konu | Durum |
|---|---|
| Kart üstü ışıklar (kanal 6, 17 LED) | Gerçek kartta çalışıyor (`26 04` + `26 06`) |
| Fanlar, sürüm 1.2 | Beş giriş `26 04` + `26 06` ile denendi, hiçbiri yanmadı |
| Fanlar, NZXT CAM | Kullanıcı rengi CAM'den değiştirebiliyor; kablo ve hub sağlam |
| Fanlar, sürüm 1.3 | Fan testinden sonra çalıştı, bilgisayar yeniden açılınca koptu |
| Fanlar, sürüm 1.4 | Her açılışta girişe önce `2A 04` gönderir, duran `26 14` rengini 2 saniyede bir tazeler. Denenmedi |
| OpenRGB | Bu kartı tanımıyor (2026 Kasım kodunda da yok) |

1.2 denemesi sırasında NZXT CAM'in açık olup olmadığı bilinmiyor.

## USB protokolü

512 baytlık HID paketleri, renk sırası **G, R, B**, kanal maskesi `1 << kanal`.

| Komut | Ne yapar | Kaynak |
|---|---|---|
| `20 03` → `21 03` | Takılı aksesuarlar. Bayt 14 kanal sayısı, bayt 15'ten sonra kanal başına 6 kod | OpenRGB |
| `26 04 maske 00` + renkler, sonra `26 06 maske 00 01 00 00 adet 00 00 80 00 32 00 00 01` | Renkleri yazar ve uygular | Bu kartın USB kaydı, OpenRGB #5363 |
| `26 14 maske maske` + renkler | Doğrudan renk, geçici | NZXT Kraken 2024 Plus, OpenRGB !3841. Bu kartta doğrulanmadı |
| `2A 04 maske maske mod hız(2) renk...`, bayt 0x38 renk sayısı, 0x3A LED sayısı, 0x3B = 3 | Kartın kendi efekti, mod 0 sabit renk | OpenRGB. Bu kartta doğrulanmadı |
| `FF 01 .. komut altkomut` (bayt 14 ve 15) | Onay paketi. Açık olan her programa gelir | Bu kartın USB kaydı |

- `26 04` + `26 06`, Kraken 2024 Plus'ta **kalıcı belleğe** yazıyor. Hareketli efekt gönderme, yalnızca duran renkte kullan.
- Kanal düzeni tahmini: 1-3 NZXT RGB girişleri, 4-5 ARGB girişleri, 6 kart üstü. Yalnızca 6 doğrulandı.
- NZXT, üçüncü parti ARGB aygıtlarda CAM'de aygıt türü ve LED sayısının elle seçildiğini söylüyor. Kart bunun için ayrı bir ayar komutu istiyor olabilir. 1.4 yetmezse sıradaki şüphe bu.

## Sıradaki adımlar

0. Önce 1.4'ü dene: bilgisayarı kapatıp açınca fanlar geliyor mu? Geliyorsa aşağıdakilere gerek yok.
1. Kullanıcıdan NZXT CAM'i tamamen kapatmasını iste. `rgb-kontrol.exe` içinde **Fanları bul**'u çalıştırsın. Kırmızı `26 04`, yeşil `26 14`, mavi `2A 04` demek.
2. `%APPDATA%\RGBKontrol\gunluk.txt` dosyasını oku: aksesuar listesi, komut onayları ve kullanıcının cevapları orada.
3. Hiçbir renk görünmediyse aynı ekrandaki dinleme adımıyla CAM'in hangi komutları kullandığını bul. Bu yalnızca komut adını verir, içeriği vermez.
4. İçerik gerekiyorsa USB trafiğini kaydet (Wireshark + USBPcap; kurmadan önce kullanıcıya sor). CAM'de fan rengi kırmızıdan maviye alınırken `1E71:2025` aygıtına giden 512 baytlık paketlere bak.
5. Bulunan komutu `src/nzxt.rs` içine ekle, paketi kayıtla bayt bayt karşılaştıran bir test yaz, gerçek fanda dene.

## Kurallar

- Yalnızca ışık komutları gönder. Fan hızı, pompa ve ürün yazılımı komutlarına (`62 ..` gibi) dokunma.
- RAM'e doğrudan SMBus ile yazma; RAM yalnızca OpenRGB üzerinden yönetilir.
- Denemeden "çalışıyor" deme. Fanın yandığını yalnızca kullanıcı doğrulayabilir.
- Depo herkese açık: e-posta, kullanıcı adı içeren klasör yolu, seri numarası koyma. Kartın kimliği gelen paketlerin 2-13. baytlarındadır, günlüğe yazılmaz.
- GitHub şifresini veya anahtarını sohbette isteme; kullanıcı tarayıcıda kendisi giriş yapar.

## Kod

Rust 2024, eframe/egui.

- `src/nzxt.rs`: bu anakartın sürücüsü, fan testi ve dinleme
- `src/ui/find.rs`: "Fanları bul" ekranları
- `src/hardware.rs`: anakart ile OpenRGB aygıtlarını birleştirir
- `src/openrgb.rs`: OpenRGB istemcisi
- `src/engine.rs`, `src/worker.rs`, `src/effects.rs`: efektler ve aygıtlara yazma
- `src/platform/windows.rs`: tepsi, otomatik başlatma, tanılama

```
cargo test
cargo build --release
```

Çıktı `target\release\rgb-kontrol.exe`. Çalışan uygulamayı önce tepsiden kapat, yoksa dosya değiştirilemez.
Gerçek OpenRGB isteyen iki test atlanır, bu normaldir.

## Yayınlama

1. `Cargo.toml` içindeki sürümü artır, testleri çalıştır, derle.
2. Yeni .exe'yi `dagitim/rgb-kontrol.exe` üzerine kopyala, `main` dalına gönder. README'deki indirme bağlantısı bu dosyayı verir.
3. GitHub'da `v<sürüm>` etiketiyle sürüm oluştur ve .exe'yi ekle (`gh release create` ya da kullanıcı giriş yaptıktan sonra tarayıcı). Bulut oturumunun buna izni yoktu, Releases şu an boş.
