#!/usr/bin/env python3
"""Reads the report of the phone test (Control > Phone test in Jarvis) and prints, question by
question of docs/PHONE-TEST.md, which defaults to change and which stay:

    phone-test-report.py REPORT        the file the owner sent, or - for standard input
    phone-test-report.py --all REPORT  also the questions nothing answered

The report has a part for people and one for this script, a line of JSON per step
(Shell/Sources/JarvisKit/PhoneTest/PhoneTestReport.swift). What is printed comes from the second
part alone, and is only as good as the one iPhone and the one run behind it.

The exit status is 0 when the report could be read, 2 when it cannot be used: cut off on its way,
the short run, or written by another version. No other tool is needed.
"""
import argparse
import json
import statistics
import sys

VERSION = 1
MARK = "---- for the builders ----"
CHANGE, KEEP, OPEN = "CHANGE", "KEEP", "NOT ANSWERED"


class Unusable(Exception):
    """The report cannot be read as a whole, so nothing in it is taken for an answer."""


class Unanswered(Exception):
    """This report has no answer to one question; the text says why."""


class Step:
    """One step: what it measured, and how it ended."""

    PROBLEMS = {
        "no_runner": "the runner did not answer", "permission_gone": "iOS no longer let the runner see the screen",
        "not_in_this_build": "this version of Jarvis cannot do it yet",
        "not_allowed": "not allowed on this iPhone", "not_needed": "an earlier step answered it", "stopped": "the test was stopped",
        "left_out": "the owner left it out", "took_too_long": "it took too long", "not_there": "what it needs was not on the screen",
        "refused": "the runner could not do it", "fell_asleep": "iOS had put Jarvis to sleep", "too_little_memory": "too little memory",
        "no_model": "there is no model on this iPhone: install one and run the test again",
    }

    def __init__(self, name, line=None):
        line = line or {}
        self.name, self.state, self.problem = name, line.get("state", "missing"), line.get("problem")
        self.values, self.ending = line.get("values", {}), line.get("ending") or {}

    def get(self, name):
        """A value, or None when it was not measured ("none") or is not there."""
        value = self.values.get(name)
        return None if value == "none" else value

    def number(self, name):
        value = self.get(name)
        return value if isinstance(value, (int, float)) and not isinstance(value, bool) else None

    def numbers(self, name):
        value = self.get(name)
        return value if isinstance(value, list) else []

    def why_not(self):
        if self.state == "missing":
            return "the step %s was not part of this test" % self.name
        if self.state == "ended":
            return "Jarvis ended during the step %s" % self.name
        return "%s: %s" % (self.name, self.PROBLEMS.get(self.problem, self.problem or "it says nothing about it"))

    def need(self, *names):
        """The values, all of them, or no answer."""
        found = [self.get(name) for name in names]
        if any(value is None for value in found):
            raise Unanswered(self.why_not())
        return found[0] if len(found) == 1 else found

    @property
    def busy_for(self):
        """How long a limit step had computed when iOS ended Jarvis, in seconds."""
        return max(0, (self.ending.get("afterSeconds") or 0) - (self.number("began_after_s") or 0))

    @property
    def cause(self):
        """Why Jarvis ended in it: what iOS counted, else what Jarvis's own notes say."""
        return self.ending.get("bySystem") or self.ending.get("byPulse")


class Report:
    def __init__(self, text):
        objects = self.objects(text)
        head = objects[0]
        if head.get("jarvis_phone_test") != VERSION:
            raise Unusable("it was written by another version of the test (%s, this script reads %s)" % (head.get("jarvis_phone_test"), VERSION))
        if "end" not in objects[-1]:
            raise Unusable("its end is missing: it was cut off on its way here")
        lines = objects[1:-1]
        if objects[-1]["end"] != len(lines):
            raise Unusable("%d of its %s steps are missing: it was cut on its way here" % (objects[-1]["end"] - len(lines), objects[-1]["end"]))
        if head.get("quick"):
            raise Unusable("it is from the short run, whose numbers mean nothing")
        self.finished, self.started, self.ticked = head.get("finished"), head.get("started"), head.get("ticked", [])
        self.totals = Step("totals", {"state": "done", "values": head.get("totals", {})})
        self.steps = {line["step"]: Step(line["step"], line) for line in lines if "step" in line}

    @staticmethod
    def objects(text):
        """The JSON objects under the mark. A mail program may have broken the long lines and bent
        the quotation marks: no value holds a space or a quotation mark, so both can be undone."""
        _, mark, rest = text.partition(MARK)
        if not mark:
            raise Unusable("the part for this script is missing (the line \"%s\")" % MARK)
        rest = "".join(rest.split()).replace("\u201c", '"').replace("\u201d", '"')
        found, at, decoder = [], 0, json.JSONDecoder()
        while at < len(rest) and rest[at] == "{":
            try:
                value, at = decoder.raw_decode(rest, at)
            except ValueError:
                raise Unusable("it is damaged after %d of its lines" % len(found)) from None
            found.append(value)
        if not found:
            raise Unusable("there is nothing under the line \"%s\"" % MARK)
        return found

    def step(self, name):
        return self.steps.get(name) or Step(name)


QUESTIONS = []


def question(number, title):
    def add(answer):
        QUESTIONS.append((number, title, answer))
        return answer
    return add


def change(found, *todo):
    return CHANGE, found, todo


def keep(found, *notes):
    return KEEP, found, notes


def ms(value):
    return "%.1f s" % (value / 1000) if value >= 1000 else "%d ms" % round(value)


def mb(value):
    return "%s MB" % format(round(value), ",")


def no_limit(r):
    """One thread, busy all the time, lived: iOS set no limit in this run."""
    return r.step("limit_one").get("survived") is True


def per_thread(r):
    """How iOS counts: True (every thread by itself), False (all together), None (not known)."""
    two = r.step("limit_two")
    if two.get("survived"):
        return None if no_limit(r) else True
    return False if two.state == "ended" and two.cause == "processor" else None


# ---- in the order of docs/PHONE-TEST.md: the most important first

@question(1, "The runner starts by its icon and opens Jarvis")
def runner_start(r):
    step = r.step("runner_start")
    if step.need("opened_by") != "runner":
        return change("No: the owner had to come back to Jarvis by hand.",
                      "Shell/scripts/install-on-iphone.sh: start through Xcode at once (start_through_xcode), and say so in docs/INSTALL.md",
                      "RunnerBackgrounding: the runner does not get out of the front, or XCTest ends it before")
    ready, opened = step.number("runner_ready_s"), step.number("jarvis_open_s")
    if ready is None or opened is None:
        return keep("Yes. The runner did not say how long it took.")
    took = ready + opened
    said = "Yes, %.0f s after the start of its process (%.0f s until its test began)." % (took, ready)
    if took > 90:
        return change(said, "Shell/scripts/install-on-iphone.sh: start_wait from 120 to %d" % (round(took * 1.5 / 10) * 10))
    return keep(said)


@question(2, "The runner stays, and Jarvis finds it again")
def runner_stays(r):
    minutes, losses = r.totals.need("runner_minutes", "runner_losses")
    # Losses with a reason of their own are other questions.
    explained = [name for name, gone in (("runner_busy", r.step("runner_busy").get("ended")), ("lock", r.step("lock").get("goes_on") is False)) if gone]
    if minutes < 1:
        raise Unanswered("the runner never answered")
    said = "Connected over %.0f minutes, lost %d times" % (minutes, losses) + (" (%s explains one each)" % ", ".join(explained) if explained else "")
    # After a lock and at night it is an answer to those questions.
    blinded = [name for name, step in r.steps.items() if step.get("permission_gone") and name not in ("lock", "night")]
    todo = []
    if losses > len(explained):
        todo.append("Give the runner silent audio of its own (docs/JARVIS-RUNNER.md, section 4c, proposal 24)")
    if blinded:
        said += "; iOS took its permission to see the screen away in the step %s" % blinded[0]
        todo.append("The permission does not last through ordinary use: start the runner through the developer services "
                    "(docs/JARVIS-RUNNER.md, section 4c, proposal 8), and say in docs/INSTALL.md how long a task may take")
    if todo:
        return change(said + ".", *todo)
    return keep(said + ".") if minutes >= 5 else keep(said + ". Short: the night is the better test.")


@question(3, "Silent audio keeps Jarvis running behind another app")
def silent_audio(r):
    if r.step("sound").get("plays") is False:
        return change("It does not even start: error %s." % r.step("sound").get("code"), "SystemAudioSession: find out what iOS refuses")
    behind, gaps, longest = r.totals.need("behind_s", "gaps", "longest_gap_s")
    if gaps and r.step("lock").get("jarvis_slept"):
        extra = " One of them while the iPhone was locked."
    else:
        extra = ""
    if gaps:
        return change("No: %d gaps, the longest %.0f s, in %.0f minutes.%s" % (gaps, longest, behind / 60, extra),
                      "KeepAlive is not enough: the runner has to hold Jarvis awake too (docs/research/iphone/continued-task.md)")
    if behind < 300:
        raise Unanswered("Jarvis was behind another app for only %.0f s" % behind)
    return keep("Yes: no gap in %.0f minutes." % (behind / 60))


@question(4, "iOS counts processor time per thread, or for all together")
def counting(r):
    counts = per_thread(r)
    two = r.step("limit_two")
    if counts is None and two.get("survived"):
        raise Unanswered("one busy thread lived as well (Q5): iOS set no limit in this run, so nothing was counted")
    if counts is None:
        raise Unanswered(two.why_not() if two.state != "missing" else "\"How much may Jarvis compute?\" was not ticked")
    if counts:
        return change("Per thread: two threads at 60 % for 150 s, and Jarvis lived.",
                      "core/jarvis-llm/src/types.rs, CpuLimit::STRICT: scope from App to Thread (30 s in any 60 for each thread); two threads then "
                      "work half of the time instead of a quarter")
    return keep("All together: two threads at 60 %% each ended Jarvis after %.0f s." % two.busy_for,
                "CpuLimit::STRICT stays: 30 s in any 60 for the whole app")


@question(5, "The limit applies to Jarvis")
def limit_applies(r):
    says = r.step("speed_behind")
    percent, seconds = says.number("limit_percent"), says.number("limit_over_s")
    said = "iOS itself says %d %% over %d s behind another app. " % (percent, seconds) if percent and seconds else ""
    one = r.step("limit_one")
    if one.state == "ended" and one.cause == "processor":
        said += "One busy thread ended Jarvis after %.0f s." % one.busy_for
    elif no_limit(r):
        return keep(said + "One busy thread for 90 s, and Jarvis lived.",
                    "The engine's rests stay all the same: something lifts the limit here, and Q4 and Q27 prove nothing. Find out what (%s)" % (
                        "it was charging: once more on battery" if one.get("charging") else "the way it was installed, Xcode, a setting for developers"))
    elif per_thread(r) is False:
        said += "Jarvis was ended for it."
    elif not said:
        raise Unanswered(one.why_not())
    if percent and seconds and (percent, seconds) != (80, 60):
        return change(said, "CpuLimit::STRICT is made for 80 %% over 60 s; for this limit: cpu_ms %d, window_ms %d" % (
            round(percent * seconds * 0.006) * 1000, seconds * 1000))
    return keep(said)


@question(27, "A new thread begins at zero")
def new_threads(r):
    step = r.step("limit_new")
    if step.get("survived") and no_limit(r):
        raise Unanswered("one busy thread lived as well (Q5): iOS set no limit in this run")
    if step.get("survived"):
        return change("Yes: a new thread every 20 s, one after another without a pause for 150 s, and Jarvis lived.",
                      "core/jarvis-llm/src/pace.rs: 30 s for every call instead of one budget for all; each has a thread of its own "
                      "(calls.rs), so only heat limits the calls together")
    if step.state == "ended" and step.cause == "processor":
        return keep("No: Jarvis was ended although no thread was busy for more than 20 s.",
                    "The engine keeps one budget for all calls, although each has a thread of its own")
    raise Unanswered(step.why_not() if per_thread(r) is not False else "not needed: all threads count together")


@question(28, "iOS can hold a thread back instead of ending Jarvis")
def held(r):
    share = r.step("chip").number("held_share")
    if share is None:
        if r.step("chip").state != "done":
            raise Unanswered(r.step("chip").why_not())
        return keep("No: iOS does not take the call.", "The engine's own pacing stays alone")
    if share > 0.8:
        return keep("It takes the call, and nothing changes (%.0f %% instead of 50 %%)." % (share * 100), "The engine's own pacing stays alone")
    return change("Yes: a thread asked to stay at 50 %% got %.0f %%." % (share * 100),
                  "core/jarvis-llm/src/calls.rs, on_own_thread: call proc_setthread_cpupercent(70, 60000) at the start of a call's thread, "
                  "as a net under the engine's own pacing")


@question(31, "The engine rests by itself behind another app")
def engine_rests(r):
    step = r.step("work")
    if step.state == "ended" and step.cause == "processor":
        return change("No: iOS ended Jarvis while the model worked.", "core/jarvis-llm/src/pace.rs: its rests are too short on this iPhone; no task until that is found")
    if step.get("works_with") != "model":
        raise Unanswered(step.why_not() if step.state != "done" else "no model was at work: install one and run the test again")
    most, rested, alone = step.need("engine_60", "engine_rested_s", "engine_alone_s")
    if alone < 30 and most <= 36:
        raise Unanswered("the engine was left to itself for only %.0f s" % alone)
    said = "Left to itself for %.0f s it used at most %.0f processor seconds in any 60, and rested %.0f %% of the time." % (alone, most, rested / alone * 100 if alone else 0)
    if most > 36:
        return change(said, "core/jarvis-llm/src/pace.rs: more than its limit of 30; find out what it does not count on an iPhone, and lower CpuLimit::STRICT until then")
    return keep(said)


@question(6, "The memory iOS gives this installation")
def memory(r):
    step = r.step("memory")
    limit = step.need("limit_mb")
    entitled = step.get("entitlement")
    said = "%s%s." % (mb(limit), {True: ", signed with the entitlement for more", False: ", signed without the entitlement for more"}.get(entitled, ""))
    behind = r.step("speed_behind").number("limit_mb")
    todo = []
    if behind and abs(behind - limit) > 200:
        said += " Behind another app it is %s." % mb(behind)
        todo.append("Plan with the smaller of the two (ModelLibrary: ModelMemoryReading.limitBytes)")
    raised = step.number("raised_limit_mb")
    if entitled is True and limit < 0.9 * (raised or 6000):
        todo.append("The profile allows the entitlement and it has no effect: is it in the signature too? (codesign -d --entitlements -)")
    elif entitled is not True and raised:
        todo.append("Sign with com.apple.developer.kernel.increased-memory-limit: this iPhone would give %s (docs/INSTALL.md)" % mb(raised))
    if limit < 3300:
        todo.append("LocalModelCatalog: less than the 3,376 MB it is made for")
    pages = r.step("work").numbers("page_reads")[5:]
    if pages:
        # A reply that finds the model in memory reads nothing.
        said += " While the model worked for ten minutes, %d of its pages were read from storage again in each reply." % statistics.median(pages)
        if statistics.median(pages) > 200:
            todo.append("iOS takes the model out of memory while it works: offer a smaller one on this iPhone (LocalModelCatalog.standard)")
    return change(said, *todo) if todo else keep(said)


@question(32, "The memory of a model that was given back")
def given_back(r):
    step = r.step("reload")
    fix = ("The correction in the build (core/jarvis-llm/cmake/jarvis.cmake, llama.cpp's change 31437) is not enough: until it is, Jarvis keeps "
           "its model open instead of giving it back")
    after = step.numbers("after_mb")
    if step.state == "ended" and step.cause == "memory":
        return change("iOS ended Jarvis for its memory after the model had been given back %d times." % len(after), fix)
    before = step.need("before_mb")
    if not after:
        raise Unanswered(step.why_not())
    said = "Jarvis uses %s before, and %s after the model was opened and given back %d times." % (mb(before), mb(after[-1]), len(after))
    return change(said, fix) if after[-1] - before > 100 else keep(said)


def reply_costs(step):
    """What the model's replies took with each number of threads, one line each: the numbers Jarvis
    also keeps with the steps of a task. Nothing when no model was measured."""
    lines = []
    for threads in (1, 2, 4):
        names = ("replies", "new_tokens", "reply_tokens", "prompt_ms", "reply_ms", "waited_ms", "page_reads")
        numbers = [step.number("%s_%d" % (name, threads)) for name in names]
        if None in numbers or not numbers[0]:
            continue
        replies, read, written, prompt, reply, waited, pages = numbers
        lines.append("%d thread%s: a reply read %.0f tokens in %.1f s and wrote %.0f in %.1f s, rested %.1f s, waited %.0f times for storage."
                     % (threads, "" if threads == 1 else "s", read / replies, prompt / replies / 1000, written / replies, reply / replies / 1000,
                        waited / replies / 1000, pages / replies))
    return lines


def step_seconds(step, threads):
    """What one step of a task costs without pauses, by the installed model's speed: about 1,000 new
    tokens are read and 60 written (docs/MODEL-EVAL.md). None when no model was measured."""
    prompt, reply = step.number("prompt_%d" % threads), step.number("reply_%d" % threads)
    return 1000 / prompt + 60 / reply if prompt and reply else None


@question(7, "The speed of the engine")
def speed(r):
    front, behind = r.step("speed_front"), r.step("speed_behind")
    speeds = dict(zip((1, 2, 4), front.need("rate_1", "rate_2", "rate_4")))
    steps = {threads: step_seconds(front, threads) for threads in speeds}
    if all(steps.values()):
        # Reading and writing gain differently from a thread: what counts is the whole step.
        speeds = {threads: 1 / seconds for threads, seconds in steps.items()}
        said = "In front a step takes about %.0f, %.0f and %.0f s with 1, 2 and 4 threads." % tuple(steps.values())
    else:
        unit = "tokens a second" if front.get("works_with") == "model" else "units of the fixed load"
        said = "In front %.0f, %.0f and %.0f %s with 1, 2 and 4 threads." % (*speeds.values(), unit)
    if front.get("model"):
        said += " The installed model was not used (%s)." % str(front.get("model")).replace("_", " ")
    todo, threads = [], 2
    if speeds[4] >= 1.4 * speeds[2] and per_thread(r):
        threads = 4
    elif speeds[2] < 1.15 * speeds[1]:
        threads = 1
    if threads != 2:
        todo.append("The engine's threads: PHONE_CHOSEN from 2 to %d (core/jarvis-llm/src/processor.rs)" % threads)
    if behind.number("rate_2") and behind.get("works_with") == front.get("works_with"):
        share = behind.number("rate_2") / front.number("rate_2")
        said += " Behind another app %.0f %% of the speed." % (share * 100)
        if share < 1 / 1.5:
            todo.append("No 4B model behind another app: too slow there (LocalModelCatalog.standard)")
    seconds = step_seconds(behind, threads)
    if seconds:
        said += " There a step takes about %.0f s without pauses." % seconds
    seconds = seconds or steps[threads]
    if seconds:
        # In 60 seconds each thread may work for 30, or all of them together (CpuLimit::STRICT).
        busy = 1 if per_thread(r) else behind.number("busy_%d" % threads) or front.number("busy_%d" % threads) or threads
        rested = seconds * max(1, 2 * busy)
        said += " One step after another it takes %.0f s with its rests." % rested
        if rested > 60:
            todo.append("DriverConfiguration.inferTimeout (180 s) to %d s, or a smaller model" % max(180, round(rested * 3 / 10) * 10))
    for place, step in (("In front", front), ("Behind another app", behind)):
        for line in reply_costs(step):
            said += " %s, %s" % (place, line)
    return change(said, *todo) if todo else keep(said)


@question(8, "A typed sentence arrives complete")
def typing(r):
    step, settings = r.step("typing"), r.step("settings")
    missing, extra = step.need("missing", "extra")
    lost, added = sum(missing), sum(extra)
    of = step.number("characters") * len(missing)
    said = "%d of %d characters lost, %d too many, in Jarvis's own field." % (lost, of, added)
    if settings.number("missing") is not None:
        lost, added = lost + settings.number("missing"), added + settings.number("extra")
        said += " In the search field of Settings %d lost, %d too many." % (settings.number("missing"), settings.number("extra"))
    todo = []
    if lost or added:
        todo.append("XCUITestPhoneRunner: the first character alone, wait until the field shows it, then the rest; still missing: tap the visible keys")
    if step.numbers("took_ms") and step.number("characters"):
        each = max(step.numbers("took_ms")) / step.number("characters")
        said += " %d ms a character." % round(each)
        # A piece of 150 characters has to be done within the runner's 16 s for a command.
        if each > 80:
            todo.append("core/jarvis-agent/src/commands.rs: TYPE_PIECE_CHARS from 150 to %d" % (int(12000 / each / 10) * 10))
    return change(said, *todo) if todo else keep(said)


@question(9, "Where a tap lands, and when")
def taps(r):
    step = r.step("taps")
    sent, landed = step.need("sent", "landed")
    off, slowest = step.number("off_max"), step.number("took_max_ms")
    said = "%d of %d taps landed" % (landed, sent)
    if off is not None and slowest is not None:
        said += ", at most %.1f points beside the mark, after at most %s" % (off, ms(slowest))
    todo = []
    if landed < sent:
        todo.append("XCUITestPhoneRunner: taps get lost; hold each touch for 0.2 s")
    if off is not None and off > 3:
        todo.append("XCUITestPhoneRunner.point: correct the place (%.1f points)" % off)
    if slowest is not None and slowest > 2000:
        todo.append("Something holds a tap back: XCTest still waits for an app to be idle (XCTestHabits.withoutIdleWait), or the runner's checks "
                    "before it are slow (XCUITestPhoneRunner.checkAndSend)")
    return change(said + ".", *todo) if todo else keep(said + ".")


@question(33, "An alert that comes up during a touch")
def alerts(r):
    came, answered = r.step("odd_screens").need("alerts_shown", "alerts_answered")
    if not came:
        raise Unanswered("no alert came up")
    if r.step("runner_link").get("lacks_alert_switch"):
        return change("The test framework pressed a button in %d of %d, and this version of it has no switch for that." % (answered, came),
                      "XCTestHabits.leaveAlertsAlone: find the switch's new name; no task in other apps before that")
    if answered:
        return change("The test framework pressed a button in %d of %d, and nobody was asked." % (answered, came),
                      "XCTestHabits.leaveAlertsAlone: the switch does not work on this version of iOS; no task in other apps until it does")
    return keep("The test framework left all %d alone." % came)


@question(29, "First taps, moving screens, pressing Home")
def first_taps(r):
    back, tap, home = r.step("there_and_back"), r.step("taps"), r.step("home")
    said, todo = [], []
    if back.number("first_taps") is not None:
        said.append("%d of %d taps landed on an app that had only just opened" % (back.number("first_taps_landed"), back.number("first_taps")))
        if back.number("first_taps_landed") < back.number("first_taps"):
            todo.append("XCUITestPhoneRunner: after opening an app that was closed, up to 3 s before the first touch; one that was open, half a second")
    if tap.number("moving_sent") is not None:
        took = tap.numbers("moving_ms")
        said.append("beside something that moves %d of %d landed%s" % (len(took), tap.number("moving_sent"), ", after " + ms(max(took)) if took else ""))
        if len(took) < tap.number("moving_sent") or max(took) > 2000:
            todo.append("XCTestHabits.withoutIdleWait does not work on this version of iOS: the touch waits until nothing moves")
    if home.number("home_pressed") is not None:
        said.append("Home came %d of %d times" % (home.number("home_came"), home.number("home_pressed")))
        if home.number("home_came") < home.number("home_pressed"):
            todo.append("XCUITestPhoneRunner.press(.home): look whether it came, and press again")
    if not said:
        raise Unanswered(tap.why_not())
    if r.step("runner_link").get("lacks_idle_switch"):
        said.append("the runner cannot switch off XCTest's wait for an idle app")
        todo.append("XCTestHabits.withoutIdleWait: its methods have other names on this version")
    text = "; ".join(said)
    text = text[0].upper() + text[1:] + "."
    return change(text, *todo) if todo else keep(text)


@question(10, "Reading a screen, opening an app")
def reading(r):
    reads, elements, characters, cut = {}, 0, 0, False
    for name in ("settings", "home", "page"):
        step = r.step(name)
        if step.numbers("read_ms"):
            reads[name] = step.numbers("read_ms")
            elements, characters = max(elements, step.number("elements") or 0), max(characters, step.number("characters") or 0)
            cut = cut or step.get("cut") is True
    if not reads:
        raise Unanswered(r.step("settings").why_not())
    slowest = max(max(times) for times in reads.values())
    said = "%s. The largest tree has %d elements and %d characters." % (
        ", ".join("%s %s" % (name.capitalize(), ms(statistics.median(times))) for name, times in reads.items()), elements, characters)
    opening = {name: r.step(name).number("open_ms") for name in reads if r.step(name).number("open_ms") is not None}
    if opening:
        said += " Opening them took %s." % ", ".join(ms(took) for took in opening.values())
    todo = []
    if opening and max(opening.values()) > 8000:
        todo.append("DriverConfiguration.actTimeout from 20 s to %d s, and JarvisRunnerTiming with it" % round(max(opening.values()) * 2.5 / 1000))
    if slowest > 8000:
        todo.append("DriverConfiguration.observeTimeout from 20 s to %d s, and JarvisRunnerTiming with it" % round(slowest * 2.5 / 1000))
    page = r.step("page")
    if page.get("page_seen") is False and page.get("page_asked") is not None:
        if page.get("page_asked"):
            said += " Safari loaded the test's page, and the runner did not see it."
            todo.append("The runner's reading of web pages: look at Safari's tree on this version of iOS")
        else:
            said += " Safari did not load the test's page within a minute."
    link = r.step("runner_link")
    if link.get("lacks_direct_tree"):
        said += " The runner asks for every tree as a whole, which has no time limit."
        todo.append("DirectTree: the direct request does not work on this version (a look's notes say why); an app that hangs blocks the runner until it does")
    if link.get("lacks_tree_limit"):
        said += " Its time limit for a tree may not hold."
        todo.append("DirectTree: the time limit has another name on this version (a look's notes say which side has which)")
    if link.get("lacks_answer_limit"):
        todo.append("XCTestHabits: a question about one element can take 30 s; its limit has another name on this version")
    if elements > 1500 or characters > 60000 or cut:
        todo.append("Shorten trees like this before the prompt (core/jarvis-observe)")
    return change(said, *todo) if todo else keep(said)


@question(34, "A very deep screen")
def deep_screen(r):
    step = r.step("odd_screens")
    levels, seen = step.need("deep_levels", "deep_seen")
    after = "" if step.get("sees_after") is not False else " After it the runner saw nothing any more, on any screen."
    if seen >= levels and not after:
        return keep("%d levels are read in %s, in %d requests." % (levels, ms(step.number("deep_ms") or 0), step.number("deep_requests") or 1))
    found = "It cannot be read at all" if not seen else "Only the first %d levels are there" % seen
    return change("%s (%d levels, %s).%s" % (found, levels, ms(step.number("deep_ms") or 0), after),
                  "BoundedReader reads 56 levels at a time and goes on from there: find out what this version of iOS does with its requests")


@question(11, "Locking and unlocking")
def lock(r):
    step = r.step("lock")
    goes_on = step.need("goes_on")
    says, notification, screen = step.number("says_locked_s"), step.number("notification_s"), step.number("lock_screen_s")
    said = "The runner says \"locked\" after %s, iOS's notification comes after %s, the lock screen is seen after %s." % tuple(
        "%.1f s" % value if value is not None else "never" for value in (says, notification, screen))
    todo = []
    if notification is not None and (screen is None or screen > 12):
        todo.append("LockJudge: the notification alone counts for 12 s; the lock screen is seen later than that")
    if goes_on:
        said += " It goes on %.0f s after unlocking." % (step.number("goes_on_after_s") or 0)
    elif step.get("permission_gone"):
        said += " After unlocking the runner is there, and iOS lets it see nothing any more."
        todo.append("Every lock ends the runner's work until it is started again (\"Stopped by iOS\"): long tasks need an iPhone that stays "
                    "unlocked, and docs/INSTALL.md has to say so")
    else:
        said += " After unlocking the runner is gone."
        todo.append("RunnerReadiness: say after a lock that the runner has to be started again; long tasks need an iPhone that stays unlocked")
    return change(said, *todo) if todo else keep(said)


@question(12, "Naming the app in front")
def naming(r):
    by = r.step("page").need("named_by")
    if by == "framework":
        return keep("The test framework names it, also an app Jarvis did not open.")
    return change("Not by the test framework (%s)." % str(by).replace("_", " "),
                  "FrontProcess.swift: the private way does not work on this version; until it does, an app that is not in the list asks at every step")


@question(13, "Heat, and speed after ten minutes")
def heat(r):
    step = r.step("work")
    speeds = step.numbers("speed")
    if len(speeds) < 5:
        raise Unanswered(step.why_not())
    left = speeds[-1] / speeds[0] if speeds[0] else 0
    serious = step.number("serious_after_s")
    said = "At 30 s of processor time a minute %.0f %% of the speed is left after ten minutes; " % (left * 100)
    said += "heat \"serious\" after %.0f s" % serious if serious is not None else "the heat never was \"serious\""
    before, after = step.number("battery_before"), step.number("battery_after")
    if before is not None and after is not None and not step.get("charging"):
        said += "; %.0f %% of the battery" % ((before - after) * 100)
    if step.get("disturbed"):
        said += "; disturbed %d times" % step.get("disturbed")
    todo = []
    if left < 0.75:
        todo.append("Plan step times with %.0f %% of the cool speed, not 75 %%" % (left * 100))
    if serious is not None:
        todo.append("core/jarvis-llm/src/types.rs, CpuLimit::STRICT: cpu_ms from 30,000 to 20,000")
    return change(said + ".", *todo) if todo else keep(said + ".")


@question(14, "The chip's instructions")
def chip(r):
    step = r.step("chip")
    has = {name: step.need(name) for name in ("dotprod", "i8mm", "sme", "sme2")}
    said = "%s cores and %s small ones; %s." % (step.get("fast_cores"), step.get("small_cores"),
                                                ", ".join("%s %s" % (name, "yes" if there else "no") for name, there in has.items()))
    todo = ["core/jarvis-ffi/scripts/build-xcframework.sh: phone_arch without %s, or this iPhone runs no model" % name
            for name in ("dotprod", "i8mm") if not has[name]]
    if step.get("engine") is False:
        todo.append("This build has no engine: build it with JARVIS_LLM=1 (core/jarvis-ffi/scripts/build-xcframework.sh) and repeat the test with a model")
    front = r.step("speed_front")
    without = [name for name, reading in (("Accelerate", "engine_accelerate"), ("dotprod", "engine_dotprod"), ("i8mm", "engine_i8mm")) if front.get(reading) is False]
    if without:
        todo.append("The engine on the iPhone was built without %s, which makes it several times slower: build-xcframework.sh" % " and ".join(without))
    elif front.get("engine_accelerate"):
        said += " The engine uses them, and Accelerate."
    if front.get("engine_gpu"):
        todo.append("The engine found a graphics chip, which iOS refuses behind another app: build it without Metal (build-xcframework.sh)")
    if has["sme2"]:
        said += " Its matrix unit is %s bits wide; Accelerate uses it by itself." % step.get("sme_bits")
    if step.get("gpu_behind"):
        said += " iOS would lend an app the graphics chip behind another one (with an entitlement of Apple's, docs/research/iphone/continued-task.md)."
    return change(said, *todo) if todo else keep(said)


@question(15, "Live Activity from behind another app")
def activity(r):
    step = r.step("home")
    state = step.need("activity")
    place = ""
    if len(step.numbers("activity_frame")) == 4:
        place = " On the Home Screen it is a %s at %d, %d, %d by %d points." % (str(step.get("activity_role")).replace("_", " "), *step.numbers("activity_frame"))
    if state == "seen" and step.number("updates_seen") == step.number("updates"):
        return change("All %d updates arrived, after %s.%s" % (step.number("updates"), ms(step.number("seen_after_ms") or 0), place),
                      "RunActivityController: the step count can be relied on; docs/ARCHITECTURE.md says that nothing depends on it")
    if state == "seen":
        return keep("%d of %d updates arrived.%s" % (step.number("updates_seen"), step.number("updates"), place), "Nothing may depend on it")
    if state == "not_seen":
        return keep("No update was seen: iOS drops them, or the runner cannot read the Dynamic Island.", "Look at the lock screen once by hand")
    raise Unanswered("the Live Activity could not start (%s)" % str(state).replace("_", " "))


@question(16, "Apple's own model")
def apple(r):
    front, behind = r.step("apple_front"), r.step("apple_behind")
    state = front.need("state")
    if state != "available":
        return keep("Not there: %s." % str(state).replace("_", " "))
    said = "It is there and answers in %s." % ms(front.number("ms")) if front.get("answer") == "answered" else "It is there; the first question: %s." % front.get("answer")
    answered = behind.number("answered")
    if answered is None:
        return keep(said + " Behind another app: %s." % behind.why_not())
    if behind.get("stopped_by") == "nothing":
        return change(said + " Behind another app it answered %d of %d." % (answered, behind.number("asked_at_most")),
                      "ModelView and docs/ARCHITECTURE.md: no limit was met within %d requests" % answered)
    said += " Behind another app it stopped after %d answers (%s)." % (answered, str(behind.get("stopped_by")).replace("_", " "))
    if answered <= 1:
        return change(said, "ModelView: Apple's model cannot do a task behind other apps at all; do not offer it for tasks")
    return keep(said, "docs/ARCHITECTURE.md says \"about a dozen\"")


@question(17, "The runner's taps keep the iPhone from locking")
def stays_awake(r):
    step = r.step("work")
    awake = step.need("still_unlocked")
    if awake:
        return keep("Yes, for ten minutes. (Says nothing when Auto-Lock is \"Never\".)")
    return change("No: it was locked after ten minutes.", "Away mode and long tasks: Auto-Lock \"Never\" is a condition, or the runner presses a key every 10 s")


@question(18, "Silent audio comes back by itself after an interruption")
def sound_again(r):
    step = r.step("sound_again")
    if step.need("plays_again"):
        return keep("Yes, after %.0f s, from behind another app." % (step.number("back_after_s") or 0))
    return change("No: error %s." % step.get("code"), "KeepAlive: the runner has to bring Jarvis to the front to get the sound back")


@question(35, "Waits end in time behind another app")
def waits(r):
    short, long = r.step("work").need("sleep_1s_late_ms", "sleep_10s_late_ms")
    said = "Beside ten minutes of work a wait of 1 s ended at most %s late, one of 10 s %s." % (ms(short), ms(long))
    if short > 2000 or long > 5000:
        if r.totals.number("gaps"):
            said += " (iOS had stopped Jarvis at some time, which makes every wait late: see Q3.)"
        return change(said, "One Dispatch timer behind the beat and the time limits: KeepAlive, SessionDriver, IORace "
                      "(docs/reviews/2026-12-24/behind-another-app.md, BG-9)")
    return keep(said)


@question(19, "To the front and back again")
def front_and_back(r):
    step = r.step("there_and_back")
    there, back = step.need("to_jarvis_ms", "back_ms")
    if not there or not back:
        raise Unanswered(step.why_not())
    total = statistics.median(there) + statistics.median(back)
    said = "%s there, %s back." % (ms(statistics.median(there)), ms(statistics.median(back)))
    if total < 3000:
        return change(said, "Worth building: long prompts in front, on the graphics chip (docs/spikes/S2-inference.md, option C)")
    return keep(said, "Too slow to think in front")


@question(20, "Notification banners")
def banner(r):
    step = r.step("banner")
    if not step.need("seen"):
        return change("The runner does not see one.", "BannerCover.identifier: find the banner's name on this version before anything is tapped")
    if step.get("held_back") is False:
        return change("The runner sees one, and taps all the same.", "BannerGate: the tap has to wait")
    return keep("The runner sees one and holds its taps back." if step.get("held_back") else "The runner sees one.")


@question(21, "Something of iOS's in the way")
def in_the_way(r):
    covered = {name: step.number("covered_s") for name, step in r.steps.items() if step.number("covered_s")}
    if r.step("runner_link").get("question_up"):
        covered["runner_link"] = covered.get("runner_link") or 0
    if covered:
        return change("Something covered Jarvis: %s." % ", ".join("%s for %.0f s" % (name, seconds) for name, seconds in covered.items()),
                      "Find out what it was and bring it up during the setup, not in the middle of a task")
    if r.step("runner_link").state != "done":
        raise Unanswered(r.step("runner_link").why_not())
    return keep("Nothing covered Jarvis, no question about the local network.")


@question(22, "What signing did to the app")
def signing(r):
    step = r.step("phone")
    form = step.need("id_form")
    said = "Bundle id %s, %s days left, Keychain %s, extension %s." % (
        str(form).replace("_", " "), step.get("days_left"), "works" if step.get("keychain") else "does not work",
        "there" if step.get("extension") else "missing")
    todo = []
    if form == "other":
        todo.append("docs/INSTALL.md: the tool changed the bundle id; name the setting that leaves it alone")
    if step.get("keychain") is False:
        todo.append("The runner's key cannot be kept: every start of Jarvis needs a start of the runner (KeychainSecretStore)")
    if step.get("extension") is False:
        todo.append("docs/INSTALL.md: the extension was taken out (no Live Activity); name the setting that keeps it")
    return change(said, *todo) if todo else keep(said)


@question(23, "A dark screen while Jarvis works")
def dark(r):
    step = r.step("dark")
    if step.need("stays_dark"):
        return keep("It stays dark with another app in front.")
    return change("The brightness comes back up (%s)." % step.get("brightness"), "Away mode: dark only while Jarvis waits; say so in AwayModeCopy")


@question(24, "Jarvis learns why iOS ended it")
def why_ended(r):
    ended = [step for step in r.steps.values() if step.state == "ended"]
    if not ended:
        raise Unanswered("iOS did not end Jarvis in this test")
    known = [step for step in ended if step.ending.get("bySystem")]
    said = "; ".join("%s: %s by Jarvis's notes, %s by iOS" % (step.name, step.ending.get("byPulse"), step.ending.get("bySystem") or "nothing yet") for step in ended)
    if not known:
        raise Unanswered(said + ". iOS says it a day later: open Jarvis then and send the report again")
    if any(step.ending["bySystem"] != step.ending.get("byPulse") for step in known):
        return change(said + ".", "PhoneTestEnding: iOS's word counts; look at what the notes got wrong")
    return keep(said + ".")


@question(25, "The limit and the runner")
def runner_limit(r):
    costs = [r.step(name).number("runner_busy_ms") for name in ("settings", "home", "page") if r.step(name).number("runner_busy_ms") is not None]
    link, busy = r.step("runner_link"), r.step("runner_busy")
    percent, seconds = link.number("runner_limit_percent"), link.number("runner_limit_over_s")
    said = []
    if percent and seconds:
        said.append("it may use %d %% over %d s, says iOS" % (percent, seconds))
    if link.number("runner_free_mb") is not None:
        said.append("it could still have %s of memory" % mb(link.number("runner_free_mb")))
    # 30 s in any 60, as for the engine: iOS ends a process at 48.
    reads = 30000 / max(costs) if costs and max(costs) else None
    step = r.step("work").number("runner_step_ms")
    if reads:
        said.append("a look costs it up to %s of processor time, so %d a minute are safe" % (ms(max(costs)), reads))
    if step:
        said.append("a look and a touch cost %s, so %d such steps a minute are" % (ms(step), 30000 / step))
    if busy.get("ended"):
        said.append("reading without a pause ended it after %.0f s" % (busy.number("lasted_s") or 0))
    elif busy.number("lasted_s"):
        said.append("it read for %.0f s without a pause and lived (%s of a processor)" % (busy.number("lasted_s"), busy.get("share")))
    if not said:
        raise Unanswered(busy.why_not())
    text = "; ".join(said)
    text = text[0].upper() + text[1:] + "."
    if busy.get("ended") or (reads and reads < 30) or (step and 30000 / step < 10):
        return change(text, "Hold the runner to 30 s of its processor time in any 60: pause between looks, and a picture only when somebody asked for one")
    return keep(text)


@question(30, "iOS tells apps that the screen is being read")
def captured(r):
    if r.step("runner_link").need("captured"):
        return change("Yes: the screen counts as recorded while the runner reads it.", "docs/INSTALL.md: apps that hide their content from recordings hide it from Jarvis")
    return keep("No.")


@question(26, "A night")
def night(r):
    step = r.step("night")
    hours, gaps, silences = step.need("hours", "gaps", "silences")
    said = "%.1f hours, %d gaps, the runner was silent %d times" % (hours, gaps, silences)
    if step.number("silent_after_h") is not None:
        said += ", first after %.1f hours" % step.number("silent_after_h")
    notes = []
    if step.number("gone_after_h") is not None:
        said += "; after %.1f hours iOS let it see nothing any more" % step.number("gone_after_h")
        notes.append("After a night the runner has to be started again: say so where the owner plans a workflow for the night")
    rested, saw = step.number("rested_h"), step.get("saw_after_rest")
    if rested is not None and saw is not None:
        said += "; %.1f hours without use before that" % rested if not saw else "; it saw the screen after %.1f hours without use" % rested
    before, after = step.number("battery_before"), step.number("battery_after")
    if before is not None and after is not None:
        said += "; battery %.0f %% to %.0f %%" % (before * 100, after * 100)
    if hours >= 7.5 and not gaps and not silences and not step.number("blind"):
        return change(said + ".", "Listening, Away mode and workflows at night may be promised, on the charger")
    return keep(said + ".", "Nothing is promised for the night", *notes)


# ---- printing

def answer(report):
    results = {CHANGE: [], KEEP: [], OPEN: []}
    for number, title, ask in QUESTIONS:
        try:
            kind, found, lines = ask(report)
        except Unanswered as why:
            kind, found, lines = OPEN, str(why)[:1].upper() + str(why)[1:] + ".", ()
        results[kind].append((number, title, found.replace("..", "."), lines))
    return results


def show(report, everything=False):
    phone = report.step("phone")
    commit = phone.get("commit")
    print("Phone test of %s on %s with iOS %s, Jarvis %s%s%s" % (
        report.started, phone.get("model") or "an iPhone", phone.get("ios") or "?", phone.get("jarvis") or "?",
        " (commit %s)" % commit if commit else "", "" if report.finished else " (not finished)"))
    if phone.get("debugger"):
        print("Xcode was attached: iOS's limits are off then. The answers to 3, 4, 5, 25 and 27 mean nothing.")
    if phone.get("release") is False:
        print("This was a build for debugging: Jarvis's own Swift code is slow in it. Repeat the times of Q9, Q10 and Q19 with a release build.")
    results = answer(report)
    for kind in (CHANGE, KEEP, OPEN):
        if not results[kind]:
            continue
        print("\n%s (%d)" % (kind, len(results[kind])))
        if kind == OPEN and not everything:
            print("  " + ", ".join("Q%d" % number for number, *_ in results[kind]) + ": --all says why")
            continue
        for number, title, found, lines in results[kind]:
            print("  Q%-3d %s: %s" % (number, title, found))
            for todo in lines:
                print("       %s %s" % ("->" if kind == CHANGE else "  ", todo))


def main(arguments):
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("report")
    parser.add_argument("--all", action="store_true", help="also say why a question has no answer")
    options = parser.parse_args(arguments)
    try:
        if options.report == "-":
            text = sys.stdin.read()
        else:
            with open(options.report, encoding="utf-8", errors="replace") as f:
                text = f.read()
        show(Report(text), options.all)
    except OSError as error:
        print("phone-test-report: %s" % error, file=sys.stderr)
        return 2
    except Unusable as why:
        print("This report cannot be used: %s." % why, file=sys.stderr)
        return 2
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
