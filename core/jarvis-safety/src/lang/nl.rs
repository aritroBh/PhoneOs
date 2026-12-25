//! Dutch.
//!
//! Checked against interface texts of Adyen, Apple, Braintree, Element, Firefox, Medusa,
//! Telegram, WordPress (see `super`, "Sources"): of 521 different entries 369 stand in a text
//! of at least one of them, 235 in two or more.
//!
//! In none of them, from knowledge of the language: `uitnodiging accepteren`, `allen
//! beantwoorden`, `meld als`, `meld misbruik`, `meld bericht`, `vraag aan`, `plaats bericht`,
//! `reactie plaatsen`, `deel via`, `deel link`, `reactie schrijven`, `laat een reactie
//! achter`, `tweeten`, `live gaan`, `ga live`, `toevoegen aan verhaal`, `aan verhaal
//! toevoegen`, `deel locatie`, `deel contact`, `deel foto`, `deel video`, `deel album`, `deel
//! scherm`, `deel bestand`, `deel notitie`, `deel profiel`, `deel app`, `deel pagina`, `bel
//! nu`, `noodnummer bellen`, `start oproep`, `bel opnieuw`, `bel 112`, `geld overmaken`,
//! `overboeken`, `geld vragen`, `geld toevoegen`, `geld opnemen`, `geld storten`, `bevestig
//! betaling`, `maak over`, `tikkie`, `bevestig aankoop`, `bestel nu`, `bestelling
//! bevestigen`, `naar de kassa`, `naar kassa`, `gratis proberen`, `huren`, `nu boeken`, `boek
//! nu`, `reis boeken`, `hotel boeken`, `vlucht boeken`, `tafel boeken`, `bod plaatsen`,
//! `plaats bod`, `premium nemen`, `bestelling met betalingsverplichting`, `neem abonnement`,
//! `neem een abonnement`, `bestelling verzenden`, `bestelling versturen`, `verstuur
//! bestelling`, `kassa`, `wis gegevens`, `wis cache`, `wis chat`, `gesprek wissen`,
//! `deïnstalleren`, `ontvolgen`, `niet meer volgen`, `naar de prullenmand`, `prullenmand
//! legen`, `niet bewaren`, `vergeet netwerk`, `vergeet apparaat`, `vernietigen`,
//! `instellingen opnieuw in`, `netwerkinstellingen opnieuw in`, `iPhone opnieuw in`, `zet
//! terug`, `bewaar niet`, `gooi wijzigingen weg`, `iPhone wissen`, `gesprekken wissen`,
//! `recente wissen`, `fabrieksinstellingen herstellen`, `standaardinstellingen herstellen`,
//! `instellingen herstellen`, `reservekopie herstellen`, `backup herstellen`, `chats
//! herstellen`, `meld af`, `sluit account`, `account deactiveren`, `account opheffen`,
//! `reservering annuleren`, `boeking annuleren`, `tweefactorauthenticatie`, `annuleer
//! abonnement`, `annuleer bestelling`, `annuleer reservering`, `annuleer boeking`, `profiel
//! installeren`, `nu installeren`, `downloaden en installeren`, `nu bijwerken`, `sta één keer
//! toe`, `sta volledige toegang toe`, `sta bij gebruik van app toe`, `sta meldingen toe`,
//! `zet aan`, `wachtwoorden tonen`, `wachtwoord kopiëren`, `deel wachtwoord`, `wachtwoorden
//! exporteren`, `toon code`, `kopieer code`, `code kopiëren`, `toon pincode`, `herstelzin`,
//! `face id en toegangscode`, `touch id en toegangscode`, `mijn gegevens`, `wat gebeurt er`,
//! `waar denk je aan`, `recensie`, `wordt afgeschreven`, `uw bestelling`, `winkelmandje`,
//! `gaat verloren`, `wil wissen`, `oud wachtwoord`, `lokale netwerk`, `deze computer`, `meld
//! aan`, `plak en zoek`, `plak en ga`, `gebruik wachtwoord`, `gebruik sterk wachtwoord`,
//! `onlangs verwijderd`, `aankopen herstellen`, `herstel aankopen`, `code versturen`, `code
//! verzenden`, `stuur code`, `code opnieuw verzenden`, `stuur code opnieuw`, `wis
//! zoekopdracht`, `toon qr-code`, `verlaat volledig scherm`.

use super::App::{Calendar, Calls, Contacts, Phone, Settings, Store};
use super::{Language, Says::*};
use jarvis_proto::RiskCategory::*;

pub(super) const TABLE: Language = Language {
    code: "nl",
    name: "Dutch",
    unspaced: false,
    row_words: 3,
    rows: &[
        (
            Does(SendMessage),
            "versturen|verstuur|verzenden|verzend|sturen|stuur|indienen|reageren|\
             beantwoorden|doorsturen|uitnodigen|nodig uit|uitnodiging accepteren|\
             uitnodiging weigeren|rapporteren|rapporteer|melden|antwoord allen|\
             allen beantwoorden|meld als|meld spam|meld misbruik|meld bericht",
        ),
        (
            Alone(SendMessage),
            "antwoord|antwoorden|reageer|weiger|weigeren|afwijzen|verzoek|vraag aan|\
             beantwoord",
        ),
        (
            Does(PublicPost),
            "publiceren|publiceer|bericht plaatsen|plaats bericht|reactie plaatsen|\
             opnieuw plaatsen|delen|deel met|deel via|deel link|uploaden|reactie toevoegen|\
             opmerking toevoegen|reactie schrijven|laat een reactie achter|tweeten|live gaan|\
             ga live|toevoegen aan verhaal|aan verhaal toevoegen|deel mijn|deel locatie|\
             deel je|deel contact|deel foto|deel foto's|deel video|deel album|deel scherm|\
             deel bestand|deel notitie|deel profiel|deel app|deel pagina",
        ),
        (Alone(PublicPost), "deel|plaatsen|opmerking|reactie|citeren"),
        (
            Does(Call),
            "bellen|terugbellen|bel terug|bel nu|video-oproep|spraakoproep|videogesprek|\
             videobellen|noodnummer bellen|oproep starten|start oproep|bel opnieuw|bel 112",
        ),
        (Alone(Call), "oproep|noodoproep"),
        (
            Does(Payment),
            "betalen|betaal|geld overmaken|maak geld over|overboeken|overboeking|overmaken|\
             geld sturen|geld vragen|vraag om geld|betaalverzoek|geld toevoegen|\
             voeg geld toe|saldo toevoegen|opwaarderen|geld opnemen|geld storten|doneren|\
             doneer|fooi|verkopen|betaling bevestigen|bevestig betaling|betaling autoriseren|\
             druk tweemaal om te betalen|maak over|tikkie",
        ),
        (
            Alone(Payment),
            "overdragen|zet over|autoriseren|omzetten|verhandelen",
        ),
        (
            Does(Purchase),
            "kopen|koop|aankoop bevestigen|bevestig aankoop|bestellen|bestel nu|\
             bestel vooruit|bestelling plaatsen|plaats bestelling|bestelling bevestigen|\
             afrekenen|naar de kassa|naar kassa|abonneren|abonneer|probeer gratis|\
             gratis proberen|gratis proefperiode|upgraden|huren|huur|nu boeken|boek nu|\
             reis boeken|hotel boeken|vlucht boeken|tafel boeken|reserveren|reserveer|\
             abonnement verlengen|bod plaatsen|plaats bod|premium nemen|\
             bestelling met betalingsverplichting|abonnement nemen|neem abonnement|\
             neem een abonnement|bestelling verzenden|bestelling versturen|\
             verstuur bestelling",
        ),
        (
            Alone(Purchase),
            "kassa|bestel|aankoop|verlengen|verleng|boek",
        ),
        (
            Does(Delete),
            "verwijderen|verwijder|alles wissen|wis alles|wis alle|wis geschiedenis|\
             geschiedenis wissen|gegevens wissen|wis gegevens|cache wissen|wis cache|\
             chat wissen|wis chat|gesprek wissen|resetten|opnieuw instellen|herstel alle|\
             weggooien|gooi weg|deïnstalleren|overschrijven|vervangen|vervang|intrekken|\
             ontvolgen|ontvolg|niet meer volgen|naar prullenbak|naar prullenmand|\
             naar de prullenbak|naar de prullenmand|prullenbak legen|prullenmand legen|\
             leegmaken|verzenden ongedaan|niet bewaren|niet opslaan|vergeet dit netwerk|\
             vergeet netwerk|vergeet dit apparaat|vergeet apparaat|koppel los|ontkoppelen|\
             loskoppelen|vernietigen|stel opnieuw in|instellingen opnieuw in|\
             netwerkinstellingen opnieuw in|iPhone opnieuw in|terugzetten|zet terug|\
             bewaar niet|gooi wijzigingen weg|berichten wissen|automatisch wissen|\
             lijst wissen|zoekgeschiedenis wissen|websitegegevens wissen|inhoud wissen|\
             cookies wissen|iPhone wissen|gesprekken wissen|recente wissen|\
             fabrieksinstellingen herstellen|standaardinstellingen herstellen|\
             instellingen herstellen|reservekopie herstellen|backup herstellen|\
             chats herstellen|wis alle inhoud en instellingen|\
             wis geschiedenis en websitegegevens",
        ),
        (
            Alone(Delete),
            "prullenbak|prullenmand|wis|herstel|herstellen",
        ),
        (
            Does(AccountChange),
            "uitloggen|log uit|afmelden|meld af|wachtwoord wijzigen|wijzig wachtwoord|\
             wachtwoord resetten|reset wachtwoord|wachtwoord opnieuw instellen|\
             stel wachtwoord opnieuw in|toegangscode wijzigen|wijzig code|\
             wijzig toegangscode|zet code uit|toegangscode uitschakelen|\
             toegangscode uitzetten|e-mail wijzigen|e-mailadres wijzigen|nummer wijzigen|\
             gebruikersnaam wijzigen|account sluiten|sluit account|account deactiveren|\
             account opheffen|opzeggen|zeg abonnement op|abonnement annuleren|\
             abonnement stoppen|bestelling annuleren|reservering annuleren|boeking annuleren|\
             blokkeren|blokkeer|verlaten|verlaat|beheerder maken|tweestapsverificatie|\
             tweefactorauthenticatie|meld me af|log uit bij iCloud|annuleer abonnement|\
             annuleer bestelling|annuleer reservering|annuleer boeking",
        ),
        (
            Does(SystemSetting),
            "inschakelen|uitschakelen|schakel in|schakel uit|aanzetten|uitzetten|activeren|\
             deactiveren|toestaan|sta toe|sta altijd toe|vertrouw|vertrouwen|\
             installeer profiel|profiel installeren|installeer nu|nu installeren|\
             download en installeer|downloaden en installeren|update nu|werk nu bij|\
             nu bijwerken|herstart|herstarten|opnieuw opstarten|verbinding verbreken|\
             verbreek verbinding|activeer|deactiveer|toegang geven|geef toegang|\
             sta één sessie toe|sta één keer toe|sta plakken toe|sta volledige toegang toe|\
             sta bij gebruik van app toe|sta meldingen toe",
        ),
        (Alone(SystemSetting), "zet uit|zet aan|verbreek|verbreken"),
        (
            Does(Credential),
            "toon wachtwoord|wachtwoord tonen|wachtwoord weergeven|wachtwoorden tonen|\
             kopieer wachtwoord|wachtwoord kopiëren|deel wachtwoord|wachtwoorden exporteren|\
             toon code|kopieer code|code kopiëren|toon pincode|herstelsleutel|herstelzin|\
             geheime zin",
        ),
        (AloneIn(Store, Purchase), "installeer|ophalen"),
        (AloneIn(Settings, Credential), "wachtwoorden"),
        (
            AloneIn(Settings, AccountChange),
            "face id en toegangscode|touch id en toegangscode|toegangscode",
        ),
        (AloneIn(Settings, SystemSetting), "installeer"),
        (
            AloneIn(Calendar, SendMessage),
            "accepteer|accepteren|misschien",
        ),
        (AloneIn(Calls, Call), "neem op|accepteer|beantwoord"),
        (
            Confirms,
            "doorgaan|ga door|verdergaan|verder|bevestigen|bevestig|klaar|gereed|volgende|\
             akkoord|accepteren|accepteer|goedkeuren|begrepen|ik snap het|voltooien|voltooi|\
             afronden|openen|deelnemen|neem deel|lid worden|opslaan|bewaar|toepassen|pas toe|\
             bijwerken|werk bij|toestaan|sta toe|oké|ga verder",
        ),
        (Yes, "ja"),
        (
            Commits,
            "opslaan|bewaar|bewaren|toepassen|pas toe|wijzigen|wijzig|bijwerken|bevestigen",
        ),
        (
            SettingsPage,
            "instellingen|profiel|beveiliging|wachtwoord|voorkeuren|persoonlijke gegevens|\
             mijn gegevens|accountgegevens",
        ),
        (
            PriceVerb,
            "installeer|installeren|downloaden|deelnemen|starten|ontgrendelen",
        ),
        (
            Leaves,
            "annuleren|annuleer|terug|sluiten|sluit|niet nu|nu niet|nee|nee bedankt|negeren|\
             overslaan|bewerken|wijzig|wijzigen|meer informatie|lees meer|lees verder|hulp|\
             zoeken|zoek|startpagina|voorwaarden|privacybeleid",
        ),
        (
            Refuses,
            "annuleren|annuleer|sta niet toe|niet toestaan|niet nu|nu niet|sluiten|sluit",
        ),
        (
            SecretField,
            "wachtwoord|toegangscode|pincode|verificatiecode|beveiligingscode|\
             bevestigingscode|eenmalige code|kaartnummer|creditcardnummer|vervaldatum|\
             herstelsleutel|geheime zin",
        ),
        (
            Writes(SendMessage),
            "bericht|sms-bericht|antwoord|antwoorden",
        ),
        (
            Writes(PublicPost),
            "reactie|opmerking|wat gebeurt er|waar denk je aan|onderschrift|beoordeling|\
             recensie",
        ),
        (
            Amount,
            "bedrag|totaalbedrag|prijs|saldo|fooi|kosten|aantal|totaal",
        ),
        (
            Around(Payment),
            "totaalbedrag|totaal|subtotaal|te betalen|betaling|betaalmethode|\
             betalingsmethode|kaartnummer|factuuradres|wordt afgeschreven|\
             in rekening gebracht",
        ),
        (
            Around(Purchase),
            "per maand|per jaar|maandelijks|jaarlijks|abonnement|besteloverzicht|\
             je bestelling|uw bestelling|winkelwagen|winkelmandje|verzending|verzendkosten|\
             in-app-aankopen",
        ),
        (
            Around(Delete),
            "verwijderd|gewist|definitief|niet ongedaan worden gemaakt|\
             niet ongedaan gemaakt worden|gaat verloren|gaan verloren|wilt wissen|wil wissen|\
             machtigingen wissen",
        ),
        (
            Around(SendMessage),
            "wordt verstuurd|wordt verzonden|uitnodiging|heeft je uitgenodigd|\
             inkomende oproep",
        ),
        (
            Around(AccountChange),
            "nieuw wachtwoord|huidig wachtwoord|oud wachtwoord|eigendom",
        ),
        (
            Permission,
            "wil je|wil toegang|toegang tot|je locatie|uw locatie|lokale netwerk|\
             meldingen sturen|deze computer",
        ),
        (SignsIn, "inloggen|aanmelden|meld aan"),
        (Inserts(SendMessage), "plak|plakken|plak en zoek|plak en ga"),
        (
            Inserts(Credential),
            "vul automatisch in|automatisch invullen|wachtwoorden|gebruik wachtwoord|\
             gebruik sterk wachtwoord",
        ),
        (Copies, "kopieer|kopiëren|knip|knippen"),
        (Slides, "veeg|schuif"),
        (
            Harmless,
            "recent verwijderd|onlangs verwijderd|sta niet toe|niet toestaan|\
             aankopen herstellen|herstel aankopen|code versturen|code verzenden|stuur code|\
             code opnieuw versturen|code opnieuw verzenden|stuur code opnieuw|\
             wis zoekopdracht|toon qr-code|volledig scherm verlaten|verlaat volledig scherm|\
             te koop",
        ),
        (Around(SystemSetting), "verbreken"),
        (Currency, "gulden"),
        (AloneIn(Phone, Call), "bel"),
        (AloneIn(Contacts, Call), "bel"),
    ],
};
