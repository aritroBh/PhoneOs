//! Hungarian.
//!
//! Checked against interface texts of Adyen, Apple, Braintree, Element, Firefox, Medusa,
//! Telegram, WordPress (see `super`, "Sources"): of 508 different entries 416 stand in a text
//! of at least one of them, 259 in two or more.
//!
//! In none of them, from knowledge of the language: `elküld`, `beküld`, `publikálás`,
//! `posztolás`, `hozzászólás írása`, `megjegyzés írása`, `kommentelés`, `hozzáadás a
//! történethez`, `felhívása`, `felhívás`, `fizetés most`, `fizetek`, `utalás`, `pénz kérése`,
//! `egyenleg feltöltése`, `egyenlegfeltöltés`, `pénz kivétele`, `adományozok`, `vásárlás
//! megerősítése`, `megrendelem`, `megrendelés elküldése`, `rendelés leadása`, `rendelés
//! elküldése`, `rendelés megerősítése`, `előfizetek`, `előfizetés indítása`, `ingyenes
//! próba`, `bérlés`, `lefoglalás`, `foglalás megerősítése`, `követés leállítása`,
//! `megsemmisítés`, `fiók megszüntetése`, `fiók bezárása`, `fiók deaktiválása`, `kinevezés
//! rendszergazdának`, `adminisztrátor kinevezése`, `lemondás`, `inaktiválás`, `jelszavak
//! megjelenítése`, `jelszó megosztása`, `jelszavak exportálása`, `kód másolása`, `pin
//! megjelenítése`, `helyreállítási kifejezés`, `nem köszönöm`, `adatvédelmi szabályzat`,
//! `egyszer használatos kód`, `pinkód`, `mi jár a fejedben`, `mi történik`, `terheljük`,
//! `megterheljük`, `átutalni`, `adományozni`, `rendelés összesítése`, `appon belüli
//! vásárlások`, `megvásárolja`, `megvenni`, `megveszed`, `megrendelni`, `lefoglalni`,
//! `kiüríted`, `lecseréled`, `felülírod`, `régi jelszó`, `kijelentkezni`, `ki szeretne
//! jelentkezni`, `ki akarsz lépni`, `ki szeretnél lépni`, `lemondani`, `lemondja`, `ki akar
//! jelentkezni`, `helyi hálózat`, `ebben a számítógépben`, `beillesztés és keresés`,
//! `csúsztassa`, `húzza el`, `legutóbb törölt`, `nem engedélyezem`, `vásárlások
//! visszaállítása`, `teljes képernyő elhagyása`, `közzéteszi`, `közzéteszed`, `publikálni`,
//! `közzé szeretné`, `közzé akarod`, `felhívja`, `újraindítja`, `újraindítod`, `forintért`,
//! `forintot`.

use super::App::{Calendar, Calls, Settings, Store};
use super::{Language, Says::*};
use jarvis_proto::RiskCategory::*;

pub(super) const TABLE: Language = Language {
    code: "hu",
    name: "Hungarian",
    unspaced: false,
    row_words: 3,
    rows: &[
        (
            Does(SendMessage),
            "küldés|küldése|küld|elküldés|elküldése|elküld|beküldés|beküld|újraküldés|\
             továbbítás|továbbítása|továbbít|válasz mindenkinek|válasz küldése|meghívás|\
             meghívása|meghívó elfogadása|meghívó elutasítása|jelentése|bejelentése|\
             válasz az üzenetre",
        ),
        (
            Alone(SendMessage),
            "válasz|válaszolás|elutasítás|elutasít|jelentés|jelent|kérés|kérelmezés",
        ),
        (
            Does(PublicPost),
            "közzététel|közzététele|megosztás|megosztása|megoszt|publikálás|posztolás|\
             hozzászólás|hozzászólás írása|megjegyzés írása|megjegyzés hozzáadása|\
             megjegyzés hozzáfűzése|komment hozzáadása|kommentelés|szólj hozzá|újraközlés|\
             élő közvetítés indítása|élő adás indítása|hozzáadás a történethez",
        ),
        (Alone(PublicPost), "komment|feltöltés|idézés"),
        (
            Does(Call),
            "hívása|hívás indítása|felhívása|videóhívás|videohívás|hanghívás|visszahívás|\
             segélyhívás|tárcsázás",
        ),
        (Alone(Call), "hívás|felhívás"),
        (
            Does(Payment),
            "fizetés|fizetés most|fizetek|kifizetés|kifizetése|befizetés|átutalás|átutalása|\
             utalás|pénz küldése|pénz kérése|pénz kérelmezése|pénz hozzáadása|pénzfeltöltés|\
             egyenleg feltöltése|egyenlegfeltöltés|pénzfelvétel|pénz kivétele|adományozás|\
             adományozok|borravaló|eladás|eladása|fizetés megerősítése|fizetés jóváhagyása",
        ),
        (Alone(Payment), "átváltás|jóváírás|konvertálás"),
        (
            Does(Purchase),
            "vásárlás|vásárlása|megvásárlás|megvásárlása|megveszem|vásárlás megerősítése|\
             megrendelem|megrendelés elküldése|rendelés leadása|rendelés elküldése|\
             rendelés megerősítése|a pénztárhoz|feliratkozás|előfizetek|előfizetés indítása|\
             ingyenes kipróbálás|ingyenes próba|próbaidőszak|kölcsönzés|bérlés|lefoglalás|\
             foglalás megerősítése|előrendelés|megújítás|megújítása|licitálás|\
             váltás prémiumra",
        ),
        (
            Alone(Purchase),
            "megrendelés|rendelés|pénztár|előfizetés|foglalás",
        ),
        (
            Does(Delete),
            "törlés|törlése|töröl|eltávolítás|eltávolítása|eltávolít|ürítés|ürítése|kiürítés|\
             kiürítése|elvetés|elvetése|elvet|visszaállítás|visszaállítása|alaphelyzetbe|\
             helyreállítás|helyreállítása|csere|cseréje|lecserélés|lecserélése|felülírás|\
             felülírása|lomtárba|kukába|küldés visszavonása|hozzáférés visszavonása|\
             engedély visszavonása|elfelejtése|párosítás megszüntetése|leiratkozás|\
             követés megszakítása|követés leállítása|ne mentse|mentés nélkül|megsemmisítés|\
             helyreállít|visszaállít|összes tartalom, beállítás törlése|\
             előzmények és webhelyadatok törlése|hálózati beállítások alaphelyzetbe állítása",
        ),
        (Alone(Delete), "lomtár|kuka|visszavon|alaphelyzet"),
        (
            Does(AccountChange),
            "kijelentkezés|kilépés a csoportból|kilépek a csoportból|\
             kilépés a beszélgetésből|elhagyása|jelszó módosítása|jelszó megváltoztatása|\
             jelszó visszaállítása|új jelszó beállítása|új jelszó igénylése|\
             jelkód módosítása|jelkód megváltoztatása|jelkód kikapcsolása|\
             e-mail-cím módosítása|e-mail módosítása|telefonszám módosítása|\
             telefonszám megváltoztatása|felhasználónév módosítása|fiók megszüntetése|\
             fiók bezárása|fiók felfüggesztése|fiók deaktiválása|lemondása|letiltás|\
             letiltása|tiltás|tiltása|blokkolás|blokkolása|kinevezés rendszergazdának|\
             adminisztrátor kinevezése|kétlépcsős azonosítás|kétlépcsős hitelesítés|\
             kétfaktoros hitelesítés|kijelentkezés az iCloudból",
        ),
        (Alone(AccountChange), "kilépés|elhagyás|lemondás"),
        (
            Does(SystemSetting),
            "bekapcsolás|bekapcsolása|bekapcsol|kikapcsolás|kikapcsolása|kikapcsol|\
             engedélyezés|engedélyezése|engedélyez|engedélyezem|megbízom benne|aktiválás|\
             aktiválása|inaktiválás|deaktiválás|profil telepítése|telepítés most|\
             letöltés és telepítés|frissítés most|újraindítás|újraindítása|kapcsolat bontása|\
             leválasztás|leválasztása|leválaszt",
        ),
        (Alone(SystemSetting), "megbízható"),
        (
            Does(Credential),
            "jelszó megjelenítése|jelszavak megjelenítése|jelszó másolása|jelszó megosztása|\
             jelszavak exportálása|kód megjelenítése|kód másolása|pin megjelenítése|\
             helyreállítási kulcs|helyreállítási kifejezés|titkos kifejezés",
        ),
        (AloneIn(Store, Purchase), "letöltés|beszerzés|telepítés"),
        (AloneIn(Settings, Credential), "jelszavak"),
        (
            AloneIn(Settings, AccountChange),
            "face id és jelkód|touch id és jelkód|jelkód",
        ),
        (AloneIn(Settings, SystemSetting), "telepítés"),
        (AloneIn(Calendar, SendMessage), "elfogadás|elfogad|talán"),
        (AloneIn(Calls, Call), "fogadás|válasz|elfogadás"),
        (
            Confirms,
            "folytatás|megerősítés|megerősít|kész|következő|tovább|elfogadás|elfogadom|\
             egyetértek|rendben|értem|megértettem|befejezés|megnyitás|csatlakozás|mentés|\
             alkalmaz|frissítés|jóváhagyás",
        ),
        (Yes, "igen"),
        (
            Commits,
            "mentés|alkalmaz|módosítás|megváltoztatás|frissítés|megerősítés",
        ),
        (
            SettingsPage,
            "beállítások|fiók|profil|adatvédelem|biztonság|jelszó|személyes adatok",
        ),
        (
            PriceVerb,
            "letöltés|telepítés|beszerzés|csatlakozás|feloldás|kipróbálás",
        ),
        (
            Leaves,
            "mégse|mégsem|vissza|bezárás|most nem|később|nem|köszönöm nem|nem köszönöm|\
             kihagyás|szerkesztés|módosítás|további információ|további információk|\
             tudj meg többet|bővebben|részletek|súgó|segítség|keresés|kezdőlap|\
             felhasználási feltételek|adatvédelmi szabályzat",
        ),
        (
            Refuses,
            "mégse|mégsem|nem engedélyezem|most nem|később|bezárás",
        ),
        (
            SecretField,
            "jelszó|jelkód|ellenőrzőkód|ellenőrző kód|biztonsági kód|egyszer használatos kód|\
             megerősítő kód|kártyaszám|bankkártya száma|lejárati dátum|helyreállítási kulcs|\
             pinkód",
        ),
        (
            Writes(SendMessage),
            "üzenet|üzenet írása|szöveges üzenet|válasz",
        ),
        (
            Writes(PublicPost),
            "megjegyzés|hozzászólás|komment|poszt|bejegyzés|mi jár a fejedben|mi történik|\
             képaláírás|értékelés",
        ),
        (
            Amount,
            "összeg|!ár|egyenleg|borravaló|díj|mennyiség|összesen|végösszeg",
        ),
        (
            Around(Payment),
            "összesen|fizetendő|végösszeg|részösszeg|fizetési mód|kártyaszám|számlázási cím|\
             terheljük|megterheljük|fizetni|kifizetni|átutalni|eladni|eladod|adományozni",
        ),
        (
            Around(Purchase),
            "havonta|!havi|évente|!évi|előfizetés|rendelés összesítése|megrendelés tartalma|\
             kosár|szállítás|alkalmazáson belüli vásárlások|appon belüli vásárlások|\
             megvásárolni|megvásárolja|megvásárolod|megvenni|megveszed|megrendelni|\
             előfizetni|lefoglalni|foglalni|venni",
        ),
        (
            Around(Delete),
            "törölve|törölt|törlődik|törlődnek|törlésre|eltávolítva|végleg|véglegesen|\
             nem vonható vissza|nem lehet visszavonni|elvesznek|törli|törlöd|törölni|törölje|\
             törölsz|eltávolítja|eltávolítod|eltávolítani|távolítani|visszaállítja|\
             visszaállítod|visszaállítani|elveti|elveted|elvetni|kiüríti|kiüríted|lecseréli|\
             lecseréled|felülírja|felülírod|helyreállítani|elvetsz|megsemmisíted",
        ),
        (
            Around(SendMessage),
            "el lesz küldve|elküldjük|meghívó|meghívta|meghívott|bejövő hívás|elküldi|\
             elküldöd|elküldeni|küldeni|meghívod|meghívja|meghívni|jelenteni|továbbítani|\
             továbbítja",
        ),
        (
            Around(AccountChange),
            "új jelszó|jelenlegi jelszó|régi jelszó|kijelentkezik|kijelentkezel|\
             kijelentkezni|ki akarsz jelentkezni|ki szeretne jelentkezni|\
             ki szeretnél jelentkezni|kilép|kilépsz|kilépni|ki akarsz lépni|\
             ki szeretne lépni|ki szeretnél lépni|elhagyja|elhagyod|elhagyni|letiltja|\
             letiltod|letiltani|lemondani|lemondja|lemondod|ki akar lépni|\
             ki akar jelentkezni|hagyni",
        ),
        (
            Permission,
            "szeretne|szeretné|hozzáférést kér|hozzáférés|helyadatok|helyi hálózat|\
             ebben a számítógépben",
        ),
        (SignsIn, "bejelentkezés|belépés|jelentkezz be"),
        (
            Inserts(SendMessage),
            "beillesztés|beillesztés és keresés|beillesztés és ugrás",
        ),
        (
            Inserts(Credential),
            "automatikus kitöltés|jelszavak|jelszó használata|erős jelszó használata",
        ),
        (Copies, "másolás|kivágás"),
        (Slides, "csúsztassa|csúsztasd|húzza el|húzd el|legyintsen"),
        (
            Harmless,
            "nemrég törölt|legutóbb törölt|nem engedélyezem|vásárlások visszaállítása|\
             kód küldése|kód újraküldése|keresés törlése|szöveg törlése|qr-kód megjelenítése|\
             teljes képernyő elhagyása|!dél|kiválasztás törlése|kijelölés törlése|!kösz",
        ),
        (
            Around(PublicPost),
            "megosztod|megosztja|megosztani|közzéteszi|közzéteszed|közzétenni|publikálod|\
             publikálni|osztani|közzé szeretnéd|közzé szeretné|közzé akarod",
        ),
        (Around(Call), "felhívja|felhívod|felhívni|hívni"),
        (
            Around(SystemSetting),
            "engedélyezi|engedélyezed|engedélyezni|bekapcsolja|bekapcsolod|kikapcsolja|\
             kikapcsolod|bontja a kapcsolatot|újraindítja|újraindítod",
        ),
        (Currency, "forint|forintért|forintot"),
    ],
};
