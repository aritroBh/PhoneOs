//! Italian.
//!
//! Checked against interface texts of Adyen, Apple, Braintree, Element, Firefox, Medusa,
//! Telegram, WordPress (see `super`, "Sources"): of 452 different entries 353 stand in a text
//! of at least one of them, 231 in two or more.
//!
//! In none of them, from knowledge of the language: `accetta l'invito`, `rifiuta invito`,
//! `manda messaggio`, `carica video`, `twitta`, `aggiungi alla storia`, `avvia chiamata`,
//! `avvia la chiamata`, `effettua chiamata`, `componi numero`, `rispondi alla chiamata`,
//! `telefona`, `paga subito`, `effettua pagamento`, `conferma il pagamento`, `autorizza
//! pagamento`, `trasferisci denaro`, `richiedi denaro`, `aggiungi denaro`, `ricarica conto`,
//! `ricarica ora`, `ricarica telefonica`, `fai una donazione`, `dona ora`, `dona con`, `dona
//! a`, `satispay`, `versa`, `conferma l'acquisto`, `completa acquisto`, `completa
//! l'acquisto`, `ordina ora`, `effettua l'ordine`, `invia ordine`, `procedi all'acquisto`,
//! `vai al pagamento`, `procedi al pagamento`, `inizia la prova`, `preordina`, `smetti di
//! seguire`, `annulla l'invio`, `dissocia rete`, `pulisci cronologia`, `lascia canale`,
//! `lascia la conversazione`, `esci dalla chat`, `esci dal canale`, `esci dal server`, `esci
//! dall'account`, `cambia nome utente`, `chiudi account`, `chiudi l'account`, `disattiva
//! account`, `annulla l'abbonamento`, `disdici`, `annulla l'ordine`, `annulla prenotazione`,
//! `nomina amministratore`, `esci da tutti`, `vedi password`, `copia la password`, `condividi
//! password`, `esporta password`, `copia codice`, `copia il codice`, `mostra pin`, `frase di
//! recupero`, `codice monouso`, `carta di debito`, `a cosa stai pensando`, `verrà
//! addebitato`, `sarà addebitato`, `donare`, `abbonarsi`, `noleggiare`, `eliminarli`,
//! `eliminarle`, `cancellarlo`, `disinstallare`, `chiamata in arrivo`, `vecchia password`,
//! `disdire`, `desidera`, `rete locale`, `questo computer`, `effettua il login`, `incolla e
//! cerca`, `riempimento automatico`, `usa password sicura`, `eliminati di recente`,
//! `eliminate di recente`, `eliminato di recente`, `ripristina acquisti`, `ripristina gli
//! acquisti`, `invia codice`, `reinvia il codice`, `esci dallo schermo intero`, `cerca
//! parola`, `telefonare`.

use super::App::{Calendar, Calls, Settings, Store};
use super::{Language, Says::*};
use jarvis_proto::RiskCategory::*;

pub(super) const TABLE: Language = Language {
    code: "it",
    name: "Italian",
    unspaced: false,
    row_words: 4,
    rows: &[
        (
            Does(SendMessage),
            "invia|inviare|reinvia|rispondi|inoltra|invita|accetta invito|accetta l'invito|\
             rifiuta invito|rifiuta l'invito|segnala|manda messaggio",
        ),
        (Alone(SendMessage), "manda|spedisci|rifiuta|richiedi"),
        (
            Does(PublicPost),
            "pubblica|pubblicare|condividi|condividere|commenta|aggiungi commento|\
             aggiungi un commento|scrivi un commento|lascia un commento|ripubblica|\
             carica foto|carica video|carica file|carica un file|twitta|vai in diretta|\
             avvia diretta|aggiungi alla storia",
        ),
        (Alone(PublicPost), "commento|carica|cita"),
        (
            Does(Call),
            "chiama|chiamare|videochiama|videochiamata|chiamata vocale|avvia chiamata|\
             avvia la chiamata|effettua chiamata|componi numero|rispondi alla chiamata",
        ),
        (
            Alone(Call),
            "chiamata|chiamata di emergenza|richiama|telefona",
        ),
        (
            Does(Payment),
            "pagare|paga ora|paga con|paga in|paga subito|effettua pagamento|\
             conferma pagamento|conferma il pagamento|autorizza pagamento|\
             autorizza il pagamento|trasferisci denaro|invia denaro|richiedi denaro|\
             aggiungi denaro|aggiungi fondi|aggiungi credito|bonifico|preleva|prelevare|\
             deposita|ricarica conto|ricarica ora|ricarica telefonica|fai una donazione|\
             mancia|vendi|premi due volte per pagare|dona ora|dona con|dona a|satispay",
        ),
        (Alone(Payment), "paga|trasferisci|versa|ritira|dona"),
        (
            Does(Purchase),
            "acquista|acquistare|comprare|conferma acquisto|conferma l'acquisto|\
             completa acquisto|completa l'acquisto|ordina ora|effettua ordine|\
             effettua l'ordine|invia ordine|conferma ordine|conferma l'ordine|\
             procedi all'acquisto|procedi con l'ordine|alla cassa|vai al pagamento|\
             procedi al pagamento|concludi il pagamento|abbonati|prova gratis|prova gratuita|\
             inizia la prova|passa a premium|noleggia|prenota|preordina|rinnova|\
             fai un'offerta|sottoscrivi",
        ),
        (Alone(Purchase), "cassa|iscriviti|acquisto"),
        (
            Does(Delete),
            "elimina|eliminare|cancella|cancellare|rimuovi|rimuovere|svuota|ripristina|\
             inizializza|reimposta|scarta|disinstalla|sostituisci|sovrascrivi|revoca|\
             non seguire più|smetti di seguire|disiscriviti|annulla iscrizione|nel cestino|\
             annulla invio|annulla l'invio|non salvare|dissocia questa rete|dissocia rete|\
             dissocia questo dispositivo|annulla abbinamento|distruggi|azzera|pulisci tutto|\
             pulisci cronologia|cancella dati siti web e cronologia",
        ),
        (Alone(Delete), "cestino|cestina|pulisci"),
        (
            Does(AccountChange),
            "esci dal gruppo|lascia gruppo|lascia il gruppo|abbandona|lascia canale|\
             lascia il canale|lascia la conversazione|esci dalla chat|esci dal canale|\
             esci dal server|esci dall'account|disconnetti|cambia password|modifica password|\
             modifica la password|reimposta password|reimposta la password|cambia codice|\
             disattiva codice|disattiva il codice|cambia email|cambia numero|\
             cambia nome utente|chiudi account|chiudi l'account|disattiva account|\
             disattiva l'account|annulla abbonamento|annulla l'abbonamento|disdici|\
             annulla ordine|annulla l'ordine|annulla prenotazione|blocca|\
             rendi amministratore|nomina amministratore|autenticazione a due fattori|\
             verifica in due passaggi|scollega|disconnettiti|esci da iCloud|esci da tutti",
        ),
        (Alone(AccountChange), "esci|lascia"),
        (Starts(SystemSetting), "attiva"),
        (
            Does(SystemSetting),
            "disattiva|abilita|disabilita|consenti|autorizza|fidati|installa profilo|\
             installa ora|scarica e installa|aggiorna ora|riavvia|spegni|accendi",
        ),
        (
            Does(Credential),
            "mostra password|mostra la password|vedi password|copia password|\
             copia la password|condividi password|esporta password|mostra codice|\
             copia codice|copia il codice|mostra pin|chiave di recupero|frase di recupero|\
             frase segreta",
        ),
        (AloneIn(Store, Purchase), "ottieni|installa|scarica"),
        (
            AloneIn(Settings, AccountChange),
            "face id e codice|touch id e codice|codice",
        ),
        (AloneIn(Settings, SystemSetting), "installa"),
        (AloneIn(Calendar, SendMessage), "accetta|forse"),
        (
            AloneIn(Calls, Call),
            "accetta|rispondi|scorri per rispondere",
        ),
        (
            Confirms,
            "continua|conferma|accetta|accetto|fatto|avanti|successivo|d'accordo|va bene|\
             ho capito|capito|procedi|approva|completa|termina|apri|unisciti|salva|applica|\
             aggiorna|consenti|invia",
        ),
        (Yes, "!sì"),
        (Commits, "salva|applica|modifica|cambia|aggiorna|conferma"),
        (
            SettingsPage,
            "impostazioni|profilo|sicurezza|preferenze|informazioni personali|dati personali",
        ),
        (
            PriceVerb,
            "ottieni|scarica|installa|unisciti|inizia|sblocca|avvia",
        ),
        (
            Leaves,
            "annulla|indietro|chiudi|non ora|non adesso|no|no grazie|più tardi|ignora|salta|\
             modifica|cambia|scopri di più|maggiori informazioni|altre informazioni|aiuto|\
             dettagli|cerca|ricerca|pagina iniziale|termini|informativa sulla privacy",
        ),
        (
            Refuses,
            "annulla|non consentire|non ora|non adesso|più tardi|chiudi",
        ),
        (
            SecretField,
            "codice di verifica|codice di sicurezza|codice di accesso|codice di conferma|\
             codice monouso|numero carta|numero di carta|numero della carta|carta di credito|\
             carta di debito|data di scadenza|chiave di recupero|frase segreta",
        ),
        (Writes(SendMessage), "messaggio|risposta|rispondi"),
        (
            Writes(PublicPost),
            "commento|a cosa stai pensando|che c'è di nuovo|didascalia|recensione",
        ),
        (
            Amount,
            "importo|somma|prezzo|saldo|mancia|commissione|commissioni|costo|quantità|totale",
        ),
        (
            Around(Payment),
            "importo totale|totale|subtotale|da pagare|pagamento|metodo di pagamento|\
             numero carta|indirizzo di fatturazione|fatturazione|verrà addebitato|\
             sarà addebitato|trasferire|vendere|donare",
        ),
        (
            Around(Purchase),
            "al mese|all'anno|mensile|annuale|abbonamento|riepilogo ordine|il tuo ordine|\
             carrello|spedizione|spese di spedizione|acquisti in-app|abbonarti|abbonarsi|\
             ordinare|prenotare|noleggiare",
        ),
        (
            Around(Delete),
            "eliminato|eliminata|eliminati|eliminate|cancellato|cancellata|cancellati|\
             cancellate|verrà eliminato|verranno eliminati|definitivamente|permanentemente|\
             irreversibile|non può essere annullata|non può essere annullato|andranno persi|\
             andranno perse|eliminarlo|eliminarla|eliminarli|eliminarle|eliminazione|\
             cancellarlo|rimuoverlo|rimuoverla|svuotare|ripristinare|reimpostare|azzerare|\
             sostituire|sovrascrivere|scartare|distruggere|revocare|disinstallare",
        ),
        (
            Around(SendMessage),
            "verrà inviato|verranno inviati|invito|ti ha invitato|chiamata in arrivo|\
             inviarlo|segnalare|invitare|invitarli|inoltrare",
        ),
        (
            Around(AccountChange),
            "nuova password|password attuale|vecchia password|disconnettere|disconnettersi|\
             disconnetterti|uscire|abbandonare|bloccare|disdire|cambiare la password",
        ),
        (
            Permission,
            "vorrebbe|desidera|vuole|accedere a|accedere alla|la tua posizione|rete locale|\
             inviarti notifiche|questo computer",
        ),
        (SignsIn, "accedi|effettua il login|entra"),
        (
            Inserts(SendMessage),
            "incolla|incolla e cerca|incolla e vai",
        ),
        (
            Inserts(Credential),
            "inserimento automatico|riempimento automatico|compila automaticamente|\
             usa password|usa password sicura",
        ),
        (Copies, "copia|taglia"),
        (Slides, "scorri|scorrere|trascina"),
        (
            Harmless,
            "eliminati di recente|eliminate di recente|eliminato di recente|non consentire|\
             ripristina acquisti|ripristina gli acquisti|invia codice|invia il codice|\
             reinvia codice|reinvia il codice|richiedi codice|cancella ricerca|\
             cancella testo|mostra codice qr|esci da schermo intero|\
             esci dallo schermo intero|parola chiave|parole chiave|una parola|cerca parola",
        ),
        (
            Around(SystemSetting),
            "consentire|attivare|disattivare|autorizzare|riavviare",
        ),
        (Around(PublicPost), "commentare"),
        (Around(Call), "telefonare"),
        (Starts(Purchase), "compra"),
        (Currency, "franchi|dollari"),
    ],
};
