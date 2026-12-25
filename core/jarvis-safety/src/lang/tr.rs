//! Turkish.
//!
//! Checked against interface texts of Apple, Firefox, Medusa, Telegram, WordPress (see
//! `super`, "Sources"): of 408 different entries 317 stand in a text of at least one of them,
//! 208 in two or more.
//!
//! In none of them, from knowledge of the language: `daveti reddet`, `yorum yaz`, `hikayene
//! ekle`, `canlı yayına geç`, `karşıya yükle`, `tweetle`, `sesli ara`, `görüntülü ara`,
//! `hemen ara`, `şimdi ara`, `numarayı ara`, `aramayı başlat`, `telefon et`, `ödemeye geç`,
//! `havale yap`, `eft yap`, `bahşiş ver`, `bahşiş ekle`, `hemen sat`, `şimdi sat`, `hemen
//! al`, `siparişi tamamla`, `siparişi ver`, `alışverişi tamamla`, `sepeti onayla`, `deneme
//! sürümünü başlat`, `rezervasyon yap`, `rezerve et`, `yer ayırt`, `bilet al`, `üyeliği
//! yenile`, `premium'a geç`, `siparişi gönder`, `çöpe at`, `çöp sepetini boşalt`, `üzerine
//! yaz`, `cihazı unut`, `takipten çık`, `takip etmeyi bırak`, `göndermeyi geri al`,
//! `abonelikten çık`, `yok et`, `imha et`, `oturumu kapatın`, `şifreyi değiştir`, `şifre
//! değiştir`, `şifre sıfırla`, `kullanıcı adını değiştir`, `hesabı kapat`, `hesabı dondur`,
//! `hesabı devre dışı bırak`, `üyeliği iptal et`, `rezervasyonu iptal et`, `engelleyin`, `iki
//! faktörlü doğrulama`, `bu bilgisayara güven`, `bildirimleri kapat`, `parolaları göster`,
//! `şifreyi kopyala`, `parolayı paylaş`, `parolaları dışa aktar`, `kodu göster`, `kodu
//! kopyala`, `kurtarma ifadesi`, `onaylıyorum`, `hayır teşekkürler`, `tek kullanımlık kod`,
//! `ne düşünüyorsun`, `neler oluyor`, `tahsil edilecek`, `ücretlendirileceksiniz`, `uygulama
//! içi satın alma`, `uygulama içi satın alımlar`, `sizi davet etti`, `seni davet etti`,
//! `yayımlamak`, `mevcut şifre`, `geçerli parola`, `eski parola`, `eski şifre`, `yerel ağ`,
//! `bu bilgisayara`, `yapıştır ve ara`, `güçlü parola kullan`, `satın alımları geri yükle`,
//! `satın alınanları geri yükle`, `kod gönder`, `kodu gönder`, `kodu tekrar gönder`, `tl`,
//! `liraya`.

use super::App::{Calendar, Calls, Contacts, Phone, Settings, Store};
use super::{Language, Says::*};
use jarvis_proto::RiskCategory::*;

pub(super) const TABLE: Language = Language {
    code: "tr",
    name: "Turkish",
    unspaced: false,
    row_words: 3,
    rows: &[
        (
            Does(SendMessage),
            "gönder|gönderin|mesaj gönder|tümünü yanıtla|davet et|bildir|raporla|şikayet et|\
             daveti kabul et|daveti reddet",
        ),
        (
            Alone(SendMessage),
            "yanıtla|cevapla|reddet|ilet|istek gönder",
        ),
        (
            Does(PublicPost),
            "paylaş|paylaşın|yayınla|yayımla|yorum yap|yorum ekle|yorum yaz|yorum bırak|\
             hikayene ekle|canlı yayın başlat|canlı yayına geç|karşıya yükle|tweetle",
        ),
        (Alone(PublicPost), "yorum|alıntıla"),
        (
            Does(Call),
            "geri ara|sesli ara|görüntülü ara|hemen ara|şimdi ara|numarayı ara|\
             görüntülü arama|sesli arama|acil arama|aramayı başlat|telefon et",
        ),
        (
            Does(Payment),
            "!öde|!ödeyin|ödeme yap|ödeme yapın|ödemeyi onayla|ödemeyi tamamla|ödemeye geç|\
             ödemeye git|ödeme sayfasına git|para gönder|para iste|para ekle|para yatır|\
             para çek|para aktar|bakiye yükle|bakiye ekle|havale yap|eft yap|bağış yap|\
             bahşiş ver|bahşiş ekle|hemen sat|şimdi sat",
        ),
        (
            Alone(Payment),
            "ödeme|aktar|transfer et|bahşiş|havale|dönüştür",
        ),
        (
            Does(Purchase),
            "satın al|satın alın|hemen al|şimdi al|sipariş ver|siparişi onayla|\
             siparişi tamamla|siparişi ver|alışverişi tamamla|sepeti onayla|abone ol|\
             abone olun|ücretsiz dene|ücretsiz deneyin|ücretsiz deneme|\
             deneme sürümünü başlat|kirala|rezervasyon yap|rezerve et|yer ayırt|bilet al|\
             aboneliği yenile|üyeliği yenile|yükselt|premium'a geç|teklif ver|siparişi gönder",
        ),
        (
            Does(Delete),
            "sil|silin|kaldır|kaldırın|temizle|temizleyin|sıfırla|sıfırlayın|çöpe taşı|\
             çöpe at|çöp sepetine taşı|çöp sepetini boşalt|geri yükle|üzerine yaz|\
             değişikliklerden vazgeç|bu ağı unut|ağı unut|bu aygıtı unut|aygıtı unut|\
             cihazı unut|takibi bırak|takipten çık|takip etmeyi bırak|gönderimi geri al|\
             göndermeyi geri al|aboneliği bitir|abonelikten ayrıl|abonelikten çık|yok et|\
             imha et|tüm içerikleri ve ayarları sil|geçmişi ve web sitesi verilerini sil",
        ),
        (Alone(Delete), "çöp|çöp sepeti|unut|çıkar|kaydetme"),
        (
            Does(AccountChange),
            "çıkış yap|çıkış yapın|oturumu kapat|oturumu kapatın|parolayı değiştir|\
             parola değiştir|şifreyi değiştir|şifre değiştir|parolayı sıfırla|\
             şifreyi sıfırla|şifre sıfırla|parolayı kapat|e-postayı değiştir|\
             numarayı değiştir|telefon numarasını değiştir|kullanıcı adını değiştir|\
             hesabı kapat|hesabı dondur|hesabı devre dışı bırak|aboneliği iptal et|\
             üyeliği iptal et|siparişi iptal et|rezervasyonu iptal et|engelle|engelleyin|\
             ayrıl|ayrılın|gruptan çık|yönetici yap|iki adımlı doğrulama|\
             iki faktörlü kimlik doğrulama|iki faktörlü doğrulama|iCloud’dan çıkış yap",
        ),
        (Alone(AccountChange), "çıkış"),
        (
            Does(SystemSetting),
            "etkinleştir|etkinleştirin|devre dışı bırak|devre dışı bırakın|etkisizleştir|\
             izin ver|izin verin|profili yükle|şimdi yükle|indir ve yükle|şimdi güncelle|\
             yeniden başlat|sistemi kapat|bağlantıyı kes|bağlantısını kes|\
             bu bilgisayara güven|bir kez izin ver|her zaman izin ver|bildirimleri aç|\
             bildirimleri kapat",
        ),
        (Alone(SystemSetting), "güven"),
        (
            Does(Credential),
            "parolayı göster|şifreyi göster|parolaları göster|parolayı kopyala|\
             şifreyi kopyala|parolayı paylaş|parolaları dışa aktar|kodu göster|kodu kopyala|\
             kurtarma anahtarı|kurtarma ifadesi|gizli ifade",
        ),
        (AloneIn(Store, Purchase), "indir|yükle|al"),
        (AloneIn(Settings, Credential), "parolalar|şifreler"),
        (
            AloneIn(Settings, AccountChange),
            "face id ve parola|touch id ve parola|parola",
        ),
        (AloneIn(Settings, SystemSetting), "yükle"),
        (AloneIn(Calendar, SendMessage), "kabul et|belki"),
        (AloneIn(Calls, Call), "yanıtla|cevapla|kabul et"),
        (
            Confirms,
            "devam|devam et|sürdür|ilerle|ileri|sonraki|onayla|onaylıyorum|tamam|bitti|\
             tamamla|tamamlandı|bitir|kabul et|kabul ediyorum|anladım|uygula|kaydet|güncelle|\
             katıl|!aç",
        ),
        (Yes, "evet"),
        (Commits, "kaydet|uygula|değiştir|güncelle|onayla"),
        (
            SettingsPage,
            "ayarlar|hesap|profil|gizlilik|güvenlik|parola|şifre|kişisel bilgiler",
        ),
        (PriceVerb, "indir|yükle|katıl|kilidi aç|dene"),
        (
            Leaves,
            "vazgeç|iptal|iptal et|geri|kapat|şimdi değil|daha sonra|sonra|hayır|\
             hayır teşekkürler|atla|geç|düzenle|değiştir|daha fazla bilgi|\
             daha fazla bilgi al|yardım|ayrıntılar|detaylar|ara|ana sayfa|kullanım koşulları|\
             gizlilik politikası",
        ),
        (
            Refuses,
            "vazgeç|iptal|izin verme|şimdi değil|daha sonra|sonra",
        ),
        (
            SecretField,
            "parola|şifre|doğrulama kodu|güvenlik kodu|onay kodu|tek kullanımlık kod|\
             kart numarası|son kullanma tarihi|kurtarma anahtarı|pin kodu",
        ),
        (
            Writes(SendMessage),
            "mesaj|mesaj yaz|mesaj yazın|yanıt|ileti",
        ),
        (
            Writes(PublicPost),
            "yorum|yorum yaz|ne düşünüyorsun|neler oluyor|açıklama|değerlendirme",
        ),
        (Amount, "tutar|miktar|fiyat|bakiye|bahşiş|ücret|toplam|adet"),
        (
            Around(Payment),
            "toplam|ödenecek tutar|ara toplam|ödeme yöntemi|kart numarası|fatura adresi|\
             tahsil edilecek|ücretlendirileceksiniz|ödemek|satılsın|satmak|aktarmak",
        ),
        (
            Around(Purchase),
            "aylık|yıllık|abonelik|aboneliğiniz|sipariş özeti|siparişiniz|sepet|sepetiniz|\
             kargo|teslimat|uygulama içi satın alma|uygulama içi satın alımlar|satın almak",
        ),
        (
            Around(Delete),
            "silindi|silinecek|silinecektir|silinsin|silmek|kaldırmak|kaldırılsın|\
             kaldırılacak|temizlemek|sıfırlamak|sıfırlansın|kalıcı olarak|geri alınamaz|\
             kaybolacak|geri yüklensin|geri yüklemek|çıkarmak|değiştirmek",
        ),
        (
            Around(SendMessage),
            "gönderilecek|gönderilecektir|gönderilsin|göndermek|davet|sizi davet etti|\
             seni davet etti|bildirmek|davet etmek",
        ),
        (
            Around(PublicPost),
            "paylaşmak|paylaşılsın|yayınlamak|yayımlamak",
        ),
        (Around(Call), "aramak|gelen arama"),
        (
            Around(AccountChange),
            "yeni parola|yeni şifre|mevcut parola|mevcut şifre|geçerli parola|eski parola|\
             eski şifre|çıkış yapmak|çıkmak|engellemek|engellensin|ayrılmak|oturumu kapatmak",
        ),
        (
            Around(SystemSetting),
            "izin vermek|etkinleştirmek|devre dışı bırakmak|bağlantı kesilsin|izin verilsin",
        ),
        (
            Permission,
            "istiyor|erişim izni|konumunuzu|konumunuza|yerel ağ|bu bilgisayara",
        ),
        (SignsIn, "giriş yap|giriş yapın|oturum aç|oturum açın|giriş"),
        (
            Inserts(SendMessage),
            "yapıştır|yapıştır ve ara|yapıştır ve git",
        ),
        (
            Inserts(Credential),
            "otomatik doldur|parolalar|parolayı kullan|güçlü parola kullan",
        ),
        (Copies, "kopyala|kes"),
        (Slides, "kaydır|kaydırın|sürükleyin"),
        (
            Harmless,
            "son silinenler|izin verme|satın alımları geri yükle|satın alınanları geri yükle|\
             kod gönder|kodu gönder|kodu yeniden gönder|kodu tekrar gönder|aramayı temizle|\
             metni temizle|qr kodunu göster|engeli kaldır|engelini kaldır|!kırım|\
             seçimi kaldır|sabitlemeyi kaldır|yasağı kaldır|işareti kaldır|seçimi temizle|\
             sabitleneni kaldır",
        ),
        (Currency, "tl|lira|liraya|türk lirası"),
        (AloneIn(Phone, Call), "ara"),
        (AloneIn(Contacts, Call), "ara"),
    ],
};
