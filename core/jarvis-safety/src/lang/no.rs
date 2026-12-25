//! Norwegian (Bokmål).
//!
//! Checked against interface texts of Adyen, Apple, Braintree, Firefox, Telegram, WordPress
//! (see `super`, "Sources"): of 395 different entries 309 stand in a text of at least one of
//! them, 199 in two or more.
//!
//! In none of them, from knowledge of the language: `godta invitasjon`, `avslå invitasjon`,
//! `avvis invitasjon`, `anmeld`, `besvar`, `direktesend`, `legg til i historie`, `del ditt`,
//! `ring opp`, `ring nå`, `ring til`, `ring nødnummer`, `sett inn penger`, `gi bidrag`,
//! `driks`, `godkjenn betaling`, `vipps`, `fullfør kjøp`, `legg inn bestilling`, `send
//! bestilling`, `bekreft bestilling`, `fullfør bestilling`, `lei film`, `lei nå`, `legg inn
//! bud`, `gi bud`, `leie`, `overskriv`, `glem nettverk`, `glem enhet`, `ødelegg`, `til
//! søppel`, `slett automatisk`, `bytt passord`, `bytt nummer`, `avslutt konto`, `lukk konto`,
//! `steng konto`, `deaktiver konto`, `si opp`, `avbryt abonnement`, `gå ut av gruppen`,
//! `tofaktorautentisering`, `avslutt kontoen`, `avslutt abonnementet`, `avbryt abonnementet`,
//! `meld deg ut`, `meld meg ut`, `stol på`, `del passord`, `eksporter passord`, `vis kode`,
//! `kopier kode`, `vis pin`, `gjenopprettingsfrase`, `passord og kontoer`, `pinkode`,
//! `engangskode`, `tekstmelding`, `hva tenker du på`, `anmeldelse`, `vil bli belastet`,
//! `donere`, `per måned`, `i måneden`, `din bestilling`, `handlevogn`, `kjøp i app`,
//! `bestille`, `reservere`, `går tapt`, `overskrive`, `avinstallere`, `har invitert deg`,
//! `anmelde`, `gammelt passord`, `avbestille`, `lokalt nettverk`, `denne datamaskinen`, `lim
//! inn og søk`, `fyll ut automatisk`, `sist slettet`, `gjenopprett kjøp`, `forlat
//! fullskjerm`, `ringe opp`, `del via`.

use super::App::{Calendar, Calls, Contacts, Phone, Settings, Store};
use super::{Language, Says::*};
use jarvis_proto::RiskCategory::*;

pub(super) const TABLE: Language = Language {
    code: "no",
    name: "Norwegian",
    unspaced: false,
    row_words: 3,
    rows: &[
        (
            Does(SendMessage),
            "send melding|send på nytt|send nå|send inn|svar alle|videresend|inviter|invitér|\
             godta invitasjon|avslå invitasjon|avvis invitasjon|anmeld|godkjenn invitasjon|\
             invitere",
        ),
        (Alone(SendMessage), "svar|besvar|avvis|avslå|be om"),
        (
            Does(PublicPost),
            "publiser|publisér|legg ut|last opp|kommenter|kommentér|legg til kommentar|\
             legg til en kommentar|skriv en kommentar|direktesend|legg til i historie|\
             del din|del ditt|del dine",
        ),
        (Alone(PublicPost), "del|kommentar|siter|sitér"),
        (
            Does(Call),
            "ring opp|ring tilbake|ring nå|ring til|ring nødnummer|videoanrop|taleanrop|\
             start anrop|nødanrop",
        ),
        (
            Does(Payment),
            "betal|betale|overfør penger|send penger|be om penger|fyll på penger|\
             legg til midler|ta ut penger|sett inn penger|doner|donér|gi bidrag|driks|selg|\
             bekreft betaling|godkjenn betaling|fullfør betaling|be om betaling|\
             dobbelttrykk for å betale|vipps",
        ),
        (
            Alone(Payment),
            "overfør|ta ut|fyll opp|autoriser|autorisere|konverter",
        ),
        (
            Does(Purchase),
            "kjøp|kjøpe|fullfør kjøp|bekreft kjøp|bestill|legg inn bestilling|\
             send bestilling|bekreft bestilling|bekreft ordre|fullfør bestilling|til kassen|\
             abonner|abonnér|prøv gratis|gratis prøveperiode|oppgrader|oppgradér|lei film|\
             lei nå|reserver|reservér|forhåndsbestill|forny|legg inn bud|gi bud",
        ),
        (Alone(Purchase), "kasse|kassen|leie"),
        (
            Does(Delete),
            "slett|slette|fjern|!tøm|nullstill|tilbakestill|gjenopprett|forkast|avinstaller|\
             avinstallér|erstatt|overskriv|tilbakekall|slutt å følge|til papirkurv|\
             til papirkurven|i papirkurven|angre sending|ikke lagre|glem dette nettverket|\
             glem nettverk|glem denne enheten|glem enhet|ødelegg|autoslett|til søppel|\
             slett automatisk|slett alt innhold og alle innstillinger|\
             tøm logg og nettstedsdata",
        ),
        (Alone(Delete), "papirkurv|papirkurven|kast"),
        (
            Does(AccountChange),
            "logg ut|logg av|endre passord|bytt passord|tilbakestill passord|\
             nullstill passord|endre kode|slå av kode|endre e-post|endre nummer|bytt nummer|\
             endre brukernavn|avslutt konto|lukk konto|steng konto|deaktiver konto|\
             avslutt abonnement|stopp abonnement|si opp|avbestill|kanseller|\
             avbryt abonnement|blokker|blokkér|forlat|gå ut av gruppe|gå ut av gruppen|\
             gjør til administrator|tofaktorautentisering|totrinnsbekreftelse|\
             avslutt kontoen|slett kontoen|endre passordet|avslutt abonnementet|\
             avbryt abonnementet|logg av iCloud|meld deg ut|meld meg ut",
        ),
        (
            Does(SystemSetting),
            "deaktiver|deaktivér|slå på|slå av|skru på|skru av|tillat|stol på|\
             installer profil|installer nå|last ned og installer|oppdater nå|start på nytt|\
             omstart|koble fra|aktivere|deaktivere|gi tilgang|skyv for å slå av",
        ),
        (
            Does(Credential),
            "vis passord|kopier passord|kopiér passord|del passord|eksporter passord|\
             vis kode|kopier kode|vis pin|gjenopprettingsnøkkel|gjenopprettingsfrase|\
             hemmelig frase",
        ),
        (AloneIn(Store, Purchase), "hent|installer|last ned|lei"),
        (AloneIn(Settings, Credential), "passord|passord og kontoer"),
        (
            AloneIn(Settings, AccountChange),
            "face id og kode|touch id og kode|kode",
        ),
        (AloneIn(Settings, SystemSetting), "installer"),
        (AloneIn(Calendar, SendMessage), "godta|kanskje"),
        (AloneIn(Calls, Call), "svar|godta|skyv for å svare"),
        (
            Confirms,
            "fortsett|bekreft|ferdig|fullført|fullfør|neste|godta|godkjenn|jeg forstår|\
             jeg skjønner|åpne|bli med|lagre|bruk|oppdater|gå videre|tillat",
        ),
        (Yes, "ja"),
        (Commits, "lagre|bruk|endre|oppdater|bekreft"),
        (
            SettingsPage,
            "innstillinger|konto|profil|personvern|sikkerhet|passord|personlig informasjon|\
             personopplysninger",
        ),
        (PriceVerb, "hent|last ned|installer|bli med|lås opp"),
        (
            Leaves,
            "avbryt|tilbake|lukk|ikke nå|nei|nei takk|senere|hopp over|rediger|endre|les mer|\
             lær mer|finn ut mer|mer info|hjelp|detaljer|meny|søk|hjem|startside|vilkår|\
             personvernerklæring",
        ),
        (Refuses, "avbryt|ikke tillat|ikke nå|senere|lukk"),
        (
            SecretField,
            "passord|tilgangskode|pinkode|verifiseringskode|bekreftelseskode|sikkerhetskode|\
             engangskode|kortnummer|utløpsdato|gjenopprettingsnøkkel",
        ),
        (Writes(SendMessage), "melding|tekstmelding|svar"),
        (
            Writes(PublicPost),
            "kommentar|innlegg|hva skjer|hva tenker du på|bildetekst|anmeldelse",
        ),
        (
            Amount,
            "beløp|pris|saldo|driks|gebyr|antall|totalt|totalbeløp",
        ),
        (
            Around(Payment),
            "totalt|totalbeløp|delsum|å betale|betaling|betalingsmåte|betalingsmetode|\
             kortnummer|fakturaadresse|faktureringsadresse|belastes|vil bli belastet|selge|\
             overføre|donere",
        ),
        (
            Around(Purchase),
            "per måned|i måneden|pr måned|per år|månedlig|årlig|abonnement|ordresammendrag|\
             din bestilling|ordren din|handlekurv|handlevogn|frakt|levering|kjøp i app|\
             bestille|abonnere|reservere",
        ),
        (
            Around(Delete),
            "slettet|fjernet|slettes|for godt|for alltid|kan ikke angres|går tapt|fjerne|\
             nullstille|tilbakestille|gjenopprette|forkaste|tømme|overskrive|erstatte|\
             tilbakekalle|avinstallere|sletting",
        ),
        (
            Around(SendMessage),
            "vil bli sendt|invitasjon|har invitert deg|innkommende anrop|sende|rapportere|\
             anmelde|videresende",
        ),
        (
            Around(AccountChange),
            "nytt passord|nåværende passord|gammelt passord|forlate|blokkere|logge ut|\
             logge av|avbestille|avslutte abonnementet",
        ),
        (
            Permission,
            "vil sende|vil bruke|vil ha|ønsker å|ønsker tilgang|tilgang til|din posisjon|\
             posisjonen din|lokalt nettverk|denne datamaskinen",
        ),
        (SignsIn, "logg inn|logg på"),
        (Inserts(SendMessage), "lim inn|lim inn og søk"),
        (
            Inserts(Credential),
            "autoutfyll|fyll ut automatisk|bruk passord|bruk sterkt passord",
        ),
        (Copies, "kopier|kopiér|klipp ut"),
        (Slides, "sveip|skyv|dra for"),
        (
            Harmless,
            "nylig slettet|sist slettet|ikke tillat|gjenopprett kjøp|tøm søk|vis qr-kode|\
             avslutt fullskjerm|forlat fullskjerm|fjern blokkering",
        ),
        (Around(PublicPost), "dele|publisere|kommentere|legge ut"),
        (Around(SystemSetting), "tillate"),
        (Around(Call), "ringe opp"),
        (Starts(SendMessage), "rapporter|rapportér|svar på"),
        (Starts(PublicPost), "del lenke|del med|del via"),
        (Starts(SystemSetting), "aktiver|aktivér"),
        (Currency, "kroner|krone"),
        (AloneIn(Phone, Call), "ring"),
        (AloneIn(Contacts, Call), "ring"),
    ],
};
