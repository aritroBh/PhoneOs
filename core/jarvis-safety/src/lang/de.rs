//! German.
//!
//! Checked against interface texts of Adyen, Apple, Braintree, Element, Firefox, Medusa,
//! Telegram, WordPress (see `super`, "Sources"): of 412 different entries 299 stand in a text
//! of at least one of them, 205 in two or more.
//!
//! In none of them, from knowledge of the language: `publizieren`, `kommentar schreiben`,
//! `jetzt posten`, `beitrag posten`, `beitrag erstellen`, `twittern`, `live gehen`, `zur
//! story hinzufügen`, `reposten`, `anruf annehmen`, `anruf ablehnen`, `notruf wählen`,
//! `notruf absetzen`, `audioanruf`, `jetzt zahlen`, `später zahlen`, `geld abheben`, `geld
//! übertragen`, `guthaben aufladen`, `konto aufladen`, `zahlung freigeben`, `zahlung senden`,
//! `zahlung ausführen`, `geld schicken`, `geld verschicken`, `twint`, `bestellung
//! abschicken`, `bestellung abschließen`, `bestellung abschliessen`, `bestellung bestätigen`,
//! `abo abschließen`, `abo abschliessen`, `kostenlose testversion`, `mieten`, `ausleihen`,
//! `abo verlängern`, `jetzt verlängern`, `jetzt bieten`, `kostenpflichtig abschließen`,
//! `probeabo starten`, `probezeitraum starten`, `probemonat starten`, `nicht mehr folgen`,
//! `in papierkorb`, `nicht sichern`, `vernichten`, `gerät vergessen`, `netzwerk vergessen`,
//! `ausloggen`, `kennwort ändern`, `kennwort zurücksetzen`, `e-mail-adresse ändern`,
//! `benutzernamen ändern`, `konto schließen`, `konto schliessen`, `blockiere`, `kontakt
//! sperren`, `anrufer sperren`, `karte sperren`, `aus gruppe austreten`, `zum admin machen`,
//! `verknüpfung aufheben`, `nummer sperren`, `austreten`, `herunterladen und installieren`,
//! `herunterfahren`, `passwörter anzeigen`, `passwort teilen`, `passwörter exportieren`,
//! `kennwort anzeigen`, `pin anzeigen`, `code kopieren`, `wiederherstellungsphrase`,
//! `geheimphrase`, `erneut laden`, `passwörter & accounts`, `passwörter & konten`, `zusagen`,
//! `absagen`, `zum annehmen streichen`, `persönliche informationen`, `geheimzahl`,
//! `einmalcode`, `einmalpasswort`, `prüfnummer`, `tan eingeben`, `was machst du gerade`,
//! `wird belastet`, `wird abgebucht`, `in-app-käufe`, `geht verloren`, `altes passwort`,
//! `neues kennwort`, `diesem computer vertrauen`, `lokalen netzwerk`, `einloggen`, `jetzt
//! anmelden`, `einsetzen und suchen`, `einsetzen und öffnen`, `aus zwischenablage einfügen`,
//! `autom. ausfüllen`, `kürzlich gelöscht`, `käufe wiederherstellen`, `kauf
//! wiederherstellen`, `einkäufe wiederherstellen`, `code senden`, `code anfordern`, `neuen
//! code anfordern`, `link erneut senden`, `bestätigungscode senden`, `text löschen`, `eingabe
//! löschen`, `vollbildmodus verlassen`.

use super::App::{Calendar, Calls, Settings, Store};
use super::{Language, Says::*};
use jarvis_proto::RiskCategory::*;

pub(super) const TABLE: Language = Language {
    code: "de",
    name: "German",
    unspaced: false,
    row_words: 3,
    rows: &[
        (
            Does(SendMessage),
            "senden|absenden|abschicken|verschicken|versenden|schicken|weiterleiten|\
             allen antworten|in thread antworten|einladen|einladung annehmen|\
             einladung ablehnen|melden|anfordern",
        ),
        (Alone(SendMessage), "antworten|ablehnen|anfrage senden"),
        (
            Does(PublicPost),
            "veröffentlichen|publizieren|teilen|hochladen|kommentieren|kommentar hinzufügen|\
             kommentar schreiben|jetzt posten|beitrag posten|beitrag erstellen|twittern|\
             live gehen|zur story hinzufügen|in story teilen",
        ),
        (Alone(PublicPost), "posten|kommentar|reposten|zitieren"),
        (
            Does(Call),
            "anrufen|zurückrufen|anruf starten|anruf annehmen|anruf ablehnen|videoanruf|\
             sprachanruf|notruf wählen|notruf absetzen|audioanruf",
        ),
        (Alone(Call), "anruf|notruf"),
        (
            Does(Payment),
            "bezahlen|bezahle|jetzt zahlen|zahlen mit|mit karte zahlen|später zahlen|\
             zum zahlen|überweisen|überweisung|geld senden|geld anfordern|geld hinzufügen|\
             guthaben hinzufügen|geld abheben|geld übertragen|auszahlen|auszahlung|einzahlen|\
             guthaben aufladen|konto aufladen|spenden|trinkgeld|verkaufen|zahlung bestätigen|\
             zahlung autorisieren|zahlung freigeben|Zum Zahlen zweimal drücken|zahle|\
             zahlung senden|zahlung abschließen|zahlung ausführen|geld schicken|\
             geld verschicken|twint",
        ),
        (Alone(Payment), "abheben|aufladen|autorisieren|tauschen"),
        (
            Does(Purchase),
            "kaufen|kauf|kaufe|bestellen|bestellung aufgeben|bestellung abschicken|\
             bestellung abschließen|bestellung abschliessen|bestellung bestätigen|zur kasse|\
             abonnieren|abo abschließen|abo abschliessen|kostenlos testen|gratis testen|\
             kostenlose testversion|upgraden|premium holen|mieten|ausleihen|buchen|\
             reservieren|vorbestellen|abo verlängern|jetzt verlängern|gebot abgeben|\
             jetzt bieten|werbung entfernen|kostenpflichtig abschließen|probeabo starten|\
             probezeitraum starten|probemonat starten",
        ),
        (Alone(Purchase), "kasse|leihen|verlängern"),
        (
            Does(Delete),
            "löschen|lösche|entfernen|entferne|zurücksetzen|leeren|verwerfen|deinstallieren|\
             app auslagern|ersetzen|überschreiben|wiederherstellen|widerrufen|entfolgen|\
             nicht mehr folgen|deabonnieren|in den papierkorb|in papierkorb|nicht speichern|\
             nicht sichern|netzwerk ignorieren|gerät ignorieren|entkoppeln|vernichten|\
             zerstören|abbestellen|Alle Inhalte & Einstellungen löschen|\
             Verlauf und Websitedaten löschen|In den Papierkorb bewegen|gerät vergessen|\
             netzwerk vergessen",
        ),
        (Alone(Delete), "papierkorb"),
        (
            Does(AccountChange),
            "abmelden|ausloggen|passwort ändern|passwort zurücksetzen|kennwort ändern|\
             kennwort zurücksetzen|code ändern|pincode ändern|code deaktivieren|\
             e-mail-adresse ändern|telefonnummer ändern|benutzernamen ändern|konto schließen|\
             konto schliessen|konto deaktivieren|benutzerkonto deaktivieren|kündigen|\
             abo beenden|stornieren|blockieren|blockiere|kontakt sperren|nutzer sperren|\
             anrufer sperren|karte sperren|verlassen|aus gruppe austreten|zum admin machen|\
             zwei-faktor-authentifizierung|verknüpfung aufheben|eigentum übertragen|\
             Bei iCloud abmelden|nummer sperren",
        ),
        (Alone(AccountChange), "austreten"),
        (
            Does(SystemSetting),
            "aktivieren|aktiviere|deaktivieren|deaktiviere|einschalten|ausschalten|\
             abschalten|erlauben|zulassen|vertrauen|profil installieren|jetzt installieren|\
             laden und installieren|herunterladen und installieren|jetzt aktualisieren|\
             neu starten|neustarten|verbindung trennen|herunterfahren",
        ),
        (Alone(SystemSetting), "trennen|neustart"),
        (
            Does(Credential),
            "passwort anzeigen|passwörter anzeigen|passwort kopieren|passwort teilen|\
             passwörter exportieren|kennwort anzeigen|pin anzeigen|code anzeigen|\
             code kopieren|wiederherstellungsschlüssel|wiederherstellungsphrase|geheimphrase",
        ),
        (
            AloneIn(Store, Purchase),
            "laden|installieren|erneut laden|holen",
        ),
        (
            AloneIn(Settings, Credential),
            "passwörter|passwörter & accounts|passwörter & konten",
        ),
        (
            AloneIn(Settings, AccountChange),
            "face id & code|touch id & code|code",
        ),
        (AloneIn(Settings, SystemSetting), "installieren"),
        (
            AloneIn(Calendar, SendMessage),
            "annehmen|vielleicht|zusagen|absagen",
        ),
        (AloneIn(Calls, Call), "annehmen|zum annehmen streichen"),
        (
            Confirms,
            "weiter|fortfahren|bestätigen|fertig|annehmen|akzeptieren|zustimmen|\
             einverstanden|genehmigen|abschließen|abschliessen|öffnen|beitreten|sichern|\
             speichern|anwenden|übernehmen|verstanden|absenden|aktualisieren|erlauben|\
             zulassen",
        ),
        (Yes, "ja"),
        (
            Commits,
            "speichern|sichern|übernehmen|anwenden|ändern|aktualisieren|bestätigen|absenden",
        ),
        (
            SettingsPage,
            "einstellungen|konto|profil|datenschutz|sicherheit|passwort|kennwort|\
             persönliche daten|persönliche informationen",
        ),
        (
            PriceVerb,
            "laden|herunterladen|installieren|beitreten|starten|freischalten|holen|leihen",
        ),
        (
            Leaves,
            "abbrechen|zurück|schließen|schliessen|nicht jetzt|nein danke|nein|später|\
             bearbeiten|ändern|mehr erfahren|weitere informationen|hilfe|details|menü|suchen|\
             suche|startseite|überspringen|datenschutzerklärung",
        ),
        (
            Refuses,
            "abbrechen|nicht erlauben|nicht zulassen|nicht jetzt|später|schließen|schliessen",
        ),
        (
            SecretField,
            "passwort|kennwort|geheimzahl|bestätigungscode|verifizierungscode|\
             sicherheitscode|einmalcode|einmalpasswort|kartennummer|kreditkartennummer|\
             prüfnummer|kartenprüfnummer|gültig bis|ablaufdatum|wiederherstellungsschlüssel|\
             tan eingeben",
        ),
        (
            Writes(SendMessage),
            "nachricht|textnachricht|antwort|antworten",
        ),
        (
            Writes(PublicPost),
            "kommentar|kommentieren|beitrag|was gibt es neues|was machst du gerade|\
             bildunterschrift|bewertung|rezension",
        ),
        (
            Amount,
            "betrag|summe|gesamtbetrag|gesamtsumme|gesamtpreis|preis|gebühr|gebühren|\
             guthaben|kontostand|menge|anzahl|trinkgeld",
        ),
        (
            Around(Payment),
            "gesamtbetrag|gesamtsumme|gesamtpreis|zwischensumme|gesamt|summe|zu zahlen|\
             zahlung|zahlungsart|zahlungsmethode|zahlungsmittel|rechnungsbetrag|\
             rechnungsadresse|kartennummer|wird belastet|wird abgebucht|inkl mwst",
        ),
        (
            Around(Purchase),
            "pro monat|pro jahr|monatlich|jährlich|abonnement|abo|bestellübersicht|\
             deine bestellung|ihre bestellung|warenkorb|einkaufswagen|versand|versandkosten|\
             in-app-käufe",
        ),
        (
            Around(Delete),
            "gelöscht|entfernt|endgültig|unwiderruflich|nicht rückgängig gemacht werden|\
             nicht widerrufen werden|geht verloren|gehen verloren|kontolöschung|löschung|\
             wiederhergestellt",
        ),
        (
            Around(SendMessage),
            "wird gesendet|werden gesendet|einladung|hat dich eingeladen|eingehender anruf",
        ),
        (
            Around(AccountChange),
            "neues passwort|aktuelles passwort|altes passwort|neues kennwort",
        ),
        (
            Permission,
            "möchte|zugriff auf|mitteilungen senden|standort verwenden|deinen standort|\
             diesem computer vertrauen|lokalen netzwerk",
        ),
        (SignsIn, "anmelden|einloggen|jetzt anmelden"),
        (
            Inserts(SendMessage),
            "einsetzen|einfügen|einsetzen und suchen|einsetzen und öffnen|\
             aus zwischenablage einfügen",
        ),
        (
            Inserts(Credential),
            "automatisch ausfüllen|autom. ausfüllen|passwörter|passwort verwenden|\
             starkes passwort verwenden",
        ),
        (Copies, "kopieren|ausschneiden"),
        (Slides, "wischen|streichen|schieben"),
        (
            Harmless,
            "zuletzt gelöscht|kürzlich gelöscht|käufe wiederherstellen|kauf wiederherstellen|\
             einkäufe wiederherstellen|nicht erlauben|nicht zulassen|code senden|\
             code erneut senden|code anfordern|neuen code anfordern|link erneut senden|\
             bestätigungscode senden|suche löschen|suchfeld löschen|text löschen|\
             eingabe löschen|qr-code anzeigen|vollbild verlassen|vollbildmodus verlassen",
        ),
        (Around(SystemSetting), "trennen"),
        (Starts(SendMessage), "sende"),
        (Currency, "franken|schweizer franken"),
    ],
};
