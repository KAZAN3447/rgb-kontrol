# RGB Kontrol

RAM, anakart ve kasa fanı ışıklarını tek pencereden yönetir. Işıklarla [OpenRGB](https://openrgb.org) üzerinden konuşur. OpenRGB'nin tanımadığı NZXT N9 X870E anakartını ve ona bağlı fanları USB üzerinden kendisi sürer.

## Kurulum (Windows 10/11, 64 bit)

1. [PawnIO](https://pawnio.eu/) sürücüsünü kur. RAM ve bazı anakartlar için gerekli.
2. [OpenRGB](https://openrgb.org/releases.html) 1.0 veya üstünü (.msi) kur. Kurulumda **Install System Service** seçeneğini işaretle.
3. [rgb-kontrol.exe dosyasını indir](https://github.com/KAZAN3447/rgb-kontrol/raw/main/dagitim/rgb-kontrol.exe), kalıcı bir klasöre koy ve aç. Uygulama hangi adımın eksik olduğunu kendisi gösterir.
4. **Aygıtlar ve ayarlar** bölümünde fanların bağlı olduğu ARGB girişine fan sayısını ve fan başına LED sayısını yaz, **Uygula**'ya bas. NZXT fanlarının sayısı kendiliğinden okunur; diğerlerinde fanın kutusunda veya ürün sayfasında yazar.

NZXT CAM, Armoury Crate, iCUE, Mystic Light, RGB Fusion gibi programlar aynı ışıkları yönetmeye çalışırsa renkler titrer. Birini seçip diğerlerini kapat.

## Bilinmesi gerekenler

- Pencereyi kapatınca efektler sürer. Çıkmak için saatin yanındaki simgeye sağ tıkla, **Çıkış**'ı seç.
- Fan ışıkları anakarta değil fanın kendi kumandasına bağlıysa hiçbir program onları göremez.
- Ayarlar ve günlük: `%APPDATA%\RGBKontrol` (`ayarlar.json`, `gunluk.txt`).
- `rgb-kontrol.exe --demo` donanımsız dener, `--yardim` diğer seçenekleri gösterir.

## Derleme

Windows'ta: `cargo build --release`

Linux'tan Windows'a (mingw-w64 gerekir): `cargo build --release --target x86_64-pc-windows-gnu`

Testler: `cargo test`
