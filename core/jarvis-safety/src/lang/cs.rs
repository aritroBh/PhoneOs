//! Czech.
//!
//! Checked against interface texts of Adyen, Apple, Braintree, Element, Firefox, Medusa,
//! Telegram, WordPress (see `super`, "Sources"): of 377 different entries 296 stand in a text
//! of at least one of them, 190 in two or more.
//!
//! In none of them, from knowledge of the language: `předat dál`, `vysílat živě`, `přidat do
//! příběhu`, `požádat o peníze`, `přidat peníze`, `vložit peníze`, `vybrat peníze`, `vybrat
//! hotovost`, `dobít`, `zadat platbu`, `odeslat platbu`, `nová platba`, `směnit`, `dokončit
//! nákup`, `potvrdit objednávku`, `objednávka s povinností platby`, `zkusit zdarma`,
//! `zkušební období`, `půjčit`, `pronajmout`, `aktivovat premium`, `vysypat koš`, `obnovit
//! zálohu`, `obnovit tovární nastavení`, `zrušit změny`, `ignorovat síť`, `ignorovat toto
//! zařízení`, `ignorovat zařízení`, `zapomenout síť`, `zapomenout toto zařízení`, `přestat
//! sledovat`, `zničit`, `změnit uživatelské jméno`, `zrušit účet`, `uzavřít účet`, `zrušit
//! členství`, `zrušit rezervaci`, `odejít ze skupiny`, `jmenovat správcem`, `nastavit jako
//! správce`, `dvoufaktorové ověření`, `ověření ve dvou krocích`, `instalovat profil`,
//! `nainstalovat profil`, `nainstalovat nyní`, `instalovat nyní`, `zobrazit hesla`,
//! `kopírovat heslo`, `sdílet heslo`, `exportovat hesla`, `zobrazit kód`, `zkopírovat kód`,
//! `kopírovat kód`, `zobrazit pin`, `fráze pro obnovení`, `face id a kód`, `touch id a kód`,
//! `face id a kódový zámek`, `touch id a kódový zámek`, `jednorázový kód`, `co se děje`, `co
//! máte na mysli`, `bude účtováno`, `bude vám účtováno`, `souhrn objednávky`, `nákupy v
//! aplikaci`, `nelze vzít zpět`, `staré heslo`, `chce používat`, `místní síti`, `tomuto
//! počítači`, `vložit a hledat`, `vyplnit automaticky`, `naposledy smazané`, `obnovit
//! nákupy`, `znovu poslat kód`, `vymazat hledání`, `vymazat text`, `opustit celou obrazovku`,
//! `korun`, `koruny`.

use super::App::{Calendar, Calls, Settings, Store};
use super::{Language, Says::*};
use jarvis_proto::RiskCategory::*;

pub(super) const TABLE: Language = Language {
    code: "cs",
    name: "Czech",
    unspaced: false,
    row_words: 3,
    rows: &[
        (
            Does(SendMessage),
            "poslat|odeslat|přeposlat|předat dál|odpovědět všem|odpověď všem|odpovědět na|\
             pozvat|nahlásit|přijmout pozvánku|přijmout pozvání|odmítnout pozvánku|\
             odmítnout pozvání",
        ),
        (
            Alone(SendMessage),
            "odpovědět|odpověď|odmítnout|zamítnout|požádat|zažádat",
        ),
        (
            Does(PublicPost),
            "zveřejnit|publikovat|sdílet|komentovat|přidat komentář|napsat komentář|\
             zanechat komentář|přejít naživo|vysílat živě|přidat do příběhu",
        ),
        (Alone(PublicPost), "komentář|citovat|nahrát"),
        (
            Does(Call),
            "volat|zavolat|vytočit|videohovor|hlasový hovor|tísňové volání|zahájit hovor",
        ),
        (Alone(Call), "hovor"),
        (
            Does(Payment),
            "zaplatit|platit|převést peníze|poslat peníze|zažádat o peníze|požádat o peníze|\
             přidat peníze|přidat hotovost|přidat prostředky|vložit peníze|vybrat peníze|\
             vybrat hotovost|dobít|přispět|darovat|spropitné|prodat|potvrdit platbu|\
             provést platbu|zadat platbu|odeslat platbu|nová platba|autorizovat platbu",
        ),
        (Alone(Payment), "převést|převod|autorizovat|směnit"),
        (
            Does(Purchase),
            "koupit|zakoupit|nakoupit|dokončit nákup|potvrdit nákup|objednat|\
             odeslat objednávku|potvrdit objednávku|dokončit objednávku|\
             objednávka zavazující k platbě|objednávka s povinností platby|k pokladně|\
             předplatit|odebírat|vyzkoušet zdarma|zkusit zdarma|zkušební verze zdarma|\
             zkušební období|vypůjčit|půjčit|pronajmout|rezervovat|předobjednat|\
             obnovit předplatné|prodloužit|přihodit|vylepšit|upgradovat|přejít na premium|\
             aktivovat premium",
        ),
        (Alone(Purchase), "pokladna|koupě"),
        (
            Does(Delete),
            "smazat|vymazat|odstranit|odebrat|vyčistit|vyprázdnit|vysypat koš|do koše|\
             resetovat|obnovit nastavení|obnovit všechna nastavení|obnovit vše|\
             obnovit ze zálohy|obnovit zálohu|obnovit tovární nastavení|zahodit|zrušit změny|\
             nahradit|přepsat|odinstalovat|odvolat|zneplatnit|zrušit odeslání|\
             zrušit spárování|ignorovat tuto síť|ignorovat síť|ignorovat toto zařízení|\
             ignorovat zařízení|zapomenout síť|zapomenout toto zařízení|nesledovat|\
             přestat sledovat|zrušit sledování|zrušit odběr|odhlásit odběr|přestat odebírat|\
             neukládat|zničit|smazat data a nastavení|smazat historii a data stránek",
        ),
        (Alone(Delete), "koš"),
        (
            Does(AccountChange),
            "odhlásit|změnit heslo|obnovit heslo|resetovat heslo|změnit kód|vypnout kód|\
             změnit přístupový kód|vypnout přístupový kód|vypnout kódový zámek|změnit e-mail|\
             změnit číslo|změnit uživatelské jméno|zrušit účet|uzavřít účet|deaktivovat účet|\
             zrušit předplatné|zrušit členství|zrušit objednávku|zrušit rezervaci|blokovat|\
             zablokovat|opustit|odejít ze skupiny|odejít z konverzace|jmenovat správcem|\
             nastavit jako správce|dvoufázové ověření|dvoufaktorové ověření|\
             ověření ve dvou krocích",
        ),
        (Alone(AccountChange), "odejít"),
        (
            Does(SystemSetting),
            "zapnout|vypnout|povolit|zakázat|důvěřovat|aktivovat|deaktivovat|\
             instalovat profil|nainstalovat profil|nainstalovat nyní|instalovat nyní|\
             stáhnout a instalovat|stáhnout a nainstalovat|aktualizovat nyní|\
             aktualizovat teď|restartovat|odpojit",
        ),
        (
            Does(Credential),
            "zobrazit heslo|zobrazit hesla|zkopírovat heslo|kopírovat heslo|sdílet heslo|\
             exportovat hesla|zobrazit kód|zkopírovat kód|kopírovat kód|zobrazit pin|\
             obnovovací klíč|fráze pro obnovení|tajná fráze",
        ),
        (
            AloneIn(Store, Purchase),
            "získat|instalovat|nainstalovat|stáhnout",
        ),
        (AloneIn(Settings, Credential), "hesla"),
        (
            AloneIn(Settings, AccountChange),
            "face id a kód|touch id a kód|face id a kódový zámek|touch id a kódový zámek|\
             kódový zámek|kód",
        ),
        (AloneIn(Settings, SystemSetting), "instalovat|nainstalovat"),
        (AloneIn(Calendar, SendMessage), "přijmout|možná"),
        (AloneIn(Calls, Call), "přijmout|přejetím přijmete"),
        (
            Confirms,
            "pokračovat|potvrdit|hotovo|další|dále|souhlasím|přijmout|uložit|použít|dokončit|\
             otevřít|připojit|aktualizovat|schválit|rozumím|v pořádku",
        ),
        (Yes, "ano"),
        (Commits, "uložit|použít|změnit|aktualizovat|potvrdit"),
        (
            SettingsPage,
            "nastavení|účet|profil|soukromí|zabezpečení|heslo|osobní údaje",
        ),
        (
            PriceVerb,
            "získat|stáhnout|instalovat|nainstalovat|připojit se|odemknout|vyzkoušet",
        ),
        (
            Leaves,
            "zrušit|storno|zpět|zavřít|teď ne|nyní ne|později|ne|ne děkuji|přeskočit|upravit|\
             změnit|další informace|zjistit více|více informací|nápověda|podrobnosti|detaily|\
             hledat|domů|obchodní podmínky|ochrana soukromí",
        ),
        (
            Refuses,
            "zrušit|storno|nepovolovat|teď ne|nyní ne|později|zavřít",
        ),
        (
            SecretField,
            "heslo|přístupový kód|ověřovací kód|bezpečnostní kód|jednorázový kód|\
             potvrzovací kód|číslo karty|datum konce platnosti|datum vypršení platnosti|\
             platnost karty|obnovovací klíč",
        ),
        (
            Writes(SendMessage),
            "zpráva|napište zprávu|textová zpráva|odpověď",
        ),
        (
            Writes(PublicPost),
            "komentář|příspěvek|co se děje|co máte na mysli|popisek|recenze",
        ),
        (
            Amount,
            "částka|cena|zůstatek|spropitné|poplatek|množství|celkem|celková částka",
        ),
        (
            Around(Payment),
            "celkem|k úhradě|k zaplacení|mezisoučet|platba|platební metoda|způsob platby|\
             číslo karty|fakturační adresa|bude účtováno|bude vám účtováno",
        ),
        (
            Around(Purchase),
            "měsíčně|za měsíc|ročně|za rok|předplatné|souhrn objednávky|vaše objednávka|\
             košík|doprava|doručení|nákupy v aplikaci",
        ),
        (
            Around(Delete),
            "smazáno|smazány|smazána|smazán|vymazáno|vymazána|odstraněno|odstraněny|\
             odstraněna|odstraněn|trvale|nelze vrátit zpět|nelze vzít zpět|nevratná|\
             budou ztracena|smazání|mazání|odstranění",
        ),
        (
            Around(SendMessage),
            "bude odeslána|bude odeslán|bude odesláno|pozvánka|vás zve|příchozí hovor",
        ),
        (
            Around(AccountChange),
            "nové heslo|současné heslo|aktuální heslo|staré heslo",
        ),
        (
            Permission,
            "chce posílat|vám chce|chce získat přístup|žádá o přístup|chce používat|\
             přístup k|vaší polohy|vaši polohu|místní síti|tomuto počítači|tomuto zařízení",
        ),
        (SignsIn, "přihlásit|přihlásit se|přihlášení"),
        (
            Inserts(SendMessage),
            "vložit|vložit a hledat|vložit a přejít",
        ),
        (
            Inserts(Credential),
            "vyplnit automaticky|automatické vyplňování|hesla|použít heslo|použít silné heslo",
        ),
        (Copies, "kopírovat|zkopírovat|vyjmout"),
        (Slides, "přejetím|přejeďte|přetáhněte"),
        (
            Harmless,
            "nedávno smazané|naposledy smazané|nepovolovat|obnovit nákupy|poslat kód|\
             odeslat kód|poslat kód znovu|znovu poslat kód|vymazat hledání|vymazat text|\
             zobrazit qr kód|opustit celou obrazovku|!čeština",
        ),
        (Currency, "korun|koruny|koruna"),
    ],
};
