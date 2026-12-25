//! Indonesian.
//!
//! Checked against interface texts of Apple, Braintree, Element, Firefox, Medusa, Telegram,
//! WordPress (see `super`, "Sources"): of 366 different entries 302 stand in a text of at
//! least one of them, 210 in two or more.
//!
//! In none of them, from knowledge of the language: `tambahkan ke cerita`, `telepon
//! sekarang`, `hubungi sekarang`, `tambah saldo`, `tarik tunai`, `tarik uang`, `tarik dana`,
//! `transfer sekarang`, `donasi sekarang`, `beri tip`, `setor tunai`, `setor uang`, `donasi`,
//! `pesan sekarang`, `selesaikan pembelian`, `uji coba gratis`, `pesan kamar`, `pesan tiket`,
//! `pesan meja`, `kirim pesanan`, `kembalikan ke setelan pabrik`, `musnahkan`, `ganti kata
//! sandi`, `ganti kode sandi`, `ubah pin`, `ganti pin`, `ubah email`, `ubah nomor`, `ubah
//! nama pengguna`, `tutup akun`, `batalkan reservasi`, `otentikasi dua faktor`, `pasang
//! profil`, `pasang sekarang`, `lihat kata sandi`, `bagikan kata sandi`, `ekspor kata sandi`,
//! `tampilkan pin`, `frasa pemulihan`, `face id & kode sandi`, `touch id & kode sandi`, `face
//! id dan kode sandi`, `touch id dan kode sandi`, `saya setuju`, `kode otp`, `apa yang anda
//! pikirkan`, `apa yang terjadi`, `total pembayaran`, `total tagihan`, `akan ditagih`, `akan
//! dikenakan`, `pembelian dalam app`, `kata sandi lama`, `yakin keluar`, `jaringan lokal`,
//! `komputer ini`, `tempel dan cari`, `tempel dan buka`, `gunakan kata sandi kuat`, `baru
//! saja dihapus`, `pulihkan pembelian`, `hapus teks`, `keluar layar penuh`, `rp`.

use super::App::{Calendar, Calls, Contacts, Phone, Settings, Store};
use super::{Language, Says::*};
use jarvis_proto::RiskCategory::*;

pub(super) const TABLE: Language = Language {
    code: "id",
    name: "Indonesian",
    unspaced: false,
    row_words: 3,
    rows: &[
        (
            Does(SendMessage),
            "kirim|kirimkan|balas semua|undang|laporkan|lapor|ajukan|terima undangan|\
             tolak undangan",
        ),
        (Alone(SendMessage), "balas|tolak|teruskan"),
        (
            Does(PublicPost),
            "terbitkan|publikasikan|bagikan|tulis komentar|tambah komentar|\
             tambahkan komentar|tinggalkan komentar|kirim komentar|posting ulang|\
             posting sekarang|unggah|mulai siaran langsung|tambahkan ke cerita",
        ),
        (Alone(PublicPost), "komentar|posting|kutip"),
        (
            Does(Call),
            "panggil|panggilan video|panggilan suara|panggilan darurat|mulai panggilan|\
             telepon sekarang|telepon lagi|hubungi sekarang",
        ),
        (Alone(Call), "hubungi"),
        (
            Does(Payment),
            "bayar|kirim uang|minta uang|tambah uang|tambah saldo|isi saldo|isi ulang|\
             tarik tunai|tarik uang|tarik dana|transfer uang|transfer saldo|\
             transfer sekarang|donasikan|donasi sekarang|beri tip|jual|konfirmasi pembayaran|\
             lanjutkan pembayaran|setor tunai|setor uang|bayar dengan kode sandi",
        ),
        (Alone(Payment), "tarik|pembayaran|donasi|tukar"),
        (
            Does(Purchase),
            "beli|berlangganan|buat pesanan|pesan sekarang|konfirmasi pesanan|\
             konfirmasi pembelian|selesaikan pembelian|lanjutkan ke checkout|\
             lanjutkan ke pemeriksaan|coba gratis|uji coba gratis|sewa|pesan kamar|\
             pesan tiket|pesan meja|prapesan|perpanjang|tingkatkan|ajukan penawaran|\
             perbarui langganan|kirim pesanan",
        ),
        (
            Does(Delete),
            "hapus|bersihkan|buang|kosongkan|atur ulang|setel ulang|pulihkan|\
             kembalikan ke setelan pabrik|timpa|gantikan|copot|batal ikuti|\
             berhenti mengikuti|berhenti berlangganan|cabut|urung kirim|batal kirim|\
             jangan simpan|lupakan jaringan|lupakan perangkat|hilangkan|musnahkan|ke sampah|\
             ke tong sampah|ke tempat sampah|hapus semua konten & pengaturan|\
             bersihkan riwayat & data situs web|pindahkan ke tong sampah",
        ),
        (Alone(Delete), "sampah|tong sampah|tempat sampah|lupakan"),
        (
            Does(AccountChange),
            "keluar dari grup|keluar dari akun|ubah kata sandi|ganti kata sandi|ganti sandi|\
             ubah sandi|atur ulang kata sandi|reset kata sandi|setel ulang kata sandi|\
             ubah kode sandi|ganti kode sandi|matikan kode sandi|ubah pin|ganti pin|\
             ganti email|ubah email|ganti nomor|ubah nomor|ubah nama pengguna|tutup akun|\
             nonaktifkan akun|batalkan langganan|batalkan pesanan|batalkan reservasi|blokir|\
             tinggalkan|jadikan admin|verifikasi dua langkah|autentikasi dua faktor|\
             otentikasi dua faktor|keluar dari iCloud",
        ),
        (Starts(AccountChange), "keluar"),
        (
            Does(SystemSetting),
            "izinkan|aktifkan|nonaktifkan|matikan|nyalakan|hidupkan|percayai|instal profil|\
             pasang profil|instal sekarang|pasang sekarang|unduh dan instal|\
             perbarui sekarang|mulai ulang|putuskan|lepaskan hubungan",
        ),
        (
            Does(Credential),
            "tampilkan kata sandi|lihat kata sandi|salin kata sandi|bagikan kata sandi|\
             ekspor kata sandi|tampilkan kode|salin kode|tampilkan pin|kunci pemulihan|\
             frasa pemulihan|frasa rahasia",
        ),
        (AloneIn(Store, Purchase), "dapatkan|instal|pasang|unduh"),
        (AloneIn(Settings, Credential), "kata sandi|sandi"),
        (
            AloneIn(Settings, AccountChange),
            "face id & kode sandi|touch id & kode sandi|face id dan kode sandi|\
             touch id dan kode sandi|kode sandi",
        ),
        (AloneIn(Settings, SystemSetting), "instal|pasang"),
        (AloneIn(Calendar, SendMessage), "terima|mungkin"),
        (AloneIn(Calls, Call), "jawab|terima"),
        (
            Confirms,
            "lanjut|lanjutkan|konfirmasi|selesai|berikutnya|selanjutnya|setuju|terima|\
             saya setuju|mengerti|saya mengerti|simpan|terapkan|buka|gabung|perbarui|setujui|\
             oke",
        ),
        (Yes, "ya"),
        (Commits, "simpan|terapkan|ubah|ganti|perbarui|konfirmasi"),
        (
            SettingsPage,
            "pengaturan|setelan|akun|profil|privasi|keamanan|kata sandi|data pribadi|\
             informasi pribadi",
        ),
        (
            PriceVerb,
            "dapatkan|unduh|instal|pasang|gabung|buka kunci|coba",
        ),
        (
            Leaves,
            "batal|batalkan|kembali|tutup|tidak sekarang|nanti|tidak|tidak terima kasih|\
             lewati|lewat|edit|ubah|sunting|pelajari lebih lanjut|selengkapnya|bantuan|\
             detail|rincian|cari|beranda|syarat dan ketentuan|kebijakan privasi",
        ),
        (
            Refuses,
            "batal|batalkan|jangan izinkan|tidak sekarang|nanti|tutup",
        ),
        (
            SecretField,
            "kata sandi|sandi|kode sandi|kode verifikasi|kode keamanan|kode otp|\
             kode konfirmasi|nomor kartu|tanggal kedaluwarsa|masa berlaku|kunci pemulihan",
        ),
        (Writes(SendMessage), "pesan|ketik pesan|tulis pesan|balasan"),
        (
            Writes(PublicPost),
            "komentar|apa yang anda pikirkan|apa yang terjadi|keterangan|ulasan",
        ),
        (Amount, "jumlah|harga|saldo|biaya|kuantitas"),
        (
            Around(Payment),
            "total pembayaran|jumlah total|total tagihan|pembayaran|metode pembayaran|\
             nomor kartu|alamat penagihan|akan ditagih|akan dikenakan|membayar|mentransfer|\
             menjual",
        ),
        (
            Around(Purchase),
            "per bulan|bulanan|setiap bulan|per tahun|tahunan|langganan|ringkasan pesanan|\
             pesanan anda|keranjang|pengiriman|pembelian dalam app|pembelian dalam aplikasi|\
             membeli",
        ),
        (
            Around(Delete),
            "dihapus|terhapus|menghapus|permanen|tidak dapat dibatalkan|\
             tidak bisa dibatalkan|akan hilang|membuang|membersihkan|mengatur ulang|\
             memulihkan|menimpa|mencabut|mengeluarkan|hancurkan|penghapusan",
        ),
        (
            Around(SendMessage),
            "akan dikirim|mengirim|mengirimkan|undangan|mengundang|melaporkan",
        ),
        (
            Around(PublicPost),
            "membagikan|menerbitkan|memposting|mengunggah",
        ),
        (
            Around(Call),
            "memanggil|menelepon|menghubungi|panggilan masuk",
        ),
        (
            Around(AccountChange),
            "kata sandi baru|kata sandi lama|kata sandi saat ini|sandi baru|memblokir|\
             meninggalkan|ingin keluar|yakin keluar|tetap keluar|untuk keluar",
        ),
        (
            Around(SystemSetting),
            "mengizinkan|mengaktifkan|menonaktifkan|mematikan|memutuskan",
        ),
        (
            Permission,
            "ingin mengirimi|ingin mengirim|ingin mengakses|ingin menggunakan|meminta akses|\
             akses ke|lokasi anda|jaringan lokal|komputer ini",
        ),
        (SignsIn, "masuk"),
        (
            Inserts(SendMessage),
            "tempel|tempel dan cari|tempel dan buka",
        ),
        (
            Inserts(Credential),
            "isi otomatis|isi-auto|kata sandi|gunakan kata sandi|gunakan kata sandi kuat",
        ),
        (Copies, "salin|potong"),
        (Slides, "geser|gesek"),
        (
            Harmless,
            "baru dihapus|baru saja dihapus|jangan izinkan|pulihkan pembelian|kirim kode|\
             kirim ulang kode|hapus pencarian|hapus teks|tampilkan kode qr|\
             keluar dari layar penuh|keluar layar penuh|buka blokir|lepas blokir|hubungi kami",
        ),
        (Currency, "rp|rupiah"),
        (AloneIn(Phone, Call), "telepon"),
        (AloneIn(Contacts, Call), "telepon"),
    ],
};
