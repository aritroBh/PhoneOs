//! What the owner's words are about, where no more than a word shows it: whether an answer is a
//! question itself, whether a switch is wanted both ways.
//!
//! The words are those of English and of the languages `jarvis_safety` has tables for. They only
//! decide what a model is offered or told once; no question to the owner hangs on them. In
//! another language, and for a word that is missing here, the model is told once too often.

/// Question marks of all scripts, and those that stand for one with an exclamation mark. The
/// Greek one is typed as a semicolon ([`is_marked`]).
const MARKS: &[char] = &[
    '?', '¿', '\u{37E}', '՞', '؟', '፧', '᥅', '‽', '⁇', '⁈', '⁉', '⸮', '⳺', '⳻', '❓', '❔', '꘏',
    '？', '﹖', '︖', '𑅃',
];

/// Words that begin a question, by language: those of `jarvis_safety`'s tables and English.
const OPENING: &[&str] = &[
    // English, German, Dutch
    "what which who whom whose when where why how",
    "was welche welcher welches welchen welchem wer wen wem wessen wann wo wohin woher warum \
     wieso weshalb wie",
    "welke welk wie wat wanneer waar waarom hoe hoeveel",
    // French, Spanish, Italian, Portuguese, Romanian
    "quel quelle quels quelles qui que quoi quand où pourquoi comment combien lequel laquelle",
    "qué quién quiénes cuál cuáles cuándo dónde adónde cómo cuánto cuánta cuántos cuántas",
    "quale quali chi che cosa quando dove perché come quanto quanta quanti quante",
    "qual quais quem quê quando onde como quanto quanta quantos quantas",
    "care ce cine cui când unde cum cât câtă câți câte",
    // Swedish, Danish, Norwegian
    "vilken vilket vilka vem vad när var varför hur",
    "hvilken hvilket hvilke hvem hvad hva hvornår hvor hvorfor hvordan",
    // Polish, Czech, Hungarian, Turkish
    "jaki jaka jakie jaką który która które którą kto kogo komu co kiedy gdzie dokąd dlaczego \
     czemu jak ile czy",
    "jaký jaká jaké jakou který která které kterou kdo koho komu co kdy kde kam proč jak kolik",
    "melyik milyen ki kit kinek mi mikor hol hova hová miért hogyan hány mennyi",
    "hangi hangisi hangileri kim kime kimi ne nerede nereye neden niçin nasıl kaç",
    // Indonesian, Vietnamese
    "apa apakah siapa kapan mana mengapa kenapa bagaimana berapa",
    "gì nào ai đâu sao mấy khi bao",
    // Russian, Ukrainian, Greek
    "что какой какая какое какие какую кто кого кому чей чья когда где куда откуда почему зачем \
     как сколько",
    "що який яка яке які яку хто кого кому чий коли де куди звідки чому навіщо як скільки чи",
    "τι ποιος ποια ποιο ποιον ποιοι ποιες πότε πού γιατί πώς πόσο πόσα πόσες",
    // Arabic, Hebrew, Hindi
    "ما ماذا من متى أين لماذا كيف كم أي أية هل",
    "מה מי איפה היכן מתי למה מדוע איך כיצד כמה האם איזה איזו אילו",
    "क्या कौन कौनसा कौनसी किस किसे किसका कब कहाँ कहां क्यों कैसे कितना कितने कितनी",
];

/// What a question ends with in Japanese, Chinese, Korean and Thai, where nothing is parted
/// from it by a space.
const CLOSING: &[&str] = &[
    "か",
    "吗",
    "嗎",
    "呢",
    "까",
    "까요",
    "나요",
    "ไหม",
    "มั้ย",
    "หรือไม่",
    "หรือเปล่า",
    "หรือยัง",
];

/// Words that a task has in it which wants a switch to go both ways or a setting anew ("off and
/// on again", "restart").
const AGAIN: &[&str] = &[
    "again back restart reboot reset reconnect toggle cycle blink flash",
    "wieder erneut nochmal nochmals zurück neu neustarten umschalten blinken",
    "opnieuw weer terug herstart herstarten",
    "nouveau encore rallume rallumer réactive réactiver redémarre redémarrer relance",
    "vuelve volver nuevo reinicia reiniciar reactiva reactivar",
    "nuovo ancora riaccendi riaccendere riattiva riavvia riavviare",
    "novo novamente religa religar reinicia reiniciar",
    "nou iar iarăși repornește",
    "igen tillbaka omstart tilbage genstart igjen tilbake",
    "ponownie znowu znów znovu zase opět zrestartuj restartuj",
    "újra megint vissza tekrar yeniden geri",
    "lagi kembali ulang lại",
    "снова опять обратно заново перезапусти перезагрузи",
    "знову знов назад перезапусти перезавантаж",
    "ξανά πάλι πίσω",
    "مجددا مجدداً أخرى أعد إعادة",
    "שוב מחדש חזרה",
    "फिर दोबारा दुबारा वापस पुनः",
];
/// The same where words are not parted by spaces, or have endings.
const AGAIN_INSIDE: &[&str] = &[
    "もう一度",
    "また",
    "再",
    "戻",
    "重新",
    "重启",
    "重啟",
    "다시",
    "재시작",
    "อีกครั้ง",
    "ใหม่",
    "กลับ",
];

/// What Mail and Messages call the field for who gets it, by language, without the colon.
/// (English, and what a payment calls it: `jarvis_safety::strong_recipient_field_name`.)
const RECIPIENT: &[&str] = &[
    "an",
    "aan",
    "à",
    "para",
    "a",
    "către",
    "till",
    "til",
    "do",
    "komu",
    "címzett",
    "kime",
    "kepada",
    "đến",
    "кому",
    "προς",
    "إلى",
    "אל",
    "प्रति",
    "宛先",
    "收件人",
    "받는 사람",
    "ถึง",
];
/// What an empty field says that has to be filled in, by language.
const REQUIRED: &[&str] = &[
    "required",
    "erforderlich",
    "pflichtfeld",
    "verplicht",
    "obligatoire",
    "requis",
    "obligatorio",
    "requerido",
    "obbligatorio",
    "richiesto",
    "obrigatório",
    "necessário",
    "obligatoriu",
    "necesar",
    "obligatoriskt",
    "krävs",
    "påkrævet",
    "påkrevd",
    "obowiązkowe",
    "wymagane",
    "povinné",
    "vyžadováno",
    "kötelező",
    "zorunlu",
    "gerekli",
    "wajib",
    "bắt buộc",
    "обязательно",
    "обов'язково",
    "обов’язково",
    "απαιτείται",
    "υποχρεωτικό",
    "مطلوب",
    "חובה",
    "נדרש",
    "आवश्यक",
    "必須",
    "必填",
    "필수",
    "จำเป็น",
];

/// A field called `name` is for who gets the message, in another language than English.
pub(crate) fn names_a_recipient(name: &str) -> bool {
    let name = name.trim_matches(|c: char| c.is_whitespace() || matches!(c, ':' | '：'));
    RECIPIENT.contains(&name.to_lowercase().as_str())
}

/// The label or the placeholder of a field says that it has to be filled in.
pub(crate) fn says_required(text: &str) -> bool {
    let text = text.trim().to_lowercase();
    text.ends_with('*') || REQUIRED.iter().any(|w| text.contains(w))
}

/// What a task says that wants a text written and not sent, by language: beginnings of words, as
/// they stand in it.
const NOT_TO_BE_SENT: &[&str] = &[
    "draft",
    "don't send",
    "don’t send",
    "not send",
    "without sending",
    "entwurf",
    "entwürfe",
    "nicht senden",
    "nicht absenden",
    "nicht abschicken",
    "nicht schicken",
    "nicht verschicken",
    "ohne zu senden",
    "ohne es zu senden",
    "concept",
    "niet verzend",
    "niet verstur",
    "zonder te verzenden",
    "brouillon",
    "envoie pas",
    "envoyez pas",
    "sans envoyer",
    "sans l'envoyer",
    "borrador",
    "no lo env",
    "no la env",
    "no env",
    "sin enviar",
    "bozza",
    "non inviar",
    "senza inviar",
    "rascunho",
    "não envi",
    "sem enviar",
    "ciorn",
    "nu trimit",
    "fără să trimi",
    "utkast",
    "skicka inte",
    "inte skicka",
    "utan att skicka",
    "udkast",
    "kladde",
    "send ikke",
    "ikke send",
    "uden at sende",
    "uten å sende",
    "szkic",
    "nie wysyłaj",
    "bez wysyłania",
    "koncept",
    "neposíl",
    "neodesíl",
    "piszkozat",
    "ne küld",
    "taslak",
    "gönderme",
    "konsep",
    "jangan kirim",
    "jangan dikirim",
    "nháp",
    "đừng gửi",
    "чернов",
    "не отправл",
    "чернетк",
    "не надсил",
    "не відправл",
    "πρόχειρ",
    "μην το στείλ",
    "χωρίς να το στείλ",
    "مسودة",
    "لا ترسل",
    "טיוט",
    "אל תשלח",
    "בלי לשלוח",
    "मसौद",
    "ड्राफ",
    "मत भेज",
    "入力",
    "記入",
    "输入",
    "填写",
    "填入",
    "輸入",
    "填寫",
    "입력",
    "กรอก",
    "ป้อน",
    "下書き",
    "送信しない",
    "送らない",
    "草稿",
    "不要发",
    "别发",
    "不要發",
    "別發",
    "초안",
    "보내지 마",
    "ร่าง",
    "อย่าส่ง",
    "ไม่ต้องส่ง",
];

/// Words for entering a text somewhere, by language. (Not "write": one writes to somebody.)
const TYPING: &[&str] = &[
    "enter type fill paste insert",
    "eingeben eintragen eintippen ausfüllen einfügen tippe trage fülle typ typen invullen invoeren \
     vul voer",
    "saisis saisir saisissez tape taper tapez remplis remplir remplissez insère insérer",
    "introduce introducir ingresa ingresar rellena rellenar teclea inserisci inserire digita \
     compila compilare digite digitar preencha preenche preencher insira inserir introdu tastează \
     completează",
    "fyll ange indtast udfyld tast wpisz wprowadź wypełnij zadej zadejte vyplň vyplňte töltsd",
    "gir girin doldur doldurun masukkan ketik isi isikan nhập điền gõ",
    "введи введите заполни заполните впиши впишите введіть заповни заповніть",
    "πληκτρολόγησε συμπλήρωσε εισήγαγε أدخل املأ הזן הקלד מלא टाइप भरें भरो दर्ज",
];

/// The owner's answer to a question is a question itself ("Which ones are there?").
pub(crate) fn asks_back(answer: &str) -> bool {
    let first = words(answer).next();
    is_marked(answer) || first.is_some_and(|w| listed(OPENING, &w)) || closes(answer)
}

/// The owner's words want a text written and no more: a draft, or something entered in a form.
pub(crate) fn wants_it_only_typed(text: &str) -> bool {
    let small = text.to_lowercase();
    NOT_TO_BE_SENT.iter().any(|w| small.contains(w)) || words(text).any(|w| listed(TYPING, &w))
}

/// The owner's words want something undone or done anew: "off and on again".
pub(crate) fn wants_again(text: &str) -> bool {
    words(text).any(|w| listed(AGAIN, &w)) || AGAIN_INSIDE.iter().any(|w| text.contains(w))
}

/// Whether `word` is one of the words of a table with a line for each language.
fn listed(table: &[&str], word: &str) -> bool {
    let mut all = table.iter().flat_map(|line| line.split_whitespace());
    all.any(|w| w == word)
}

/// Whether a question mark of any script stands in `text`.
fn is_marked(text: &str) -> bool {
    let greek = |c: char| matches!(c, '\u{370}'..='\u{3FF}' | '\u{1F00}'..='\u{1FFF}');
    text.contains(MARKS) || (text.contains(greek) && text.contains(';'))
}

fn closes(text: &str) -> bool {
    let end = text.trim_end_matches(|c: char| !c.is_alphanumeric() && !is_thai_mark(c));
    CLOSING.iter().any(|c| end.ends_with(c))
}

/// A Thai vowel or tone sign: not alphanumeric by itself, but the end of a word.
fn is_thai_mark(c: char) -> bool {
    matches!(c, '\u{E31}' | '\u{E34}'..='\u{E3A}' | '\u{E47}'..='\u{E4E}')
}

/// The words of `text` in small letters. Vowel signs belong to their word.
fn words(text: &str) -> impl Iterator<Item = String> + '_ {
    let sign = |c: char| matches!(c, '\u{300}'..='\u{36F}' | '\u{900}'..='\u{97F}');
    text.split(move |c: char| !c.is_alphanumeric() && !sign(c))
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_question_back_is_told_from_an_answer() {
        for question in [
            "Which ones are there?",
            "which ones are there",
            "The blue one?",
            "Welche gibt es",
            "Quelles sont les options",
            "¿Cuáles hay",
            "Vad finns det",
            "Które są",
            "Hangileri var",
            "Какие есть",
            "Ποιοι υπάρχουν;",
            "ما الخيارات",
            "أيهما؟",
            "איזה יש",
            "कौन से हैं",
            "どれがありますか",
            "どれがありますか？",
            "有哪些呢",
            "有哪些？",
            "어떤 게 있나요",
            "มีอันไหนไหม",
        ] {
            assert!(asks_back(question), "{question}");
        }
        for answer in [
            "I can't say more than what I asked for. Decide yourself.",
            "The one who called yesterday",
            "Sam Ortega",
            "",
            "Die, die gestern anrief",
            "No sé, el de ayer",
            "Milk; eggs; bread",
            "تلك التي في الأعلى",
            "昨日の人です",
            "昨天打电话的那个",
            "어제 전화한 사람",
            "คนที่โทรมาเมื่อวาน",
        ] {
            assert!(!asks_back(answer), "{answer}");
        }
    }

    #[test]
    fn a_switch_that_is_wanted_both_ways_is_known() {
        for both in [
            "Turn Wi-Fi off and on again",
            "restart bluetooth",
            "Schalte das WLAN aus und wieder ein",
            "Zet wifi uit en weer aan",
            "Coupe le Wi-Fi puis rallume-le",
            "Vuelve a encender el wifi",
            "Spegni e riaccendi il Wi-Fi",
            "Desliga o Wi-Fi e liga novamente",
            "Stäng av wifi och slå på det igen",
            "Wyłącz i włącz ponownie Wi-Fi",
            "Wi-Fi'yi kapatıp tekrar aç",
            "Выключи и снова включи Wi-Fi",
            "أوقف الواي فاي ثم شغله مجددا",
            "כבה והדלק שוב את ה-Wi-Fi",
            "Wi-Fiをオフにしてもう一度オンにして",
            "关闭Wi-Fi再打开",
            "와이파이를 껐다가 다시 켜 줘",
            "ปิดแล้วเปิด Wi-Fi อีกครั้ง",
        ] {
            assert!(wants_again(both), "{both}");
        }
        for one in [
            "Turn off Wi-Fi",
            "Switch the lamp on and the heating off",
            "Schalte das WLAN aus",
            "Coupe le Wi-Fi",
            "Apaga el wifi",
            "Выключи Wi-Fi",
            "أوقف الواي فاي",
            "Wi-Fiをオフにして",
            "关闭Wi-Fi",
            "와이파이 꺼 줘",
            "",
        ] {
            assert!(!wants_again(one), "{one}");
        }
    }

    #[test]
    fn a_text_that_is_only_typed_is_told_from_a_message() {
        for draft in [
            "Write a draft to Nadia: see you",
            "Type it into the chat but do not send it",
            "Mail an Nadia, aber nicht abschicken",
            "Zet een concept klaar voor Nadia",
            "Prépare un mail sans l'envoyer",
            "Escribe a Nadia, pero no lo envíes",
            "Scrivi a Nadia senza inviare",
            "Escreve um rascunho",
            "Skriv till Nadia utan att skicka",
            "Napisz do Nadii, ale nie wysyłaj",
            "Nadia'ya bir taslak yaz",
            "Напиши Наде, но не отправляй",
            "اكتب لنادية ولا ترسل",
            "כתוב טיוטה לנדיה",
            "ナディアに書いて、まだ送らないで",
            "给纳迪亚写，但先不要发",
            "나디아에게 초안을 써 줘",
            "Enter 5551234567",
            "Fill in the form with my name",
            "Trage die Adresse ein",
            "Remplis le formulaire",
            "Введите номер",
            "名前を入力して",
            "填写表格",
        ] {
            assert!(wants_it_only_typed(draft), "{draft}");
        }
        for message in [
            "Answer Nadia: see you",
            "Schreib Nadia: bis dann",
            "Envoie à Nadia : à demain",
            "Escribe a Nadia: hasta luego",
            "Напиши Наде: до завтра",
            "ナディアに「また明日」と送って",
            "给纳迪亚发消息",
            "",
        ] {
            assert!(!wants_it_only_typed(message), "{message}");
        }
    }
}
