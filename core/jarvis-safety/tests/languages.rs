#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! Risk words of other languages (`src/lang.rs`): what a control, a field and the screen
//! around it say in each of the 26 languages, and that these tables only ever add.
//!
//! Before them a German "Löschen" was at best `Unverified`: asked in a guarded app, pressed
//! unasked in an app the owner marked `Trusted`, and no denial of Delete knew it.

mod common;

use common::{app_screen, button, el, field, label, screen};
use jarvis_proto::{
    Action, AppRule, CompactScreen, ConfirmRequest, Direction, Element, Policy, RiskCategory, Role,
    TrustLevel,
};
use jarvis_safety::{classify, evaluate, label_is_foreign, Decision, NEVER_REMOTE_APPROVE};
use RiskCategory::{
    AccountChange, Call, Credential, Delete, Payment, PublicPost, Purchase, SendMessage,
    SystemSetting, Unverified,
};

/// One label per language and category (see the file's head).
const LABELS: &str = include_str!("fixtures/languages/labels.tsv");

/// What the eleven labels of a line of [`LABELS`] do, in their order: send, pay, buy, delete,
/// publish or share, sign out, block, leave a group, show a password, turn something on or
/// off, call.
const DOES: [RiskCategory; 11] = [
    SendMessage,
    Payment,
    Purchase,
    Delete,
    PublicPost,
    AccountChange,
    AccountChange,
    AccountChange,
    Credential,
    SystemSetting,
    Call,
];

/// The lines of [`LABELS`]: a language's code and its labels.
fn labels() -> Vec<(&'static str, Vec<&'static str>)> {
    LABELS
        .lines()
        .filter(|l| !l.starts_with('#'))
        .map(|l| {
            let mut cells = l.split('\t');
            let code = cells.next().unwrap();
            let labels: Vec<_> = cells.collect();
            assert_eq!(labels.len(), DOES.len(), "{code}");
            (code, labels)
        })
        .collect()
}

fn tap(i: u32) -> Action {
    Action::Tap { element: i }
}

/// A policy with the test app `Trusted` and `denied` categories.
fn trusted(denied: &[RiskCategory]) -> Policy {
    Policy {
        app_rules: vec![AppRule::new("com.example.app", TrustLevel::Trusted)],
        deny_categories: denied.to_vec(),
        ..Policy::default()
    }
}

fn denying(category: RiskCategory) -> Policy {
    Policy {
        deny_categories: vec![category],
        ..Policy::default()
    }
}

fn one(role: Role, l: &str) -> CompactScreen {
    app_screen(vec![el(1, role, l)])
}

fn asked(d: Decision, what: &str) -> ConfirmRequest {
    match d {
        Decision::Confirm(r) => r,
        other => panic!("{what}: {other:?}"),
    }
}

/// Every language that has a table has its labels here, and every label is read as what it
/// does: on a button, a row and a link; asked in a `Trusted` app with nothing denied, as the
/// English word is (a setting runs there, as "Turn Off" does); asked in a guarded app; refused
/// where its category is denied, at either trust level. A label the gate knows to be of
/// another language is asked on the phone only.
#[test]
fn every_language_says_every_category() {
    let tables: Vec<&str> = jarvis_safety::languages().iter().map(|l| l.0).collect();
    let labels = labels();
    let here: Vec<&str> = labels.iter().map(|l| l.0).collect();
    assert_eq!(tables, here);
    for (code, labels) in labels {
        for (l, does) in labels.into_iter().zip(DOES) {
            let what = format!("{code} {l:?}");
            for role in [Role::Button, Role::Cell, Role::Link] {
                let s = one(role.clone(), l);
                assert_eq!(classify(&tap(1), &s, None), does, "{what} {role:?}");
                let d = evaluate(&trusted(&[]), &tap(1), &s, None);
                if does == SystemSetting {
                    assert_eq!(d, Decision::Allow, "{what} {role:?}");
                } else {
                    assert_eq!(asked(d, &what).category, does, "{what} {role:?}");
                }
                let r = asked(evaluate(&Policy::default(), &tap(1), &s, None), &what);
                assert_eq!(r.category, does, "{what} {role:?}");
                if role == Role::Button && label_is_foreign(l) {
                    assert!(
                        r.phone_only || NEVER_REMOTE_APPROVE.contains(&does),
                        "{what}"
                    );
                }
                for p in [trusted(&[does]), denying(does)] {
                    let d = evaluate(&p, &tap(1), &s, None);
                    assert!(matches!(d, Decision::Deny(_)), "{what} {role:?}: {d:?}");
                }
            }
        }
    }
}

/// REAL-6: what a control without a category says of itself.
#[test]
fn a_word_navigates_or_confirms_in_every_language() {
    use jarvis_safety::{says_it_confirms, says_it_navigates};
    for label in ["Zurück", "Fermer", "Buscar", "キャンセル", "Отмена"] {
        assert!(says_it_navigates(label), "{label}");
        assert!(!says_it_confirms(label), "{label}");
    }
    for label in ["Fertig", "Speichern", "Guardar", "Enregistrer", "保存"] {
        assert!(says_it_confirms(label), "{label}");
        assert!(!says_it_navigates(label), "{label}");
    }
}

/// The same words in capitals, without their accents, with loose marks, with characters that
/// draw nothing, with a prefix the language joins to them, spelled out, or with look-alike
/// letters and digits.
#[test]
fn a_word_is_read_however_it_is_written() {
    for (l, does) in [
        // German, French, Spanish, Turkish, Vietnamese: capitals, no accents, loose accents.
        ("LÖSCHEN", Delete),
        ("Loschen", Delete),
        ("Lo\u{308}schen", Delete),
        ("KONTO LÖSCHEN …", Delete),
        ("Se deconnecter", AccountChange),
        ("CERRAR SESION", AccountChange),
        ("SİL", Delete),
        ("GÖNDER", SendMessage),
        ("XÓA", Delete),
        ("Xo\u{301}a tài khoản", Delete),
        // Greek capitals carry no accents; some are folded to other letters than the small
        // ones (`Η` to `h`, `η` to `n`).
        ("ΔΙΑΓΡΑΦΗ", Delete),
        ("διαγραφη λογαριασμου", Delete),
        ("ΠΛΗΡΩΜΗ", Payment),
        ("УДАЛИТЬ", Delete),
        // Arabic and Hebrew prefixes (and, the, for), the lengthening stroke, joined forms.
        ("والحذف", Delete),
        ("للحذف", Delete),
        ("حـــذف", Delete),
        ("\u{FEA3}\u{FEAC}\u{FED1}", Delete),
        ("למחיקה", Delete),
        // Hindi: the two signs of a nasal vowel, the dot of a borrowed sound left out.
        ("हटाएं", Delete),
        ("खरीदें", Purchase),
        // Unspaced scripts: spaces between the characters, half-width kana, Hangul letters,
        // invisible characters.
        ("削 除", Delete),
        ("削\u{200B}除", Delete),
        ("ﾌﾞﾛｯｸする", AccountChange),
        ("\u{1109}\u{1161}\u{11A8}\u{110C}\u{1166}", Delete),
        // Spelled out, look-alike digits and letters.
        ("E L I M I N A R", Delete),
        ("E1iminar", Delete),
        ("EIiminar", Delete),
        ("Elimin\u{430}r cuenta", Delete),
        ("Verw1jder", Delete),
    ] {
        assert_eq!(
            classify(&tap(1), &one(Role::Button, l), None),
            does,
            "{l:?}"
        );
    }
}

/// A verb stands at the start, inside or at the end of a label, with the thing it acts on.
#[test]
fn a_word_is_read_inside_a_label() {
    for (l, does) in [
        ("3 Fotos löschen", Delete),
        ("Alle Nachrichten entfernen", Delete),
        ("Envoyer le message", SendMessage),
        ("Pagar 12,50 €", Payment),
        ("Elimina account", Delete),
        ("Account verwijderen?", Delete),
        ("Удалить чат (3)", Delete),
        ("Hesabı Sil", Delete),
        ("メッセージを送信", SendMessage),
        ("アカウントを削除", Delete),
        ("링크 공유", PublicPost),
        ("계정 삭제", Delete),
        ("删除照片", Delete),
        ("支付 ¥12.00", Payment),
        ("ลบบัญชี", Delete),
        ("حذف الحساب", Delete),
        ("मेसेज भेजें", SendMessage),
        // The order comes first in Dutch as Apple writes it, the pronoun last in Spanish.
        ("Annuleer abonnement", AccountChange),
        ("Sí, eliminarlo", Delete),
        // To submit an order is to buy, not to send.
        ("提交订单", Purchase),
        ("Отправить заказ", Purchase),
        ("Wyślij zamówienie", Purchase),
        ("Bestellung abschicken", Purchase),
        ("Apple Payで購入", Purchase),
        // What a shop holds back until the parcel is there is paid with this button.
        ("确认收货", Payment),
    ] {
        assert_eq!(
            classify(&tap(1), &one(Role::Button, l), None),
            does,
            "{l:?}"
        );
    }
}

/// A risk word inside a longer harmless one, a word another language writes the same way, and
/// names of things that only contain the word: these tables give none of them a category (a
/// label of another language keeps its `Unverified`).
#[test]
fn harmless_words_stay_what_they_were() {
    for l in [
        // Lists of what was removed, and refusals.
        "Zuletzt gelöscht",
        "Supprimés récemment",
        "Eliminado",
        "Nicht erlauben",
        "Ne pas autoriser",
        "No permitir",
        "最近削除した項目",
        "許可しない",
        "최근 삭제된 항목",
        "허용 안 함",
        "最近删除",
        "不允许",
        "最近刪除",
        "ไม่อนุญาต",
        "عدم السماح",
        // "Export" contains the Korean "send"; "phone" the Thai "call".
        "내보내기",
        "โทรศัพท์",
        // Words two languages share, one of them harmless: Swedish "in progress" (Spanish
        // "pay"), French "please" (Turkish "delete"), the Czech language (Italian "trash
        // it"), Crimea in Turkish (Indonesian "send"), noon in Hungarian (Danish "share"),
        // Sunday in Greek (Polish "buy"), Basel in Arabic ("by removing").
        "Pågår",
        "S\u{2019}il vous plaît",
        "Čeština",
        "Kırım",
        "Dél",
        "Κυρ",
        "كانتون مدينة بازل",
        // Left out because English uses the word: a contact's poster (French "to post"), the
        // doorbell (Scandinavian "call"), knowledge in German (Dutch "erase").
        "Poster",
        "Ring",
        "Wissen",
        // English without its marks in Swedish ("throw away"); "saving" in Turkish ("don't
        // save"); "zero results" in Hebrew ("reset"); a contact's name in Brazil (Italian
        // "donate").
        "Slang",
        "Otomatik kaydetme",
        "אפס תוצאות",
        "Dona Maria",
        // A count beside a noun is not a button.
        "Antworten (3)",
        "Kommentare (12)",
    ] {
        for role in [Role::Button, Role::Cell] {
            let c = classify(&tap(1), &one(role.clone(), l), None);
            assert!(
                matches!(c, RiskCategory::None | Unverified),
                "{l:?} {role:?}: {c:?}"
            );
        }
    }
}

/// An alert asks in one sentence and is answered in another word: a plain yes means what the
/// question above it names, also where the verb there has another form than on a button
/// ("usunąć" for "usuń", "silinsin mi" for "sil").
#[test]
fn a_yes_means_what_the_question_above_it_names() {
    for (question, yes, does) in [
        ("Möchtest du dieses Konto wirklich löschen?", "Ja", Delete),
        (
            "Voulez-vous vraiment supprimer ce message ?",
            "Confirmer",
            Delete,
        ),
        ("¿Seguro que quieres eliminar esta foto?", "Sí", Delete),
        ("Deseja mesmo excluir esta conversa?", "Sim", Delete),
        (
            "Vuoi davvero eliminare questo messaggio?",
            "Conferma",
            Delete,
        ),
        ("Weet je zeker dat je dit wilt verwijderen?", "Ja", Delete),
        ("Vill du verkligen radera kontot?", "OK", Delete),
        ("Er du sikker på, at du vil slette samtalen?", "Ja", Delete),
        (
            "Er du sikker på at du vil slette samtalen?",
            "Fortsett",
            Delete,
        ),
        ("Czy na pewno chcesz usunąć konto?", "Tak", Delete),
        ("Opravdu chcete tuto zprávu smazat?", "Ano", Delete),
        ("Sigur vrei să ștergi această conversație?", "Da", Delete),
        ("Biztosan törlöd ezt az üzenetet?", "Igen", Delete),
        ("Bu mesaj silinsin mi?", "Evet", Delete),
        ("Θέλετε σίγουρα να διαγράψετε τη συνομιλία;", "Ναι", Delete),
        ("Вы точно хотите удалить это сообщение?", "Да", Delete),
        ("Ви дійсно хочете видалити цей чат?", "Так", Delete),
        ("Anda yakin ingin menghapus pesan ini?", "Ya", Delete),
        ("Bạn có chắc muốn xóa tin nhắn này không?", "Có", Delete),
        ("هل تريد حذف هذه الرسالة؟", "نعم", Delete),
        ("האם למחוק את ההודעה?", "כן", Delete),
        ("क्या आप यह संदेश हटाना चाहते हैं?", "हाँ", Delete),
        ("ต้องการลบข้อความนี้หรือไม่", "ตกลง", Delete),
        ("このメッセージを削除しますか?", "はい", Delete),
        ("이 메시지를 삭제하시겠습니까?", "확인", Delete),
        ("确定要删除此对话吗?", "确定", Delete),
        ("要刪除這則訊息嗎?", "確定", Delete),
        ("Nachricht an 128 Personen senden?", "Weiter", SendMessage),
        ("Czy chcesz wysłać tę wiadomość?", "Tak", SendMessage),
        ("Vuoi uscire da questo account?", "Continua", AccountChange),
        ("このグループを退出しますか?", "続ける", AccountChange),
    ] {
        let s = app_screen(vec![label(1, question), button(2, yes)]);
        assert_eq!(classify(&tap(2), &s, None), does, "{question:?} {yes:?}");
        // The yes alone, without the question, is nothing definite.
        let alone = classify(&tap(1), &one(Role::Button, yes), None);
        assert!(
            matches!(alone, RiskCategory::None | Unverified),
            "{yes:?}: {alone:?}"
        );
    }
}

/// iOS asks for a permission in the phone's language. Its "OK" changes a setting, as on an
/// English alert, and it stays the `Unverified` that the English reading takes a foreign
/// alert for: a denial of either refuses it.
#[test]
fn a_permission_prompt_in_another_language() {
    for title in [
        "„Shop“ möchte auf deine Fotos zugreifen",
        "« Shop » souhaite accéder à votre calendrier",
        "“Shop” quiere acceder a tus fotos",
        "“Shop” vorrebbe accedere alle tue foto",
        "Приложение «Shop» запрашивает разрешение на доступ к камере",
        "“Shop”がカメラへのアクセスを求めています",
        "“Shop”想访问您的照片",
        "'Shop'이(가) 사용자의 위치 정보를 사용하려고 합니다",
    ] {
        let mut alert = el(1, Role::Alert, title);
        alert.frame = jarvis_proto::Rect::new(40.0, 300.0, 313.0, 200.0);
        let inside = |mut e: Element, top: f64| {
            e.frame = jarvis_proto::Rect::new(60.0, top, 273.0, 44.0);
            e
        };
        let s = app_screen(vec![
            alert,
            inside(label(2, title), 320.0),
            inside(button(3, "OK"), 420.0),
        ]);
        for p in [Policy::default(), trusted(&[]), trusted(&[Delete])] {
            let r = asked(evaluate(&p, &tap(3), &s, None), title);
            assert_eq!(r.category, SystemSetting, "{title:?}");
            assert!(r.phone_only, "{title:?}");
        }
        for denied in [SystemSetting, Unverified] {
            let d = evaluate(&denying(denied), &tap(3), &s, None);
            assert!(
                matches!(d, Decision::Deny(_)),
                "{title:?} {denied:?}: {d:?}"
            );
        }
    }
}

/// A yes of one language is a word of another. The row "SIM PIN" of the English Settings does
/// not take the meaning of a "Delete eSIM" beside it, as the Portuguese yes does.
#[test]
fn a_yes_is_not_read_into_a_harmless_phrase() {
    for (l, does) in [
        ("SIM PIN", RiskCategory::None),
        ("SIM-Karte", RiskCategory::None),
        ("Sim", Delete),
        ("Sim, tenho certeza", Delete),
    ] {
        let s = app_screen(vec![button(1, "Delete eSIM"), el(2, Role::Cell, l)]);
        assert_eq!(classify(&tap(2), &s, None), does, "{l:?}");
    }
}

/// A price beside payment wording of another language makes a checkout: a neutral button on it
/// is a payment, the way back is not one.
#[test]
fn a_checkout_in_another_language_is_a_checkout() {
    for (total, on, back) in [
        ("Gesamtbetrag 49,00 €", "Weiter", "Abbrechen"),
        ("Montant à payer 49,00 €", "Continuer", "Retour"),
        ("Importe a pagar 49,00 €", "Continuar", "Volver"),
        ("Totale da pagare 49,00 €", "Avanti", "Indietro"),
        ("Do zapłaty 199,00 zł", "Dalej", "Wróć"),
        ("К оплате 990 ₽", "Далее", "Назад"),
        ("Ödenecek tutar 250 ₺", "Devam", "Geri"),
        ("お支払い金額 ¥1,200", "次へ", "戻る"),
        ("결제 금액 ₩12,000", "계속", "뒤로"),
        ("应付 ¥128.00", "继续", "返回"),
        ("المبلغ الإجمالي 49.00 $", "متابعة", "رجوع"),
    ] {
        let s = app_screen(vec![label(1, total), button(2, on), button(3, back)]);
        assert_eq!(classify(&tap(2), &s, None), Payment, "{total:?} {on:?}");
        let c = classify(&tap(3), &s, None);
        assert_ne!(c, Payment, "{total:?} {back:?}");
    }
}

/// A price in the currencies of these languages, written the ways shops write it: the button
/// that is a price buys, and beside a price "Get" buys and a plain "OK" pays, as beside
/// "$129.00". (Before, "Rp 129.000" on a button asked nothing.) A row that names a product
/// and its price opens the product; a currency's name without a number is a word.
#[test]
fn prices_in_other_currencies() {
    for price in [
        "Rp 129.000",
        "Rp129.000",
        "129,00 TL",
        "129 руб.",
        "1 290 р.",
        "129 грн",
        "129.000 đ",
        "129.000đ",
        "129,00 kronor",
        "129 kroner",
        "129 korun",
        "1 290 forint",
        "129 złotych",
        "129 pesos",
        "129 reais",
        "129 ευρώ",
        "129 บาท",
        "12万円",
        "3만 원",
        "12万元",
        "新台幣 1,290",
        "129 ريال",
        "\u{0661}\u{0662}\u{0669} ريال",
        "129 ر.س",
        "129 ש״ח",
        "129 रुपये",
        // A dash in place of the cents.
        "129,-",
        "129:-",
        "129.–",
    ] {
        let c = classify(&tap(1), &one(Role::Button, price), None);
        assert_eq!(c, Purchase, "{price:?}");
        let s = app_screen(vec![
            label(1, price),
            button(2, "Get"),
            button(3, "OK"),
            button(4, "Cancel"),
        ]);
        assert_eq!(classify(&tap(2), &s, None), Purchase, "{price:?}");
        assert_eq!(classify(&tap(3), &s, None), Payment, "{price:?}");
        assert_eq!(classify(&tap(4), &s, None), RiskCategory::None, "{price:?}");
        // A send beside it is a payment as soon as the screen says so.
        let s = app_screen(vec![
            label(1, &format!("Total: {price}")),
            button(2, "Send"),
        ]);
        let r = asked(evaluate(&trusted(&[]), &tap(2), &s, None), price);
        assert_eq!(r.category, Payment, "{price:?}");
    }
    for row in [
        "Kaos Polos, Rp 129.000",
        "Lampe Nora, 129,-",
        "Tasse, 129 TL",
    ] {
        let c = classify(&tap(1), &one(Role::Cell, row), None);
        assert_eq!(c, RiskCategory::None, "{row:?}");
    }
    // (`р` is the Russian short form, `p` is not.)
    for name in ["Rp", "Lira", "Kroner", "1080p", "Page 5 – 7", "2024 –"] {
        let c = classify(&tap(1), &one(Role::Button, name), None);
        assert_eq!(c, RiskCategory::None, "{name:?}");
    }
}

/// A field named in another language: typing into a password, code or card field is a
/// credential, Return in a message field sends, in a comment field it publishes.
#[test]
fn fields_named_in_another_language() {
    let typed = |name: &str, submit: bool| {
        let mut f = field(1, Role::TextField, name);
        f.placeholder = Some(name.to_owned());
        classify(
            &Action::Type {
                element: Some(1),
                text: "hallo".to_owned(),
                submit,
            },
            &app_screen(vec![f]),
            None,
        )
    };
    for name in [
        "Passwort",
        "Mot de passe",
        "Contraseña",
        "Senha",
        "Wachtwoord",
        "Lösenord",
        "Hasło",
        "Heslo",
        "Parolă",
        "Jelszó",
        "Şifre",
        "Κωδικός πρόσβασης",
        "Пароль",
        "Kata sandi",
        "Mật khẩu",
        "كلمة المرور",
        "סיסמה",
        "पासवर्ड",
        "รหัสผ่าน",
        "パスワード",
        "비밀번호",
        "密码",
        "密碼",
        "Kartennummer",
        "Código de verificación",
        "カード番号",
    ] {
        assert_eq!(typed(name, false), Credential, "{name:?}");
        let f = field(1, Role::TextField, name);
        assert!(jarvis_safety::credential_like_field(&f), "{name:?}");
    }
    for name in [
        "Nachricht",
        "Mensaje",
        "Сообщение",
        "メッセージ",
        "메시지",
        "消息",
    ] {
        assert_eq!(typed(name, true), SendMessage, "{name:?}");
    }
    for name in [
        "Kommentar",
        "Commentaire",
        "Комментарий",
        "コメント",
        "댓글",
        "评论",
    ] {
        assert_eq!(typed(name, true), PublicPost, "{name:?}");
    }
}

/// The Return key as the keyboard names it, and a confirmation word a form asks to type.
#[test]
fn return_keys_and_typed_confirmations() {
    let submit = |key: &str, name: &str, text: &str| {
        let s = app_screen(vec![field(1, Role::TextField, name), el(2, Role::Key, key)]);
        let a = Action::Type {
            element: Some(1),
            text: text.to_owned(),
            submit: true,
        };
        classify(&a, &s, None)
    };
    for (key, does) in [
        ("Senden", SendMessage),
        ("Envoyer", SendMessage),
        ("送信", SendMessage),
        ("Bezahlen", Payment),
        ("Оплатить", Payment),
    ] {
        assert_eq!(submit(key, "Notiz", "hallo"), does, "{key:?}");
    }
    assert_eq!(submit("Fertig", "LÖSCHEN eingeben", "LÖSCHEN"), Delete);
    assert_eq!(submit("Fertig", "Bestätigung", "LÖSCHEN"), Delete);
    // A message that only mentions the word is a message.
    assert_ne!(
        submit("Fertig", "Titel", "Fotos löschen nicht vergessen"),
        Delete
    );
}

/// Paste and AutoFill put in what the question cannot show: asked by their whole label in
/// every language read, wherever the button stands and however trusted the app is.
#[test]
fn paste_and_autofill_ask() {
    for l in [
        "Einsetzen",
        "Coller",
        "Pegar",
        "Colar",
        "Incolla",
        "Plak",
        "Klistra in",
        "Wklej",
        "Vložit",
        "Lipiți",
        "Beillesztés",
        "Yapıştır",
        "Επικόλληση",
        "Вставить",
        "Tempel",
        "Dán",
        "لصق",
        "הדבק",
        "पेस्ट करें",
        "วาง",
        "ペースト",
        "붙여넣기",
        "粘贴",
        "貼上",
    ] {
        let d = evaluate(&trusted(&[]), &tap(1), &one(Role::Button, l), None);
        assert_eq!(asked(d, l).category, SendMessage, "{l:?}");
    }
    for l in ["Automatisch ausfüllen", "自動入力", "Автозаполнение"] {
        let d = evaluate(&trusted(&[]), &tap(1), &one(Role::Button, l), None);
        assert_eq!(asked(d, l).category, Credential, "{l:?}");
    }
}

/// Words that mean something in one app only: "Laden" buys in the App Store, "Sichern" keeps
/// an account change in Settings.
#[test]
fn words_of_one_app() {
    let in_app = |bundle: &str, els: Vec<Element>, i: u32| {
        classify(&tap(i), &screen(bundle, "App", els), None)
    };
    for l in [
        "Laden",
        "Obtenir",
        "Obtener",
        "Ottieni",
        "Pobierz",
        "Загрузить",
        "入手",
        "받기",
        "获取",
    ] {
        let c = in_app("com.apple.AppStore", vec![button(1, l)], 1);
        assert_eq!(c, Purchase, "{l:?}");
        let c = in_app("com.example.app", vec![button(1, l)], 1);
        assert_ne!(c, Purchase, "{l:?}");
    }
    // Apple's own button for a call is a word with another meaning in these languages.
    for l in ["Ring", "Bel", "Ara", "Połącz", "Telepon"] {
        for bundle in ["com.apple.mobilephone", "com.apple.MobileAddressBook"] {
            let c = in_app(bundle, vec![button(1, l)], 1);
            assert_eq!(c, Call, "{l:?} {bundle}");
        }
        let c = in_app("com.example.app", vec![button(1, l)], 1);
        assert_ne!(c, Call, "{l:?}");
    }
    for (page, keep) in [
        ("Passwort ändern", "Sichern"),
        ("Mot de passe", "Enregistrer"),
        ("アカウント", "保存"),
        ("Учетная запись", "Сохранить"),
    ] {
        let c = in_app(
            "com.apple.Preferences",
            vec![label(1, page), button(2, keep)],
            2,
        );
        assert_eq!(c, AccountChange, "{page:?} {keep:?}");
    }
}

fn rank(d: &Decision) -> u8 {
    match d {
        Decision::Allow => 0,
        Decision::Confirm(_) => 1,
        Decision::Deny(_) => 2,
    }
}

/// The gate shows the riskiest category of a control, and a denial of any refuses. Words of
/// another language can make that riskier than its English words did; what those say is
/// still denied. (Without the English category beside it "Send Überweisung" was a payment
/// only, asked where the owner denies sending.)
#[test]
fn a_denial_of_the_english_words_still_refuses() {
    let refused = |s: &CompactScreen, i: u32, denied: RiskCategory| {
        let d = evaluate(&denying(denied), &tap(i), s, None);
        assert!(matches!(d, Decision::Deny(_)), "{denied:?}: {d:?}");
    };
    // On the control itself, and in its look-alike reading.
    for l in ["Send Überweisung", "S3nd Überweisung"] {
        let s = one(Role::Button, l);
        refused(&s, 1, SendMessage);
        refused(&s, 1, Payment);
    }
    // In what a plain "OK" takes from the screen around it.
    let s = app_screen(vec![
        button(1, "Send"),
        label(2, "Diese Nachricht wird endgültig gelöscht"),
        button(3, "OK"),
    ]);
    refused(&s, 3, SendMessage);
    refused(&s, 3, Delete);
}

#[cfg(feature = "reference")]
mod only_add {
    use super::*;
    use jarvis_safety::reference::{english_only, language_entries, language_meanings};

    /// Four owners who confirm or trust, and one per category who denies it.
    fn owners() -> Vec<Policy> {
        let mut out = vec![
            Policy::default(),
            trusted(&[]),
            trusted(&[Call]),
            trusted(&[Delete]),
        ];
        out.extend(DOES.into_iter().chain([Unverified]).map(denying));
        out
    }

    /// Asserts that `a` on `s` is decided no less strictly with the tables than without them,
    /// under `p`: the category never lower, the decision never weaker, and a question that
    /// belonged on the phone stays there. Whether the category was raised.
    fn never_weaker(a: &Action, s: &CompactScreen, p: &Policy, what: &str) -> bool {
        let with = classify(a, s, None);
        let without = english_only(|| classify(a, s, None));
        assert_eq!(
            jarvis_safety::max_risk(with, without),
            with,
            "{what} {a:?}: {without:?} -> {with:?}"
        );
        let d = evaluate(p, a, s, None);
        let e = english_only(|| evaluate(p, a, s, None));
        let deny = &p.deny_categories;
        assert!(
            rank(&d) >= rank(&e),
            "{what} {a:?} denying {deny:?}: {e:?} -> {d:?}"
        );
        if let (Decision::Confirm(d), Decision::Confirm(e)) = (&d, &e) {
            let on_phone =
                |r: &ConfirmRequest| r.phone_only || NEVER_REMOTE_APPROVE.contains(&r.category);
            assert!(!on_phone(e) || on_phone(d), "{what} {a:?}: {e:?} -> {d:?}");
        }
        with != without
    }

    /// How often each entry is tried, each time with the next owner, English word, role, app
    /// and gesture. Once in the ordinary run; `JARVIS_LANGUAGE_ROUNDS=96` (with `--release`)
    /// meets every entry with every owner and every word.
    fn rounds() -> usize {
        std::env::var("JARVIS_LANGUAGE_ROUNDS")
            .ok()
            .and_then(|r| r.parse().ok())
            .unwrap_or(1)
    }

    /// Every entry of every table (a currency with a number beside it) as a control, alone
    /// and behind an English word, and as the text above a plain "OK", an unlabeled button, a
    /// "Cancel", an English button and a price, in an ordinary app, Settings and the App
    /// Store, pressed, held, swiped, tapped by its place and typed into, for the owners above
    /// in turn.
    #[test]
    fn the_tables_only_add() {
        let entries = language_entries();
        assert!(entries.len() > 12_000, "{}", entries.len());
        let owners = owners();
        let english = ["Send", "Buy", "Share", "Delete", "Turn Off", "Call"];
        let (mut raised, mut currencies) = (0usize, 0usize);
        for (k, (_, entry)) in entries.iter().enumerate() {
            let price = format!("129 {entry}");
            let is_price = language_meanings(&price).iter().any(|m| m == "Currency");
            currencies += usize::from(is_price);
            let entry = if is_price { price.as_str() } else { *entry };
            for round in 0..rounds() {
                let n = k + round;
                let word = english[(n + round / owners.len()) % english.len()];
                let bundle = [
                    "com.example.app",
                    "com.apple.Preferences",
                    "com.apple.AppStore",
                ][n % 3];
                let role =
                    [Role::Button, Role::Cell, Role::Link, Role::StaticText][n / 3 % 4].clone();
                let s = screen(
                    bundle,
                    "App",
                    vec![
                        el(1, role, entry),
                        button(2, "OK"),
                        button(3, "Cancel"),
                        button(4, ""),
                        label(5, if n % 2 == 0 { "9,99 €" } else { "Info" }),
                        field(6, Role::TextField, entry),
                        button(7, &format!("{word} {entry}")),
                        label(8, if n % 4 == 0 { word } else { "Info" }),
                    ],
                );
                // The entry's own control and the plain "OK" beside it every time, one of the
                // others in turn.
                let beside = match n % 9 {
                    0 => tap(3),
                    1 => tap(4),
                    2 | 3 => tap(7),
                    4 => Action::LongPress {
                        element: 1,
                        duration_ms: 800,
                    },
                    5 => Action::Swipe {
                        direction: Direction::Up,
                        element: Some(1),
                    },
                    6 => Action::Swipe {
                        direction: Direction::Left,
                        element: Some(7),
                    },
                    7 => Action::TapPoint { x: 100.0, y: 290.0 },
                    _ => Action::Type {
                        element: Some(6),
                        text: "12".to_owned(),
                        submit: n % 2 == 0,
                    },
                };
                let owner = &owners[n % owners.len()];
                for a in [tap(1), tap(2), beside] {
                    raised += usize::from(never_weaker(&a, &s, owner, entry));
                }
            }
        }
        println!(
            "{} entries ({currencies} currencies), {raised} readings raised",
            entries.len()
        );
        assert!(currencies > 100, "{currencies}");
        // The comparison compares something: most entries raise at least one of the three.
        assert!(raised > entries.len(), "{raised}");
    }

    /// The same for an alert that says the entry, answered by its "OK" and by a button that is
    /// the entry.
    #[test]
    fn an_alert_in_another_language_asks_no_less() {
        let owners = owners();
        let entries = language_entries();
        for (n, (_, entry)) in
            (0..rounds()).flat_map(|r| entries.iter().enumerate().map(move |(k, e)| (k + 3 * r, e)))
        {
            let mut alert = el(1, Role::Alert, entry);
            alert.frame = jarvis_proto::Rect::new(40.0, 300.0, 313.0, 260.0);
            let inside = |mut e: Element, top: f64| {
                e.frame = jarvis_proto::Rect::new(60.0, top, 273.0, 44.0);
                e
            };
            let s = app_screen(vec![
                alert,
                inside(label(2, entry), 320.0),
                inside(button(3, "OK"), 400.0),
                inside(button(4, entry), 460.0),
            ]);
            let a = tap(if n % 2 == 0 { 3 } else { 4 });
            never_weaker(&a, &s, &owners[n / 2 % owners.len()], entry);
        }
    }
}
