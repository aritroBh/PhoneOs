//! Whether a text asks something, whatever its language and with or without a question mark:
//! what one says to a phone has none.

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
    "melyik milyen ki kit kinek mi mit mikor hol hova hová miért hogyan hány mennyi",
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

/// The owner's answer to a question is a question itself ("Which ones are there?").
pub(crate) fn asks_back(answer: &str) -> bool {
    let first = words(answer).next();
    let opens = |w: String| OPENING.iter().any(|l| l.split_whitespace().any(|o| o == w));
    is_marked(answer) || first.is_some_and(opens) || closes(answer)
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
}
