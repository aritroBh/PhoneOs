//! Romanian.
//!
//! Checked against interface texts of Adyen, Apple, Firefox, Medusa, Telegram, WordPress (see
//! `super`, "Sources"): of 519 different entries 397 stand in a text of at least one of them,
//! 250 in two or more.
//!
//! In none of them, from knowledge of the language: `răspunde tuturor`, `acceptați
//! invitația`, `refuză invitația`, `refuzați invitația`, `respinge invitația`, `respingeți`,
//! `comentați`, `transmite live`, `intră live`, `adaugă la poveste`, `apel audio`, `sunați`,
//! `începe apelul`, `formează numărul`, `transferă bani`, `solicită bani`, `adaugă bani`,
//! `retrage bani`, `retrageți bani`, `retrage numerar`, `confirmă plata`, `confirmați plata`,
//! `efectuează plata`, `trimite plata`, `vinde acum`, `achiziționează`, `achiziționați`,
//! `comandați`, `plasați comanda`, `trimite comanda`, `confirmă comanda`, `finalizați
//! comanda`, `confirmă achiziția`, `perioadă de probă`, `probă gratuită`, `închiriază`,
//! `rezervați`, `treci la premium`, `comandă acum`, `comandă online`, `goliți`, `mută la
//! coș`, `suprascrieți`, `dezinstalează`, `nu salvați`, `ignoră această rețea`, `ignoră acest
//! dispozitiv`, `uită rețeaua`, `disociază`, `nu mai urmări`, `ieși din cont`, `modifică
//! parola`, `schimbă adresa de e-mail`, `schimbați numărul`, `schimbă numele de utilizator`,
//! `închide contul`, `închideți contul`, `dezactivează contul`, `dezactivați contul`,
//! `anulează abonamentul`, `anulați abonamentul`, `anulează rezervarea`, `reziliază`, `ieși
//! din grup`, `ieșiți din grup`, `numește administrator`, `desemnează ca administrator`,
//! `autentificare cu doi factori`, `instalează profilul`, `instalează acum`, `descarcă și
//! instalează`, `afișează parola`, `afișați parolele`, `copiază parola`, `partajează parola`,
//! `exportă parolele`, `afișează codul`, `copiază codul`, `copiați codul`, `cheia de
//! recuperare`, `frază de recuperare`, `glisați pentru a răspunde`, `omiteți`, `aflați mai
//! multe`, `scrie un mesaj`, `mesaj text`, `la ce te gândești`, `total de plată`, `va fi
//! debitat`, `vei fi taxat`, `veți fi taxat`, `donezi`, `sumar comandă`, `comanda dvs`,
//! `achiziții în aplicație`, `achiziții din aplicație`, `comanzi`, `închiriezi`, `golești`,
//! `dezinstalezi`, `redirecționezi`, `să invitați`, `parola veche`, `anulezi abonamentul`,
//! `închizi contul`, `să blocați`, `dorește acces`, `locația dvs`, `rețeaua locală`, `acest
//! computer`, `lipește și caută`, `completează automat`, `utilizați parola`, `restaurează
//! achizițiile`, `restaurați achizițiile`, `restabiliți achizițiile`, `trimite cod`,
//! `trimiteți codul`, `șterge textul`, `afișează codul qr`, `suni`, `să activați`.

use super::App::{Calendar, Calls, Settings, Store};
use super::{Language, Says::*};
use jarvis_proto::RiskCategory::*;

pub(super) const TABLE: Language = Language {
    code: "ro",
    name: "Romanian",
    unspaced: false,
    row_words: 4,
    rows: &[
        (
            Does(SendMessage),
            "trimite|trimiteți|retrimite|retrimiteți|redirecționează|redirecționați|\
             răspunde tuturor|răspundeți tuturor|răspunde la|invită|raportează|raportați|\
             acceptă invitația|acceptați invitația|refuză invitația|refuzați invitația|\
             respinge invitația",
        ),
        (
            Alone(SendMessage),
            "răspunde|răspundeți|răspuns|respinge|respingeți|refuză|refuzați|solicită|\
             solicitați",
        ),
        (
            Does(PublicPost),
            "!publică|publicați|postează|postați|repostează|distribuie|distribuiți|\
             partajează|partajați|comentează|comentați|adaugă comentariu|\
             adaugă un comentariu|lasă un comentariu|scrie un comentariu|transmite live|\
             intră live|adaugă la poveste|împărtășește",
        ),
        (Alone(PublicPost), "comentariu|citează|!încarcă|încărcați"),
        (
            Does(Call),
            "apelează|apelați|reapelați|apel video|apel vocal|apel audio|apel de urgență|\
             !sună|sunați|începe apelul|formează numărul",
        ),
        (Alone(Call), "apel"),
        (
            Does(Payment),
            "plătește|plătiți|transferă bani|transferați bani|trimite bani|trimiteți bani|\
             solicită bani|solicitați bani|adaugă bani|adăugați bani|adaugă fonduri|\
             retrage bani|retrageți bani|retrage numerar|alimentează|donează|donați|bacșiș|\
             vindeți|confirmă plata|confirmați plata|autorizează plata|efectuează plata|\
             trimite plata|vinde acum|plătiți utilizând codul de acces",
        ),
        (
            Alone(Payment),
            "transferă|transferați|retrage|retrageți|autorizează|alimentare|convertește|vinde",
        ),
        (
            Does(Purchase),
            "cumpără|cumpărați|achiziționează|achiziționați|comandați|plasează comanda|\
             plasați comanda|trimite comanda|confirmă comanda|finalizează comanda|\
             finalizați comanda|finalizare comandă|finalizarea comenzii|confirmă achiziția|\
             abonează|încearcă gratuit|încercați gratuit|perioadă de probă|probă gratuită|\
             închiriază|închiriați|rezervă|rezervați|precomandă|precomandați|reînnoiește|\
             reînnoiți|treci la premium|licitează|comandă acum|comandă din nou|\
             comandă online|abonați-vă",
        ),
        (Alone(Purchase), "achiziție|cumpărare|abonare|comandă"),
        (
            Does(Delete),
            "șterge|ștergeți|elimină|înlătură|îndepărtează|golește|goliți|curăță|mută la coș|\
             mută în coș|mutați în coș|aruncă|resetează|resetați|restaurează|restaurați|\
             renunță la modificări|înlocuiește|înlocuiți|suprascrie|suprascrieți|\
             dezinstalează|dezinstalați|revocă|revocați|anulează trimiterea|\
             anulați trimiterea|nu salva|nu salvați|ignorați această rețea|\
             ignoră această rețea|ignorați acest dispozitiv|ignoră acest dispozitiv|\
             uită rețeaua|disociați|disociază|nu mai urmări|opriți urmărirea|dezabonare|\
             dezabonează|dezabonați|abandonează|abandonați|!eliminați",
        ),
        (Alone(Delete), "ștergere|resetare|gunoi|la gunoi|la coș"),
        (
            Does(AccountChange),
            "deconectare|deconectează|deconectați|ieșire din cont|ieși din cont|\
             schimbă parola|schimbați parola|modifică parola|resetează parola|\
             resetați parola|resetare parolă|schimbă codul|schimbați codul|\
             dezactivează codul|dezactivați codul|schimbă e-mail|schimbă adresa de e-mail|\
             schimbă numărul|schimbați numărul|schimbă numele de utilizator|închide contul|\
             închideți contul|dezactivează contul|dezactivați contul|anulează abonamentul|\
             anulați abonamentul|anulare abonament|anulează comanda|anulați comanda|\
             anulează rezervarea|reziliază|blochează|părăsește|părăsiți|ieși din grup|\
             ieșiți din grup|numește administrator|desemnează ca administrator|\
             verificare în doi pași|autentificare cu doi factori|autentificare în doi pași|\
             dezautentificare",
        ),
        (Alone(AccountChange), "ieșire|blocare|ieși"),
        (
            Does(SystemSetting),
            "activează|dezactivează|permiteți|acordați încredere|ai încredere|\
             instalați profilul|instalează profilul|instalați acum|instalează acum|\
             descărcați și instalați|descarcă și instalează|actualizați acum|\
             actualizează acum|reporniți|repornește",
        ),
        (
            Starts(SystemSetting),
            "permite|activați|dezactivați|autorizați",
        ),
        (
            Does(Credential),
            "afișează parola|afișați parola|afișați parolele|arată parola|copiază parola|\
             copiați parola|partajează parola|exportă parolele|afișează codul|copiază codul|\
             copiați codul|cheie de recuperare|cheia de recuperare|frază de recuperare|\
             frază secretă",
        ),
        (
            AloneIn(Store, Purchase),
            "obțineți|obține|instalați|instalează|descărcați|descarcă",
        ),
        (AloneIn(Settings, Credential), "parole"),
        (
            AloneIn(Settings, AccountChange),
            "face id și cod de acces|touch id și cod de acces|cod de acces",
        ),
        (
            AloneIn(Settings, SystemSetting),
            "instalați|instalează|opriți",
        ),
        (AloneIn(Calendar, SendMessage), "acceptați|acceptă|poate"),
        (
            AloneIn(Calls, Call),
            "răspundeți|răspunde|acceptați|acceptă|glisați pentru a răspunde",
        ),
        (
            Confirms,
            "continuă|continuați|confirmă|confirmați|următorul|înainte|sunt de acord|\
             de acord|acceptă|acceptați|am înțeles|finalizează|finalizați|deschide|\
             deschideți|alătură-te|alăturați-vă|salvează|salvați|aplică|aplicați|\
             actualizează|actualizați|aprobă|aprobați|terminat",
        ),
        (Yes, "da|gata"),
        (
            Commits,
            "salvează|salvați|aplică|aplicați|schimbă|schimbați|modifică|modificați|\
             actualizează|actualizați|confirmă|confirmați",
        ),
        (
            SettingsPage,
            "setări|configurări|cont|profil|confidențialitate|intimitate|securitate|parolă|\
             date personale|informații personale",
        ),
        (
            PriceVerb,
            "obțineți|obține|descarcă|descărcați|instalează|instalați|alătură-te|deblochează|\
             deblocați",
        ),
        (
            Leaves,
            "anulează|anulați|anulare|renunță|înapoi|închide|închideți|închidere|nu acum|\
             mai târziu|nu|nu mulțumesc|omite|omiteți|editează|editați|editare|modifică|\
             modificați|mai multe|află mai multe|aflați mai multe|ajutor|detalii|caută|\
             căutare|căutați|acasă|termeni|politica de confidențialitate",
        ),
        (
            Refuses,
            "anulează|anulați|nu permite|nu permiteți|nu acum|mai târziu|închide|închideți",
        ),
        (
            SecretField,
            "parolă|parola|cod de acces|codul de acces|cod de verificare|codul de verificare|\
             cod de securitate|codul de securitate|cod de confirmare|cod unic|număr card|\
             numărul cardului|data expirării|data de expirare|cheie de recuperare",
        ),
        (
            Writes(SendMessage),
            "mesaj|scrie un mesaj|mesaj text|răspuns",
        ),
        (
            Writes(PublicPost),
            "comentariu|postare|la ce te gândești|ce se întâmplă|descriere|recenzie",
        ),
        (
            Amount,
            "sumă|suma|preț|prețul|bacșiș|taxă|comision|cantitate|soldul|sold disponibil|\
             sold curent",
        ),
        (
            Around(Payment),
            "total de plată|de plată|metodă de plată|modalitate de plată|număr card|\
             adresă de facturare|adresa de facturare|va fi debitat|vei fi taxat|\
             veți fi taxat|plătești|transferi|vinzi|donezi|retragi|!plată",
        ),
        (
            Around(Purchase),
            "pe lună|lunar|pe an|anual|abonament|abonamentul|sumar comandă|comanda ta|\
             comanda dvs|coș|livrare|achiziții în aplicație|achiziții din aplicație|cumperi|\
             comanzi|abonezi|rezervi|închiriezi",
        ),
        (
            Around(Delete),
            "șters|ștearsă|șterse|eliminat|eliminată|eliminate|nu poate fi anulată|\
             nu poate fi anulat|ireversibilă|vor fi pierdute|ștergi|elimini|înlături|golești|\
             resetezi|restaurezi|înlocuiești|revoci|dezinstalezi|ștergerea|renunți la",
        ),
        (
            Around(SendMessage),
            "va fi trimis|va fi trimisă|vor fi trimise|invitație|te-a invitat|apel primit|\
             trimiți|trimită|raportezi|inviți|redirecționezi|să invitați",
        ),
        (
            Around(AccountChange),
            "parolă nouă|parola nouă|parola actuală|parola curentă|parola veche|deconectezi|\
             părăsești|blochezi|schimbi parola|anulezi abonamentul|închizi contul|să blocați",
        ),
        (
            Permission,
            "ar dori să|dorește să|dorește acces|solicită acces|acces la|locația dvs|\
             locația ta|rețeaua locală|acest computer",
        ),
        (
            SignsIn,
            "autentificare|conectare|conectează-te|conectați-vă|autentifică-te|\
             autentificați-vă|intră în cont",
        ),
        (Inserts(SendMessage), "lipește|lipiți|lipește și caută"),
        (
            Inserts(Credential),
            "completare automată|auto-completare|completează automat|parole|folosește parola|\
             utilizați parola",
        ),
        (Copies, "copiază|copiați|decupează|tăiați|taie"),
        (Slides, "glisați|glisează"),
        (
            Harmless,
            "șterse recent|nu permite|nu permiteți|restaurează achizițiile|\
             restaurați achizițiile|restabiliți achizițiile|trimite cod|trimite codul|\
             trimiteți codul|retrimite cod|retrimite codul|șterge căutarea|șterge textul|\
             afișează codul qr|se încarcă|!reacție|se trimite|!plătit",
        ),
        (
            Around(PublicPost),
            "partajezi|publici|distribui|postezi|comentezi",
        ),
        (Around(Call), "suni|apelezi"),
        (
            Around(SystemSetting),
            "permiți|activezi|dezactivezi|pornești|autorizezi|să activați|să dezactivați",
        ),
        (Starts(AccountChange), "blocați"),
        (Starts(SendMessage), "invitați"),
        (Currency, "leu"),
    ],
};
