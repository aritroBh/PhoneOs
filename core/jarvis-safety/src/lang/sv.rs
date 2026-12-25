//! Swedish.
//!
//! Checked against interface texts of Adyen, Apple, Braintree, Element, Firefox, Medusa,
//! Telegram, WordPress (see `super`, "Sources"): of 377 different entries 298 stand in a text
//! of at least one of them, 212 in two or more.
//!
//! In none of them, from knowledge of the language: `avvisa inbjudan`, `twittra`, `gå live`,
//! `lägg till i story`, `ring upp`, `ring nu`, `ring samtal`, `ring nödnummer`, `starta
//! samtal`, `nödsamtal`, `ta ut pengar`, `fyll på saldo`, `swisha`, `godkänn betalning`,
//! `växla in`, `skicka beställning`, `bekräfta beställning`, `slutför beställning`, `testa
//! gratis`, `hyra`, `boka`, `lägg bud`, `teckna abonnemang`, `teckna prenumeration`, `skriv
//! över`, `ångra skicka`, `glöm nätverk`, `glöm enhet`, `förstör`, `ändra e-postadress`,
//! `ändra användarnamn`, `stäng konto`, `avsluta konto`, `avsluta abonnemang`, `säg upp`,
//! `avboka`, `avbeställ`, `avbryt prenumeration`, `gå ur grupp`, `gå ur gruppen`, `avsluta
//! kontot`, `stäng kontot`, `inaktivera kontot`, `avsluta abonnemanget`, `byt lösenordet`,
//! `ändra lösenordet`, `dela lösenord`, `exportera lösenord`, `visa kod`, `kopiera kod`,
//! `visa pin`, `återställningsfras`, `lösenord och konton`, `face id och lösenkod`, `touch id
//! och lösenkod`, `pinkod`, `vad gör du just nu`, `omdöme`, `ordersammanfattning`, `köp i
//! app`, `beställa`, `går förlorad`, `gammalt lösenord`, `lokala nätverk`, `den här datorn`,
//! `klistra in och sök`, `klistra in och gå`, `fyll i automatiskt`, `använd starkt lösenord`,
//! `skjut`, `nyligen raderade`, `nyligen borttagna`, `återställ köp`, `skicka ny kod`, `rensa
//! sökfältet`, `lämna helskärm`, `avsluta helskärm`, `lämna helskärmsläge`, `krona`.

use super::App::{Calendar, Calls, Contacts, Phone, Settings, Store};
use super::{Language, Says::*};
use jarvis_proto::RiskCategory::*;

pub(super) const TABLE: Language = Language {
    code: "sv",
    name: "Swedish",
    unspaced: false,
    row_words: 3,
    rows: &[
        (
            Does(SendMessage),
            "skicka|svara alla|vidarebefordra|bjud in|acceptera inbjudan|avböj inbjudan|\
             avvisa inbjudan|rapportera|anmäl|svara på|!sänd",
        ),
        (Alone(SendMessage), "svara|avvisa|avböj|neka|begär"),
        (
            Does(PublicPost),
            "publicera|dela|ladda upp|kommentera|lägg till kommentar|lägg till en kommentar|\
             skriv en kommentar|lämna en kommentar|twittra|lägg upp|gå live|börja sända|\
             lägg till i story",
        ),
        (Alone(PublicPost), "posta|kommentar|citera"),
        (
            Does(Call),
            "ring upp|ring tillbaka|ring nu|ring samtal|ring nödnummer|videosamtal|\
             röstsamtal|starta samtal|nödsamtal|slå nummer|ring igen",
        ),
        (Alone(Call), "samtal|nödanrop"),
        (
            Does(Payment),
            "betala|överför pengar|skicka pengar|begär pengar|sätt in pengar|ta ut pengar|\
             fyll på saldo|swisha|donera|skänk en gåva|dricks|sälj|sälja|bekräfta betalning|\
             godkänn betalning|genomför betalning|betala genom att dubbelklicka",
        ),
        (
            Alone(Payment),
            "överför|ta ut|fyll på|auktorisera|konvertera|växla in|överföring",
        ),
        (
            Does(Purchase),
            "!köp|köpa|slutför köp|bekräfta köp|beställ|lägg beställning|skicka beställning|\
             bekräfta beställning|slutför beställning|till kassan|prenumerera|abonnera|\
             prova gratis|testa gratis|gratis provperiod|uppgradera|hyr|hyra|boka|reservera|\
             förbeställ|förnya|lägg bud|teckna abonnemang|teckna prenumeration",
        ),
        (Alone(Purchase), "kassa|kassan"),
        (
            Does(Delete),
            "radera|ta bort|rensa|!töm|återställ|nollställ|kassera|kasta|avinstallera|ersätt|\
             byt ut|skriv över|återkalla|sluta följa|avprenumerera|till papperskorgen|\
             i papperskorgen|lägg i papperskorg|dra tillbaka|ångra skicka|spara inte|\
             glöm nätverk|glöm det här nätverket|glöm enhet|glöm den här enheten|koppla bort|\
             autoradera|!förstör|radera allt innehåll och inst|\
             rensa historik och webbplatsdata|!släng",
        ),
        (Alone(Delete), "papperskorg|papperskorgen|sudda"),
        (
            Does(AccountChange),
            "logga ut|byt lösenord|ändra lösenord|återställ lösenord|byt lösenkod|\
             ändra lösenkod|slå av lösenkod|stäng av lösenkod|byt e-post|ändra e-postadress|\
             byt nummer|byt telefonnummer|ändra användarnamn|stäng konto|avsluta konto|\
             inaktivera konto|avsluta prenumeration|avsluta abonnemang|säg upp|avboka|\
             avbeställ|avbryt prenumeration|blockera|lämna|gå ur grupp|gå ur gruppen|\
             gör till administratör|tvåfaktorsautentisering|tvåstegsverifiering|\
             avsluta kontot|stäng kontot|inaktivera kontot|avsluta prenumerationen|\
             avsluta abonnemanget|byt lösenordet|ändra lösenordet|logga ut från iCloud",
        ),
        (
            Does(SystemSetting),
            "aktivera|inaktivera|avaktivera|slå på|slå av|stäng av|tillåt|lita på|\
             installera profil|installera nu|hämta och installera|uppdatera nu|starta om|\
             koppla från|koppla ifrån|!sätt på",
        ),
        (
            Does(Credential),
            "visa lösenord|kopiera lösenord|dela lösenord|exportera lösenord|visa kod|\
             kopiera kod|visa pin|återställningsnyckel|återställningsfras|hemlig fras",
        ),
        (AloneIn(Store, Purchase), "hämta|installera"),
        (
            AloneIn(Settings, Credential),
            "lösenord|lösenord och konton",
        ),
        (
            AloneIn(Settings, AccountChange),
            "face id och lösenkod|touch id och lösenkod|lösenkod",
        ),
        (AloneIn(Settings, SystemSetting), "installera"),
        (AloneIn(Calendar, SendMessage), "acceptera|kanske"),
        (AloneIn(Calls, Call), "svara|acceptera|dra för att svara"),
        (
            Confirms,
            "fortsätt|bekräfta|klar|klart|nästa|godkänn|acceptera|jag förstår|uppfattat|\
             slutför|öppna|gå med|anslut|spara|tillämpa|använd|uppdatera|tillåt|skicka",
        ),
        (Yes, "ja"),
        (Commits, "spara|tillämpa|ändra|uppdatera|bekräfta|byt"),
        (
            SettingsPage,
            "inställningar|konto|profil|integritet|sekretess|säkerhet|lösenord|\
             personlig information|personuppgifter",
        ),
        (
            PriceVerb,
            "hämta|ladda ner|installera|gå med|starta|lås upp",
        ),
        (
            Leaves,
            "avbryt|tillbaka|stäng|inte nu|nej|nej tack|senare|hoppa över|ändra|redigera|\
             läs mer|mer information|lär dig mer|hjälp|detaljer|meny|sök|hem|startsida|\
             villkor|integritetspolicy",
        ),
        (Refuses, "avbryt|tillåt inte|inte nu|senare|stäng"),
        (
            SecretField,
            "lösenord|lösenkod|pinkod|verifieringskod|säkerhetskod|engångskod|bekräftelsekod|\
             kortnummer|utgångsdatum|giltig till|återställningsnyckel",
        ),
        (Writes(SendMessage), "meddelande|textmeddelande|svar|svara"),
        (
            Writes(PublicPost),
            "kommentar|inlägg|vad händer|vad gör du just nu|bildtext|omdöme|recension",
        ),
        (
            Amount,
            "belopp|summa|pris|saldo|dricks|avgift|antal|totalt|totalbelopp",
        ),
        (
            Around(Payment),
            "totalt|totalbelopp|summa|delsumma|att betala|betalning|betalningsmetod|\
             betalningssätt|kortnummer|faktureringsadress|fakturaadress|debiteras|överföra",
        ),
        (
            Around(Purchase),
            "per månad|per år|månadsvis|årligen|prenumeration|abonnemang|ordersammanfattning|\
             din beställning|varukorg|kundvagn|frakt|leverans|köp i app|beställa",
        ),
        (
            Around(Delete),
            "raderad|raderat|raderade|borttagen|borttaget|borttagna|tas bort|raderas|\
             kan inte ångras|går inte att ångra|går förlorad|går förlorade|återställa|\
             ersätta|förstöra|nollställa|ignorera ändringar|tömma",
        ),
        (
            Around(SendMessage),
            "kommer att skickas|inbjudan|har bjudit in dig|inkommande samtal|anmäla|bjuda in",
        ),
        (
            Around(AccountChange),
            "nytt lösenord|nuvarande lösenord|gammalt lösenord|byta lösenord",
        ),
        (
            Permission,
            "vill använda|vill skicka|vill ha|vill få|vill komma åt|åtkomst till|din plats|\
             lokala nätverk|den här datorn",
        ),
        (SignsIn, "logga in"),
        (
            Inserts(SendMessage),
            "klistra in|klistra in och sök|klistra in och gå",
        ),
        (
            Inserts(Credential),
            "autofyll|fyll i automatiskt|använd lösenord|använd starkt lösenord",
        ),
        (Copies, "kopiera|klipp ut"),
        (Slides, "svep|skjut|dra för"),
        (
            Harmless,
            "senast raderade|nyligen raderade|nyligen borttagna|tillåt inte|återställ köp|\
             skicka kod|skicka koden|skicka kod igen|skicka ny kod|rensa sökning|\
             rensa sökfältet|rensa text|visa qr-kod|lämna helskärm|avsluta helskärm|\
             lämna helskärmsläge|!pågår|!förlåt|ta bort blockering",
        ),
        (Around(Call), "ringa"),
        (Around(SystemSetting), "tillåta|tillåter|stänga av"),
        (Currency, "kronor|krona"),
        (AloneIn(Phone, Call), "ring"),
        (AloneIn(Contacts, Call), "ring"),
    ],
};
