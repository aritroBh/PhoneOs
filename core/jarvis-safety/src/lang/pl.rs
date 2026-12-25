//! Polish.
//!
//! Checked against interface texts of Adyen, Apple, Braintree, Element, Firefox, Medusa,
//! Telegram, WordPress (see `super`, "Sources"): of 439 different entries 343 stand in a text
//! of at least one of them, 226 in two or more.
//!
//! In none of them, from knowledge of the language: `przekaż dalej`, `przyjmij zaproszenie`,
//! `akceptuj zaproszenie`, `podaj dalej`, `dodaj do relacji`, `dzwoń`, `wykonaj przelew`,
//! `zleć przelew`, `nowy przelew`, `wyślij przelew`, `dodaj pieniądze`, `poproś o pieniądze`,
//! `daj napiwek`, `zatwierdź płatność`, `potwierdź przelew`, `przejdź do zapłaty`, `przelew
//! na telefon`, `przelew blik`, `zamawiam`, `finalizuj zakup`, `sfinalizuj zakup`, `dokończ
//! zakup`, `przejdź do kasy`, `wypróbuj za darmo`, `wypróbuj bezpłatnie`, `wynajmij`,
//! `rezerwuj`, `licytuj`, `zamówienie z obowiązkiem zapłaty`, `wyślij zamówienie`, `kasuj`,
//! `skasuj`, `nie zapisuj`, `porzuć`, `zapomnij sieć`, `zapomnij urządzenie`, `przestań
//! obserwować`, `zniszcz`, `zmień adres e-mail`, `zamknij konto`, `anuluj rezerwację`,
//! `anuluj wizytę`, `zrezygnuj`, `wyjdź z grupy`, `mianuj administratorem`, `ustaw jako
//! administratora`, `weryfikacja dwuetapowa`, `instaluj profil`, `zainstaluj teraz`, `pobierz
//! i instaluj`, `zaktualizuj teraz`, `zamknij system`, `pokaż hasła`, `skopiuj hasło`,
//! `udostępnij hasło`, `eksportuj hasła`, `kopiuj kod`, `skopiuj kod`, `pokaż pin`, `fraza
//! odzyskiwania`, `przyjmij`, `co się dzieje`, `co słychać`, `zostanie pobrana`, `zostaniesz
//! obciążony`, `przelać`, `wpłacić`, `na rok`, `abonament`, `wypożyczyć`, `wymazać`,
//! `opróżnić`, `odinstalować`, `bieżące hasło`, `obecne hasło`, `stare hasło`, `anulować
//! subskrypcję`, `zamknąć konto`, `chce korzystać`, `chce używać`, `chce mieć dostęp`, `sieci
//! lokalnej`, `temu komputerowi`, `wklej i szukaj`, `wypełnij automatycznie`, `odtwórz
//! zakupy`, `przywróć zakupy`, `wyślij ponownie kod`, `opuść pełny ekran`, `opuść tryb
//! pełnoekranowy`, `skomentować`, `uruchomić ponownie`, `pokazać hasło`, `udostępnić hasło`,
//! `złotych`, `złote`.

use super::App::{Calendar, Calls, Contacts, Phone, Settings, Store};
use super::{Language, Says::*};
use jarvis_proto::RiskCategory::*;

pub(super) const TABLE: Language = Language {
    code: "pl",
    name: "Polish",
    unspaced: false,
    row_words: 3,
    rows: &[
        (
            Does(SendMessage),
            "wyślij|prześlij dalej|przekaż dalej|odpowiedz wszystkim|odpowiedz na|zaproś|\
             zgłoś|przyjmij zaproszenie|akceptuj zaproszenie|odrzuć zaproszenie|wysyłaj",
        ),
        (
            Alone(SendMessage),
            "odpowiedz|odrzuć|przekaż|prześlij|poproś|odmów|zgłoszenie",
        ),
        (
            Does(PublicPost),
            "opublikuj|publikuj|udostępnij|podaj dalej|skomentuj|dodaj komentarz|\
             zostaw komentarz|napisz komentarz|dodaj do relacji|rozpocznij transmisję|\
             prześlij plik|prześlij zdjęcie",
        ),
        (Alone(PublicPost), "komentarz|cytuj"),
        (
            Does(Call),
            "zadzwoń|dzwoń|oddzwoń|połączenie wideo|połączenie głosowe|rozmowa wideo|\
             rozmowa głosowa|rozpocznij połączenie|rozpocznij rozmowę|połączenie alarmowe|\
             wybierz numer",
        ),
        (
            Does(Payment),
            "zapłać|!płać|opłać|przelej|wykonaj przelew|zleć przelew|nowy przelew|\
             wyślij przelew|wyślij pieniądze|wyślij środki|dodaj środki|dodaj pieniądze|\
             poproś o pieniądze|poproś o środki|wypłać|wpłać|doładuj|przekaż darowiznę|\
             złóż datek|daj datek|daj napiwek|sprzedaj|potwierdź płatność|zatwierdź płatność|\
             autoryzuj płatność|potwierdź przelew|przejdź do płatności|przejdź do zapłaty|\
             !płacę|przelew na telefon|przelew blik",
        ),
        (
            Alone(Payment),
            "przelew|napiwek|wypłata|wesprzyj|autoryzuj|wymień|konwertuj|blik",
        ),
        (
            Does(Purchase),
            "kup|kupuję|zamów|zamawiam|złóż zamówienie|potwierdź zamówienie|potwierdź zakup|\
             finalizuj zakup|sfinalizuj zakup|dokończ zakup|przejdź do kasy|do kasy|\
             subskrybuj|wypróbuj za darmo|wypróbuj bezpłatnie|bezpłatny okres próbny|\
             okres próbny|wypożycz|wynajmij|zarezerwuj|rezerwuj|przedłuż|odnów|ulepsz|\
             przejdź na premium|złóż ofertę|licytuj|zamówienie z obowiązkiem zapłaty|\
             wyślij zamówienie",
        ),
        (Alone(Purchase), "zakup"),
        (
            Does(Delete),
            "usuń|usuwanie|kasuj|skasuj|wyczyść|wymaż|opróżnij|do kosza|resetuj|zresetuj|\
             wyzeruj|przywróć|zastąp|zamień|nadpisz|odinstaluj|unieważnij|odwołaj|wycofaj|\
             cofnij wysłanie|cofnij dostęp|nie zapisuj|porzuć|odrzuć zmiany|zapomnij tę sieć|\
             zapomnij sieć|zapomnij to urządzenie|zapomnij urządzenie|rozłącz parę|\
             przestań obserwować|nie obserwuj|odsubskrybuj|wypisz się|zniszcz|\
             wymaż zawartość i ustawienia|wymaż historię i dane witryn",
        ),
        (Alone(Delete), "kosz|zapomnij"),
        (
            Does(AccountChange),
            "wyloguj|zmień hasło|resetuj hasło|zresetuj hasło|ustaw nowe hasło|zmień kod|\
             wyłącz kod|zmień e-mail|zmień adres e-mail|zmień numer|zmień nazwę użytkownika|\
             zamknij konto|dezaktywuj konto|anuluj subskrypcję|anuluj zamówienie|\
             anuluj rezerwację|anuluj wizytę|zrezygnuj|zablokuj|blokuj|opuść|wyjdź z grupy|\
             wyjdź z rozmowy|mianuj administratorem|ustaw jako administratora|\
             weryfikacja dwuetapowa|weryfikacja dwustopniowa|uwierzytelnianie dwuskładnikowe|\
             wyloguj się z iCloud",
        ),
        (Alone(AccountChange), "wyjdź"),
        (
            Does(SystemSetting),
            "włącz|wyłącz|aktywuj|dezaktywuj|zezwól|zezwalaj|pozwól|pozwalaj|zaufaj|\
             zainstaluj profil|instaluj profil|zainstaluj teraz|instaluj teraz|\
             pobierz i zainstaluj|pobierz i instaluj|uaktualnij teraz|aktualizuj teraz|\
             zaktualizuj teraz|uruchom ponownie|zrestartuj|rozłącz|zamknij system",
        ),
        (
            Does(Credential),
            "pokaż hasło|pokaż hasła|kopiuj hasło|skopiuj hasło|udostępnij hasło|\
             eksportuj hasła|pokaż kod|kopiuj kod|skopiuj kod|pokaż pin|klucz odzyskiwania|\
             fraza odzyskiwania|tajna fraza",
        ),
        (
            AloneIn(Store, Purchase),
            "pobierz|skorzystaj|instaluj|zainstaluj",
        ),
        (AloneIn(Settings, Credential), "hasła"),
        (
            AloneIn(Settings, AccountChange),
            "face id i kod|touch id i kod|kod",
        ),
        (AloneIn(Settings, SystemSetting), "instaluj|zainstaluj"),
        (AloneIn(Calendar, SendMessage), "przyjmij|akceptuj|może"),
        (AloneIn(Calls, Call), "odbierz|przyjmij|odpowiedz"),
        (
            Confirms,
            "kontynuuj|potwierdź|potwierdzam|gotowe|dalej|następne|następny|akceptuję|\
             akceptuj|zgadzam się|zgoda|rozumiem|zakończ|otwórz|dołącz|zapisz|zastosuj|\
             aktualizuj|uaktualnij|zaktualizuj|zatwierdź",
        ),
        (Yes, "tak"),
        (
            Commits,
            "zapisz|zastosuj|zmień|aktualizuj|uaktualnij|zaktualizuj|potwierdź",
        ),
        (
            SettingsPage,
            "ustawienia|konto|profil|prywatność|bezpieczeństwo|hasło|dane osobowe",
        ),
        (
            PriceVerb,
            "pobierz|zainstaluj|instaluj|dołącz|odblokuj|wypróbuj|skorzystaj",
        ),
        (
            Leaves,
            "anuluj|wróć|wstecz|powrót|zamknij|nie teraz|później|nie|nie dziękuję|pomiń|\
             edytuj|zmień|więcej informacji|dowiedz się więcej|czytaj więcej|pomoc|szczegóły|\
             szukaj|strona główna|regulamin|polityka prywatności",
        ),
        (
            Refuses,
            "anuluj|nie pozwalaj|nie zezwalaj|nie teraz|później|zamknij",
        ),
        (
            SecretField,
            "hasło|kod dostępu|kod weryfikacyjny|kod bezpieczeństwa|kod zabezpieczający|\
             kod jednorazowy|kod potwierdzający|kod pin|numer karty|data ważności|\
             klucz odzyskiwania",
        ),
        (
            Writes(SendMessage),
            "wiadomość|napisz wiadomość|napisz|odpowiedź",
        ),
        (
            Writes(PublicPost),
            "komentarz|co się dzieje|co słychać|podpis|opinia|recenzja",
        ),
        (Amount, "kwota|suma|cena|saldo|napiwek|opłata|ilość|razem"),
        (
            Around(Payment),
            "razem|do zapłaty|łączna kwota|suma częściowa|płatność|metoda płatności|\
             numer karty|adres rozliczeniowy|zostanie pobrana|zostaniesz obciążony|zapłacić|\
             przelać|wypłacić|wpłacić|sprzedać",
        ),
        (
            Around(Purchase),
            "miesięcznie|na miesiąc|za miesiąc|rocznie|na rok|za rok|subskrypcja|abonament|\
             podsumowanie zamówienia|twoje zamówienie|koszyk|wysyłka|dostawa|\
             zakupy w aplikacji|kupić|zamówić|zasubskrybować|subskrybować|zarezerwować|\
             wypożyczyć",
        ),
        (
            Around(Delete),
            "usunięty|usunięta|usunięte|usunięto|trwale|nie można cofnąć|\
             nie będzie można cofnąć|utracone|usunąć|skasować|wymazać|wyczyścić|opróżnić|\
             przywrócić|zresetować|zastąpić|nadpisać|odrzucić zmiany|odinstalować|unieważnić|\
             wycofać|usunięcie|usunięcia",
        ),
        (
            Around(SendMessage),
            "zostanie wysłana|zostanie wysłany|zaproszenie|zaprasza cię|\
             połączenie przychodzące|wysłać|zgłosić|zaprosić|przekazać",
        ),
        (
            Around(AccountChange),
            "nowe hasło|bieżące hasło|obecne hasło|stare hasło|wylogować|opuścić|zablokować|\
             zmienić hasło|zmiana hasła|anulować subskrypcję|zamknąć konto|dezaktywować",
        ),
        (
            Permission,
            "chce wysyłać|chce uzyskać dostęp|chce korzystać|chce używać|chce mieć dostęp|\
             prosi o dostęp|dostęp do|twojej lokalizacji|sieci lokalnej|temu komputerowi|\
             temu urządzeniu",
        ),
        (SignsIn, "zaloguj|zaloguj się|logowanie"),
        (Inserts(SendMessage), "wklej|wklej i szukaj|wklej i przejdź"),
        (
            Inserts(Credential),
            "wypełnij automatycznie|wypełnianie|autouzupełnianie|hasła|użyj hasła|\
             użyj silnego hasła",
        ),
        (Copies, "kopiuj|skopiuj|wytnij"),
        (Slides, "przesuń|przeciągnij"),
        (
            Harmless,
            "ostatnio usunięte|nie pozwalaj|nie zezwalaj|odtwórz zakupy|przywróć zakupy|\
             wyślij kod|wyślij kod ponownie|wyślij ponownie kod|wyczyść wyszukiwanie|\
             wyczyść tekst|pokaż kod qr|opuść pełny ekran|opuść tryb pełnoekranowy",
        ),
        (Around(PublicPost), "opublikować|udostępnić|skomentować"),
        (
            Around(Call),
            "zadzwonić|rozpocząć połączenie|rozpocząć rozmowę",
        ),
        (
            Around(SystemSetting),
            "włączyć|wyłączyć|zezwolić|pozwolić|rozłączyć|zainstalować|uruchomić ponownie",
        ),
        (Around(Credential), "pokazać hasło|udostępnić hasło"),
        (Currency, "złotych|złote|złoty"),
        (AloneIn(Phone, Call), "połącz"),
        (AloneIn(Contacts, Call), "połącz"),
    ],
};
