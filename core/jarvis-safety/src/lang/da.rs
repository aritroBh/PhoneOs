//! Danish.
//!
//! Checked against interface texts of Adyen, Apple, Braintree, Firefox, Telegram, WordPress
//! (see `super`, "Sources"): of 396 different entries 310 stand in a text of at least one of
//! them, 189 in two or more.
//!
//! In none of them, from knowledge of the language: `afvis invitation`, `anmeld`, `gå live`,
//! `tilføj til historie`, `føj til historie`, `del dine`, `ring nu`, `start opkald`, `foretag
//! opkald`, `hæv penge`, `gennemfør køb`, `afgiv ordre`, `afgiv bestilling`, `bekræft ordre`,
//! `gennemfør ordre`, `prøv gratis`, `gratis prøveperiode`, `leje`, `book nu`, `byd nu`, `lej
//! nu`, `lej film`, `send ordre`, `send bestilling`, `afinstaller`, `afinstallér`, `følg ikke
//! længere`, `stop med at følge`, `glem netværk`, `glem enhed`, `destruer`, `skift
//! brugernavn`, `luk konto`, `deaktiver konto`, `deaktivér konto`, `annuller abonnement`,
//! `annuller bestilling`, `annuller reservation`, `afbestil`, `tofaktorgodkendelse`,
//! `totrinsbekræftelse`, `luk kontoen`, `deaktiver kontoen`, `annuller abonnementet`, `afmeld
//! abonnementet`, `skift adgangskoden`, `frameld`, `meld mig ud`, `meld dig ud`, `hav
//! tillid`, `sluk`, `tænd`, `vis adgangskoder`, `del adgangskode`, `eksporter adgangskoder`,
//! `vis kode`, `kopier kode`, `vis pinkode`, `gendannelsessætning`, `adgangskoder og konti`,
//! `face id og kode`, `engangskode`, `hvad sker der`, `hvad har du på hjerte`, `vil blive
//! opkrævet`, `donere`, `om året`, `køb i app`, `reservere`, `overskrive`, `afinstallere`,
//! `gammel adgangskode`, `opsige`, `afbestille`, `ønsker adgang`, `lokale netværk`, `denne
//! computer`, `indsæt og søg`, `udfyld automatisk`, `senest slettede`, `nyligt slettet`,
//! `gendan køb`, `forlad fuld skærm`, `publicere`, `del via`, `kroner`.

use super::App::{Calendar, Calls, Contacts, Phone, Settings, Store};
use super::{Language, Says::*};
use jarvis_proto::RiskCategory::*;

pub(super) const TABLE: Language = Language {
    code: "da",
    name: "Danish",
    unspaced: false,
    row_words: 3,
    rows: &[
        (
            Does(SendMessage),
            "send besked|send igen|send nu|svar alle|videresend|inviter|invitér|\
             accepter invitation|afvis invitation|anmeld|indsend|anmod om",
        ),
        (Alone(SendMessage), "svar|besvar|afvis|anmod"),
        (
            Does(PublicPost),
            "udgiv|publicer|publicér|slå op|læg op|kommenter|kommentér|tilføj kommentar|\
             skriv en kommentar|gå live|tilføj til historie|føj til historie|del din|del dit|\
             del dine",
        ),
        (Alone(PublicPost), "del|kommentar|citer|citér|genopslå"),
        (
            Does(Call),
            "ring op|ring til|ring tilbage|ring nu|videoopkald|start opkald|foretag opkald|\
             nødopkald",
        ),
        (
            Does(Payment),
            "betal|betale|overfør penge|send penge|anmod om penge|indsæt penge|hæv penge|\
             tank op|doner|donér|giv et bidrag|drikkepenge|sælg|bekræft betaling|\
             godkend betaling|gennemfør betaling|dobbeltklik for at betale",
        ),
        (
            Alone(Payment),
            "overfør|hæv|konverter|konvertér|overdrag|autoriser|autorisér",
        ),
        (
            Does(Purchase),
            "køb|gennemfør køb|bekræft køb|bestil|afgiv ordre|afgiv bestilling|bekræft ordre|\
             godkend ordre|gennemfør ordre|til kassen|abonner|abonnér|abonnere|prøv gratis|\
             prøv det gratis|gratis prøveperiode|opgrader|opgradér|leje|book nu|reserver|\
             reservér|forudbestil|forny|afgiv bud|byd nu|lej nu|lej film|send ordre|\
             send bestilling",
        ),
        (Alone(Purchase), "kasse|kassen|lej"),
        (
            Does(Delete),
            "slet|slette|fjern|ryd|!tøm|nulstil|gendan|kassér|kasser|afinstaller|afinstallér|\
             erstat|overskriv|tilbagekald|følg ikke længere|stop med at følge|\
             afmeld abonnement|til papirkurv|til papirkurven|i papirkurven|\
             fortryd afsendelse|gem ikke|glem dette netværk|glem netværk|glem denne enhed|\
             glem enhed|ophæv pardannelse|destruer|genskab|følg ikke|slet automatisk|\
             slet alt indhold og alle indstillinger|ryd historik og webstedsdata",
        ),
        (Alone(Delete), "papirkurv|papirkurven|afmeld|skraldespand"),
        (
            Does(AccountChange),
            "log ud|skift adgangskode|nulstil adgangskode|skift kode|slå kode fra|\
             slå adgangskode fra|skift e-mail|skift nummer|skift telefonnummer|\
             skift brugernavn|luk konto|deaktiver konto|deaktivér konto|opsig|\
             annuller abonnement|annuller ordre|annuller bestilling|annuller reservation|\
             afbestil|bloker|blokér|forlad|gør til administrator|tofaktorgodkendelse|\
             totrinsgodkendelse|totrinsbekræftelse|luk kontoen|deaktiver kontoen|\
             annuller abonnementet|afmeld abonnementet|skift adgangskoden|log ud af iCloud|\
             frameld|meld mig ud|meld dig ud",
        ),
        (
            Does(SystemSetting),
            "deaktiver|deaktivér|slå til|slå fra|tillad|hav tillid|installer profil|\
             installer nu|installér nu|hent og installer|opdater nu|opdatér nu|genstart|\
             luk ned|afbryd forbindelse|frakobl|start igen|aktivere|deaktivere",
        ),
        (Alone(SystemSetting), "sluk|tænd"),
        (
            Does(Credential),
            "vis adgangskode|vis adgangskoder|kopier adgangskode|kopiér adgangskode|\
             del adgangskode|eksporter adgangskoder|vis kode|kopier kode|vis pinkode|\
             gendannelsesnøgle|gendannelsessætning|hemmelig frase",
        ),
        (AloneIn(Store, Purchase), "hent|installer"),
        (
            AloneIn(Settings, Credential),
            "adgangskoder|adgangskoder og konti",
        ),
        (
            AloneIn(Settings, AccountChange),
            "face id og adgangskode|touch id og adgangskode|adgangskode|face id og kode",
        ),
        (AloneIn(Settings, SystemSetting), "installer"),
        (AloneIn(Calendar, SendMessage), "accepter|acceptér|måske"),
        (AloneIn(Calls, Call), "svar|accepter|skub for at svare"),
        (
            Confirms,
            "fortsæt|bekræft|færdig|udført|næste|enig|accepter|acceptér|godkend|forstået|\
             afslut|åbn|deltag|anvend|opdater|opdatér|tillad",
        ),
        (Yes, "ja|gem"),
        (Commits, "gem|anvend|skift|rediger|opdater|bekræft"),
        (
            SettingsPage,
            "indstillinger|konto|profil|privatliv|anonymitet|sikkerhed|adgangskode|\
             personlige oplysninger",
        ),
        (PriceVerb, "hent|installer|deltag|lås op"),
        (
            Leaves,
            "annuller|annullér|fortryd|tilbage|luk|ikke nu|nej|nej tak|senere|spring over|\
             rediger|skift|læs mere|få mere at vide|hjælp|detaljer|søg|hjem|startside|vilkår|\
             privatlivspolitik",
        ),
        (Refuses, "annuller|annullér|tillad ikke|ikke nu|senere|luk"),
        (
            SecretField,
            "adgangskode|kodeord|pinkode|bekræftelseskode|sikkerhedskode|engangskode|\
             kortnummer|udløbsdato|gendannelsesnøgle",
        ),
        (Writes(SendMessage), "besked|svar"),
        (
            Writes(PublicPost),
            "kommentar|opslag|hvad sker der|hvad har du på hjerte|billedtekst|anmeldelse",
        ),
        (
            Amount,
            "beløb|pris|saldo|drikkepenge|gebyr|antal|i alt|samlet beløb",
        ),
        (
            Around(Payment),
            "i alt|samlet beløb|at betale|betaling|betalingsmetode|kortnummer|\
             faktureringsadresse|opkræves|vil blive opkrævet|sælge|overføre|donere",
        ),
        (
            Around(Purchase),
            "pr måned|om måneden|pr år|om året|månedlig|årlig|abonnement|ordreoversigt|\
             din ordre|din bestilling|kurv|indkøbskurv|forsendelse|fragt|levering|køb i app|\
             købe|bestille|reservere",
        ),
        (
            Around(Delete),
            "slettet|fjernet|slettes|for altid|kan ikke fortrydes|går tabt|fjerne|nulstille|\
             gendanne|kassere|rydde|tømme|overskrive|erstatte|tilbagekalde|afinstallere|\
             sletning",
        ),
        (
            Around(SendMessage),
            "vil blive sendt|har inviteret dig|indgående opkald|sende|rapportere|anmelde|\
             invitere|videresende",
        ),
        (
            Around(AccountChange),
            "ny adgangskode|nuværende adgangskode|gammel adgangskode|forlade|blokere|\
             logge ud|opsige|afbestille|ændre din adgangskode",
        ),
        (
            Permission,
            "vil gerne|ønsker at|ønsker adgang|adgang til|din lokalitet|din placering|\
             lokale netværk|denne computer",
        ),
        (SignsIn, "log ind"),
        (Inserts(SendMessage), "indsæt|sæt ind|indsæt og søg"),
        (
            Inserts(Credential),
            "autoudfyld|udfyld automatisk|adgangskoder|brug adgangskode|\
             brug stærk adgangskode",
        ),
        (Copies, "kopier|kopiér|klip"),
        (Slides, "skub|stryg"),
        (
            Harmless,
            "slettet for nylig|senest slettede|nyligt slettet|tillad ikke|gendan køb|\
             ryd søgning|ryd tekst|vis qr-kode|afslut fuld skærm|forlad fuld skærm|\
             fjern blokering",
        ),
        (Around(PublicPost), "dele|udgive|publicere|kommentere"),
        (Around(SystemSetting), "tillade|frakoble|genstarte"),
        (Around(Call), "ringe op"),
        (Starts(SendMessage), "rapporter|rapportér|svar på"),
        (Starts(PublicPost), "del link|del med|del via"),
        (Starts(SystemSetting), "aktiver|aktivér"),
        (Currency, "kroner|krone"),
        (AloneIn(Phone, Call), "ring"),
        (AloneIn(Contacts, Call), "ring"),
    ],
};
