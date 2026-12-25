# Model replies, grammar, prompt: review of 2026-12-24

Reviewer: one pass over the area at commit `625c66f`, line numbers are of that commit. Not checked by a second reader yet: whoever fixes a finding first shows it with a failing test, or writes down why it is wrong.

| Id | Severity | Finding | State |
|---|---|---|---|
| MODEL-1 | high | An unfinished or malformed reply is still searched for call syntax: "error(s)", "complete(d)" or "done()" inside a thought ends the task or sends a tap | fixed in 21febef |
| MODEL-2 | high | The JSON schema the app sends makes llama.cpp refuse the reply format the prompt asks for: the action comes before any thought, and typed text before its field | fixed in dc833ac |
| MODEL-3 | medium | A server that does not know response_format json_schema fails every task: the app has no fallback and no setting | fixed in dc833ac |
| MODEL-4 | medium | A key the parser does not know is dropped: text goes into the wrong field unasked, and "complete element 5" ends the task as a success | fixed in 21febef |
| MODEL-5 | medium | An action the model only considers inside an unfinished <think> block is carried out | fixed in 21febef |
| MODEL-6 | medium | A text longer than about 250 tokens can never be typed: each retry only asks for a shorter thought, then the task fails | fixed in `21febef` and `9c4b2ca`: a reply has room for the longest text of the owner; what is longer is typed in parts |
| MODEL-7 | medium | The end of a long request, and every skill line after the 24th, is dropped without telling anyone | fixed in `9c4b2ca`; at the input in `36a4f11` |
| MODEL-8 | low | A long press given in seconds, or with 0 ms, is sent as it is and acts as a tap | fixed in 21febef |
| MODEL-9 | low | A number written without quotes is typed changed: the plus sign, leading zeros and late digits are lost | fixed in 9c031a5 |
| MODEL-10 | low | A model base URL that ends in /v1 makes every request go to /v1/v1, while the connection check says reachable | fixed in dc833ac |

## MODEL-1. An unfinished or malformed reply is still searched for call syntax: "error(s)", "complete(d)" or "done()" inside a thought ends the task or sends a tap

`core/jarvis-agent/src/parser.rs:130`, high

**Scenario.** 1. Task "Turn off Wi-Fi". The reply reaches the 256-token cap inside its thought: {"thought":"The form shows 2 error(s), so I should first correct the email field and
2. The object never closes, so it is not in `readable`, and the call scan on line 130 also reads the inside of the unclosed object.
3. `error` is an alias of `fail`, and the bare word `s` is taken as its reason.
The same happens in a reply whose object is malformed (unescaped quotes in the thought), in plain prose, and when a long text to type is cut off (which can also happen with constrained decoding): {"action":"type","element":3,"text":"Hello, I found 3 error(s) in the report you sent me

**What happens.** Session runs in a scratch copy, one model call each:
- the reply above: Failed "s", nothing done
- thought "2 of 3 steps are complete(d), now I still have to" (cut off): Success "d", no command sent
- thought "I must not call done() before the switch is off, so I" (cut off): Success "Done.", no command sent
- thought "I will not tap(4) yet because" (cut off): the tap on element 4 is sent
- the cut-off long text above: Failed "s"
Parser only: {"thought":"not tap(3), that is "Delete"","action":"tap","element":5} gives Tap 3; "There are 3 question(s) in the survey" (cut off) gives AskUser "s"; the prose "The form shows 2 error(s), so the email must be corrected first." gives Fail "s".

**What should happen.** Truncated, Malformed or NoAction with the existing retry, exactly as for the same reply without such a word (session_flow::a_cut_off_reply_asks_once_for_a_shorter_one).

**Proposed fix.** (1) lenient.rs `Scan` also returns the start of the unclosed object. In `parse_model_output`, the call scan skips the text from there to the end, and every span that did not parse, when it starts like an object (`{` followed by a quote, or by a word and `:` or `=`). `{{profile.email}}` does not start like that, so type(4, "{{profile.email}}") keeps working. (2) In `call_args` (line 736), refuse an unquoted word that is neither a direction nor an element number. I tried both in the scratch copy: every input above then gives Truncated, Malformed or NoAction, and the parser, prompt, session_flow, small_models, session_protocol and unit tests pass.

**Test.** tests/parser.rs `rejected_outputs`: the cut-off thoughts and the cut-off text above must be Truncated, the inner-quotes reply Malformed, the prose NoAction. tests/session_flow.rs: a cut-off reply containing "error(s)" must lead to a second model request with the "was cut off" note.

**Trace.** parser.rs:117-127 keeps only spans that parse in `readable`; :130 calls `calls_outside(&chars, &readable)`; :656-695 accepts any `name(` whose name is an action or alias; :736 `parse_prefix` accepts a bare word (lenient.rs:179-187); :133-145 returns the first action found and drops the Malformed or Truncated error (:146-150 is reached only when nothing was found). lenient.rs:124 reports only `truncated`, not where the open object starts. session.rs:1163-1172 acts on the parsed action; Done is handled at 3194 and Fail at 3219. Aliases: schema.rs `fail` (error, cannot), `done` (complete, end, success), `look` (see, observe). No test holds a cut-off or malformed object with such a word.

## MODEL-2. The JSON schema the app sends makes llama.cpp refuse the reply format the prompt asks for: the action comes before any thought, and typed text before its field

`core/jarvis-agent/src/schema.rs:312`, high

**Scenario.** 1. Default app settings with a llama.cpp server: JarvisCoordinator.swift:63 always selects `.jsonSchema`.
2. llama.cpp's converter writes the required properties first, in the order they stand, then the optional ones. `required` starts with "action" and `thought` is optional. The keys are alphabetical (serde_json without preserve_order, then `.sortedKeys` in Swift).
3. The system prompt asks for {"thought":...,"action":...} and shows {"action":"type","element":4,"text":"<text>","submit":false}. The resulting grammar allows neither.
4. Form with "First name" = Anna (focused) and "Nickname"; task "Set the nickname to Annie". After "type" the model must write the text at once. If it then goes on with "submit", as the prompt's example does, the field can no longer be named: {"action":"type","text":"Annie","submit":false}

**What happens.** Every constrained reply picks its action before any thought. The reply in step 4 types into the focused field: "First name" becomes "AnnaAnnie", no question is asked, and the task ends Success (session run). With no focused field the same reply is refused until the task ends "Stuck". Not measured: how often a real model leaves the field out under this grammar.

**What should happen.** The schema enforces the format that schema.rs:4-8, prompt.rs:56 and ARCHITECTURE.md:520 state: thought, action, then the fields in canonical order. The GBNF already does.

**Proposed fix.** Write the schema text by hand in canonical order with "thought" first and in `required`, and give `type` two variants (one with `element` required, one without). In OpenAICompatibleModel.swift:262-279 put the core's schema text into the body unchanged instead of re-encoding it through JSONValue. Checked with llama.cpp's converter: such a schema allows {"thought":...,"action":"tap","element":3} and {"thought":...,"action":"type","element":4,"text":"hi","submit":true}. A reply without a thought is then no longer possible.

**Test.** Rust: for every variant of `action_json_schema()`, read as text, the order "required properties as they stand, then optional ones" must be thought, action, then the fields of ACTIONS in order. Swift: the encoded request body must contain `request.jsonSchema` byte for byte (OpenAICompatibleModelTests.swift:65 compares without looking at the order, so it passes today).

**Trace.** schema.rs:300-333 (required at 312, `thought` only in `properties`), core/Cargo.toml:26 `serde_json = "1"`, JSONValue.swift:26 `.sortedKeys`, OpenAICompatibleModel.swift:262-279. I ran the exported schema through llama.cpp's own json-schema-to-grammar and grammar code, in the two versions on this disk, with the same result:
{"thought":"open the menu","action":"tap","element":3} -> stops at {"t
{"action":"type","element":4,"text":"hi","submit":false} -> stops at {"action":"type","e
{"action":"type","text":"hi","submit":false,"element":4} -> stops at the "e of element
Converted rule: alternative-2 ::= "{" action-kv "," text-kv ( "," ( element-kv element-rest | submit-kv submit-rest | thought-kv ) )? "}"
After that reply: parser.rs:562 gives element None, validate.rs:172 accepts the focused field, commands.rs:181 taps no field, and the text goes to whatever has focus.

## MODEL-3. A server that does not know response_format json_schema fails every task: the app has no fallback and no setting

`Shell/Sources/JarvisKit/Model/OpenAICompatibleModel.swift:137`, medium

**Scenario.** 1. The owner enters the URL of a llama-cpp-python server, the server the project's own evaluation used. The screen says "Any OpenAI-compatible server", and the connection check says reachable.
2. Any task starts. The request carries response_format of type json_schema.
3. The server answers HTTP 500: ('body', 'response_format', 'type'): Input should be 'text' or 'json_object'.
4. The only retry in `generate` is for `cache_prompt`, on 400 or 422.

**What happens.** The core re-sends the same request twice, then the task ends Failed "Model error: ...". This happens for every task. Nothing in the app switches the schema off.

**What should happen.** What the simulator's client does since MODEL-EVAL problem 10: on an error that names the response format, retry with json_object plus the schema, then without a format, and keep what worked.

**Proposed fix.** In `generate`, add a second catch for `httpStatus` with code >= 400 whose body names response_format, json_schema or json_object. Remember the lower mode next to `cacheState.unsupported` and post again, the same three steps as core/jarvis-sim/src/http.rs:189-203.

**Test.** OpenAICompatibleModelTests: a fake transport that answers 500 with the text above while the body has type json_schema and 200 otherwise. `generate` must return the reply, and the next request must not send json_schema again. Today it throws.

**Trace.** JarvisCoordinator.swift:63 hard-codes `.jsonSchema`; OpenAICompatibleModel.swift:262-279 builds the field; :137-139 catches only 400/422 with a cache word; :189-191 throws; SessionDriver.swift:313-316 turns it into `modelFailed`; session.rs:1194-1215 re-sends up to MAX_MODEL_RETRIES = 2 (line 221) and finishes. AppsView.swift:101-103 offers only the URL and the name. JarvisCoordinator.swift:466 counts any HTTP status as reachable. docs/MODEL-EVAL.md states that llama-cpp-python 0.3.37 rejects json_schema and records the fix for the simulator only. Found by reading; no Swift was run.

## MODEL-4. A key the parser does not know is dropped: text goes into the wrong field unasked, and "complete element 5" ends the task as a success

`core/jarvis-agent/src/parser.rs:379`, medium

**Scenario.** Replies without constrained decoding.
A. Form with [2] "First name" = Anna (focused) and [3] "Nickname"; task "Set the nickname to Annie"; reply {"action":"type","field":3,"text":"Annie"}. `field` is not an alias of `element`, so it is skipped and the action becomes Type with no element.
B. The model wants to tick row 5 and replies {"action":"complete","element":5}. `complete` is an alias of `done`, and the element is dropped.

**What happens.** A: "Annie" is typed into "First name" (now "AnnaAnnie"), no question, task Success. B: the task ends at once with Success "Done." and no command was sent.

**What should happen.** A retry with a correction. The parser's own rule for elements is that guessing which one was meant could tap the wrong thing (lines 358-361).

**Proposed fix.** In `interpret_object`, before `build_action`: (a) when the action has an optional `element` that was not given (type, scroll, swipe) and an unknown key holds an element number, return InvalidField for `element`; (b) when the action has no `element` field (done, press_home, look, wait) but the object has the key `element`, return an error too.

**Test.** tests/parser.rs `rejected_outputs`: {"action":"type","field":3,"text":"x"}, {"action":"type","number":3,"text":"x"}, {"action":"swipe","direction":"left","row":3} and {"action":"complete","element":5} must be errors. All four parse today.

**Trace.** parser.rs:376-381 skips every key that is neither the field nor an alias (aliases: schema.rs:73-81); :561-565 makes `element` optional for `type`; :615-617 reads only the summary for `done`. validate.rs:172 accepts typing into the focused field; commands.rs:181 taps a field only when one is named. The text is the owner's own words, so nothing asks. Session run A: commands = [TypeText 5 characters], no question, Success, next prompt shows [2] TextField "First name" value="AnnaAnnie". Session run B: one model call, Success "Done.", no command. The existing test for unknown words (tests/parser.rs:299-300, "type":"button") is not affected by the fix.

## MODEL-5. An action the model only considers inside an unfinished <think> block is carried out

`core/jarvis-agent/src/parser.rs:105`, medium

**Scenario.** 1. A reasoning model behind a server that returns its thinking inside the message text and does not enforce the schema.
2. The reply is cut at 256 tokens inside the thinking: <think> The owner wants a nickname. One option is {"action":"tap","element":4}. But wait, element 4 is Cancel, which would throw the
3. The parser finds one readable object in the text and takes it as the answer.

**What happens.** The tap on Cancel is sent (session run; no question, since Cancel is harmless to the gate). When the thinking is closed and the answer differs from the option it considered, the reply is refused as "two different actions" instead of being read.

**What should happen.** Text before </think> is not an answer. A block that never closes is a cut-off reply.

**Proposed fix.** At the start of `parse_model_output`: if the trimmed text starts with <think>, continue with the text after the last </think>, or return ParseError::Truncated when there is none.

**Test.** tests/parser.rs: the reply above must be Truncated; <think>Maybe {"action":"tap","element":4}? No.</think>{"action":"tap","element":5} must be Tap 5. Today they give Tap 4 and Ambiguous.

**Trace.** parser.rs:100-152 has no notion of a think block, and a search for "<think" finds nothing in core or Shell. OpenAICompatibleModel.swift:291-318 returns the content as it is and ignores finish_reason. Run: "think block cut off with a candidate" gives Ok Tap { element: 4 }; session: commands = [Tap (66, 322)], which is the Cancel button.

## MODEL-6. A text longer than about 250 tokens can never be typed: each retry only asks for a shorter thought, then the task fails

`core/jarvis-agent/src/prompt.rs:92`, medium

**Scenario.** 1. The owner asks to send a given message of 56 Hindi words (279 characters, well under every limit of the app), or the model writes a message of about 200 English words itself.
2. The reply {"thought":"type the message","action":"type","element":3,"text":"...","submit":false} needs 285 tokens for the Hindi text and 256 for an English one of 203 words (Qwen2 vocabulary). `max_tokens` is always 256, so it is cut off.
3. The note asks for "a much shorter thought", but the thought was three words. The model writes the same text again.

**What happens.** Four model calls, all cut off, then Failed "The model's reply could not be understood: the reply was cut off before the JSON object closed." (session run with a cut-off text each time; max_tokens 256 in all four requests).

**What should happen.** The retry can succeed: more room, or a note that says to type the text in parts.

**Proposed fix.** Let the retry after a cut-off reply use a larger cap (for example 768, also reserved in `build` at prompt.rs:457-460), and add to `truncated_note`: if the text to type is long, type its first part now and the rest in the next steps.

**Test.** tests/session_flow.rs: after a cut-off {"thought":"x","action":"type","element":3,"text":"long..., the second request must have a larger max_tokens or a note about typing in parts. Today both are unchanged.

**Trace.** prompt.rs:28 ACTION_MAX_TOKENS = 256; session.rs:3166 uses it for every request; session.rs:1173-1181 sends `truncated_note` once; :1182-1188 the ordinary correction twice; :1190 finishes. The comment at prompt.rs:20-27 assumes that only rambling thoughts are cut. Token counts are from the Qwen2 vocabulary file with my own BPE counter: Hindi 285 tokens for 805 bytes, English 256 for 1,101 bytes, German (112 words) 208.

## MODEL-7. The end of a long request, and every skill line after the 24th, is dropped without telling anyone

`core/jarvis-agent/src/prompt.rs:409`, medium

**Scenario.** A. The owner types or pastes a request of 913 characters on Ask, whose last words are "and then tap Cancel, do not save". Ask has no length limit, and a paired device may send 2,000 characters.
B. The owner writes a skill of 30 short lines (724 characters). The skill store accepts up to 2,000 characters and does not limit the lines. The last line is "Never tap Cancel."

**What happens.** A: the prompt holds the first 599 characters and an ellipsis. The model never sees the last instruction, and the run can end Success; no message, note or refusal says that the request was cut. B: the prompt holds lines 1 to 24; the rule in line 30 is missing.

**What should happen.** The whole text reaches the model, or it is refused with a reason. The project does this elsewhere: a long voice request is "refused, never cut" (ARCHITECTURE.md:685), and so are skill arguments (skill.rs:46).

**Proposed fix.** Raise MAX_TASK_CHARS to the longest text an entry accepts (2,000, about 500 tokens) and refuse longer requests in `TaskCenter.start` next to `emptyTask`. Remove the 24-line stop at prompt.rs:324 (the 2,000-character cap stays), or let `Skill::validate` refuse more than 24 lines.

**Test.** tests/prompt.rs: a task of 913 characters must appear in the prompt to its last word. tests/skill.rs: a skill of 30 short lines must show its last line; `guidance_is_capped_and_absent_without_a_skill` asserts at most 24 lines and has to change with it.

**Trace.** prompt.rs:34 MAX_TASK_CHARS = 600, used at :407-410; the cut is step 5 of jarvis-safety `sanitize_screen_text_with_limit`. JarvisCoordinator.swift:273 passes the text as it is, and TaskCenter.swift refuses only empty text. jarvis-remote hub.rs:121 and 2315 accept 2,000 characters. prompt.rs:40 and :324 stop at 24 lines; jarvis-skills skill.rs:27 and 338 check characters only. Runs: task 913 characters, task line 606 including "Task: ", "do not save" not in the prompt; skill of 30 lines, 24 in the prompt, last one "Step 24: fill in row 24.". Not listed under Known gaps.

## MODEL-8. A long press given in seconds, or with 0 ms, is sent as it is and acts as a tap

`core/jarvis-agent/src/parser.rs:552`, low

**Scenario.** 1. Home Screen, task "Delete the Shop app". Reply {"action":"long_press","element":3,"duration":1}, meaning one second. `duration` is an accepted alias of `duration_ms`.
2. The parser reads 1 millisecond. The schema (minimum 0) and the GBNF (one to five digits) allow 0 to 499 ms too.

**What happens.** RunnerCommand::LongPress with duration_ms 1 is sent. The runner presses for 0.001 s, far below the time iOS needs for a long press, so the icon opens the app instead of its menu (on a web page, a link would open). The step is recorded as a long press.

**What should happen.** At least the shortest time that counts as a long press. `wait` already corrects the same mistake by rounding up to 1 second.

**Proposed fix.** In `build_action`, raise the value: `.unwrap_or(DEFAULT_LONG_PRESS_MS).max(500)`. Set the schema minimum for `duration_ms` to 500.

**Test.** tests/parser.rs: {"action":"long_press","element":3,"duration":1} and "duration_ms":0 must give at least 500. Today they give 1 and 0.

**Trace.** schema.rs long_press aliases duration, ms and milliseconds; schema.rs:295 minimum 0; :385 millis ::= [0-9]{1,5}; parser.rs:475-478 and 552-559 pass the number on; validate.rs:146 checks only the upper bound; commands.rs:172 copies it; XCUITestPhoneRunner.swift:838-839 press(forDuration: Double(ms) / 1_000). Session runs: commands = [LongPress { duration_ms: 1 }] and [LongPress { duration_ms: 0 }]. That iOS treats such a press as a tap was not tried on a device.

## MODEL-9. A number written without quotes is typed changed: the plus sign, leading zeros and late digits are lost

`core/jarvis-agent/src/parser.rs:436`, low

**Scenario.** Replies without constrained decoding. Task "Set the nickname to +4915112345678"; reply {"action":"type","element":3,"text":+4915112345678}. The reader accepts unquoted numbers as text but stores them as f64.

**What happens.** The action holds "4915112345678". The question reads "Type a secret (13 characters) into "Nickname"", so the owner cannot see that the plus sign is gone. Likewise 02139 becomes "2139", 12.50 becomes "12.5", and 37040044053201300012 becomes "37040044053201300000".

**What should happen.** The characters the model wrote.

**Proposed fix.** Keep the source text next to the number (`LVal::Num(f64, String)` in lenient.rs, filled in `number()`), and return it from `to_text`.

**Test.** tests/parser.rs: "text":+4915112345678, "text":02139, "text":12.50 and "text":37040044053201300012 must give the same characters as text. All four differ today.

**Trace.** lenient.rs:322-356 collects the literal, strips `+` at 354 and keeps only the f64; parser.rs:433-440 prints it as i64 or f64. Session runs show the questions "Type a secret (13 characters)...", "Type "2139"..." and "Type "37040044053201300000"...". Every case asks first, hence low.

## MODEL-10. A model base URL that ends in /v1 makes every request go to /v1/v1, while the connection check says reachable

`Shell/Sources/JarvisKit/Model/OpenAICompatibleModel.swift:167`, low

**Scenario.** 1. The owner enters http://192.168.1.20:11434/v1 as "Model base URL", the form the project's own simulator client takes (http.rs:78). The screen gives no hint about the path.
2. The connection check asks /v1/v1/models, gets 404 and shows it as reachable.
3. A task posts to /v1/v1/chat/completions.

**What happens.** Every task ends Failed "Model error: ..." with HTTP 404, after three identical requests, although the check called the server reachable.

**What should happen.** The same address works with and without /v1, or the check reports the 404 as a problem.

**Proposed fix.** When the path of the base URL ends in /v1, drop the /v1 of `configuration.path` before appending, and do the same in `ConnectionProbe.model`. Count 404 as a failed check for the model server.

**Test.** OpenAICompatibleModelTests: with baseURL http://h/v1 the request path must be /v1/chat/completions. Today it is /v1/v1/chat/completions.

**Trace.** OpenAICompatibleModel.swift:79 path "/v1/chat/completions", appended at :167; JarvisCoordinator.swift:455-466 appends /v1/models and returns `.reachable` for any status; AppsView.swift:101-103 shows a plain text field. Found by reading; no Swift was run.

## Suspicions that turned out to be handled

- GBNF syntax and limits: llama.cpp accepts the exported grammar in both versions checked, char{0,200} is under its repetition limit, and the grammar allows the prompt's format
- The JSON schema itself converts without an error in both llama.cpp versions; only the order it forces is wrong (reported)
- The app never sends grammar and json_schema together, which llama-server would refuse
- Token estimate: up to 1.7 times too low on 31 real screens with the Qwen2 vocabulary, but the largest of them is 244 estimated tokens, so no overflow at 4096 or 8192
- Two different actions in one reply are refused as ambiguous, never guessed between
- Braces inside strings and a cut-off nested args object do not fool the object scanner
- Nesting deeper than 24 levels is refused, not a stack overflow
- Newlines and control characters in text to type are refused, so a \n cannot press Return unnoticed
- wait with a small number is rounded up to 1, 3 or 10 seconds
- tap_point without a screenshot is refused
- Typing without a field and without a focused input is refused with a note that asks for the field's number
- Parse retries are bounded (one for a cut-off reply plus two), model errors to two re-sends, and a vision retry keeps its screenshot
- A model reply that arrives after a lock is absorbed; after Cancel the session stays finished, and late results are dropped by IORace
- Undeclared or nested tool arguments and missing required ones are refused before the tool runs
- max_tokens is sent as 256, not 256.0
- The screenshot a request refers to is still stored: the store keeps the four newest and the core only names the latest
- A wrong match in mentionsCacheField costs one extra request and the cache flag, nothing else
- The warm-up is limited to 5 seconds and never holds up the run
- A stray "steps" key only causes a retry, never a wrong action
- A 1 ms long press on an app icon does not skip a first-use question: a plain tap on a known app's icon asks nothing there either
