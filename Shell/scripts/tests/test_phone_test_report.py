#!/usr/bin/env python3
"""phone-test-report.py on the example a test of JarvisKit writes (phone-test-example.txt,
PhoneTestPartsTests), and on that example with one thing changed at a time; and
phone-test-report.sh, which fetches the report from an iPhone, against fake Mac tools:

    python3 Shell/scripts/tests/test_phone_test_report.py
"""
import importlib.util
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
READER = os.path.join(os.path.dirname(HERE), "phone-test-report.py")
EXAMPLE = os.path.join(HERE, "phone-test-example.txt")
TABLE = os.path.join(HERE, "..", "..", "..", "docs", "PHONE-TEST.md")

spec = importlib.util.spec_from_file_location("phone_test_report", READER)
reader = importlib.util.module_from_spec(spec)
spec.loader.exec_module(reader)

with open(EXAMPLE, encoding="utf-8") as example:
    TEXT = example.read()


def changed(steps=None, totals=None, **head):
    """The example with other values: `steps` maps a step to its values, or to its whole line when
    that says how the step ended."""
    before, _, rest = TEXT.partition(reader.MARK)
    lines = [json.loads(line) for line in rest.split("\n") if line]
    lines[0].update(head)
    lines[0]["totals"].update(totals or {})
    for name, new in (steps or {}).items():
        line = next((line for line in lines if line.get("step") == name), None)
        if line is None:
            line = {"step": name, "state": "done", "values": {}}
            lines.insert(-1, line)
            lines[-1]["end"] += 1
        if new.get("state") in ("done", "ended", "skipped", "missing"):
            line.clear()
            line.update({"step": name, "values": {}}, **new)
        else:
            line["values"].update(new)
    return before + reader.MARK + "\n" + "\n".join(json.dumps(line) for line in lines)


def answers(text):
    """Question number -> (CHANGE, KEEP or NOT ANSWERED, what was found and what to do)."""
    found = {}
    for kind, entries in reader.answer(reader.Report(text)).items():
        for number, _, said, lines in entries:
            found[number] = (kind, " ".join([said, *lines]))
    return found


class Answers(unittest.TestCase):
    def check(self, number, kind, *parts, **change):
        got, said = answers(changed(**change) if change else TEXT)[number]
        self.assertEqual(got, kind, said)
        for part in parts:
            self.assertIn(part, said)

    def test_every_question_of_the_table_has_a_rule_and_the_other_way_round(self):
        with open(TABLE, encoding="utf-8") as f:
            asked = [int(n) for n in re.findall(r"^\| Q(\d+) \|", f.read(), re.M)]
        self.assertEqual(sorted(asked), sorted(number for number, *_ in reader.QUESTIONS))
        self.assertEqual(asked, [number for number, *_ in reader.QUESTIONS], "the reader keeps the table's order")

    def test_the_example_answers_everything_that_was_ticked(self):
        found = answers(TEXT)
        # No model is installed on the example's iPhone.
        self.assertEqual([n for n, (kind, _) in found.items() if kind == reader.OPEN], [31, 32, 26])
        for number, (_, said) in found.items():
            self.assertNotIn("None", said, "Q%d" % number)

    def test_the_runner(self):
        self.check(1, reader.KEEP, "Yes")
        self.check(1, reader.CHANGE, "start_through_xcode", steps={"runner_start": {"opened_by": "owner"}})
        self.check(1, reader.CHANGE, "start_wait from 120 to 180", steps={"runner_start": {"runner_ready_s": 110, "jarvis_open_s": 10}})
        self.check(1, reader.OPEN, "left it out", steps={"runner_start": {"state": "skipped", "problem": "left_out"}})
        self.check(2, reader.KEEP, "lost 0 times")
        self.check(2, reader.CHANGE, "silent audio of its own", totals={"runner_losses": 1})
        self.check(2, reader.KEEP, "lock explains one", totals={"runner_losses": 1}, steps={"lock": {"goes_on": False}})
        self.check(2, reader.OPEN, totals={"runner_minutes": 0})
        self.check(2, reader.CHANGE, "in the step work", "developer services", steps={"work": {"permission_gone": True}})
        self.check(2, reader.KEEP, steps={"lock": {"permission_gone": True, "goes_on": False}})
        self.check(12, reader.KEEP)
        self.check(12, reader.CHANGE, "known apps", "FrontProcess", steps={"page": {"named_by": "known_apps"}})
        self.check(25, reader.KEEP, "80 % over 60 s, says iOS", "3,300 MB of memory", "so 200 a minute")
        self.check(25, reader.CHANGE, "so 20 a minute", "30 s of its processor time", steps={"settings": {"runner_busy_ms": 1500}})
        self.check(25, reader.CHANGE, "so 7 such steps", "30 s of its processor time", steps={"work": {"runner_step_ms": 4000}})
        self.check(25, reader.CHANGE, "ended it after 61 s", "pause between looks", steps={"runner_busy": {"ended": True, "lasted_s": 61, "reads": 60}})
        self.check(25, reader.KEEP, "lived", steps={"runner_busy": {"ended": False, "lasted_s": 120, "reads": 300, "share": 0.4}})

    def test_running_behind_another_app(self):
        self.check(3, reader.KEEP, "no gap")
        self.check(3, reader.CHANGE, "2 gaps", "hold Jarvis awake", totals={"gaps": 2, "longest_gap_s": 41})
        self.check(3, reader.CHANGE, "does not even start", "error 561", steps={"sound": {"plays": False, "code": 561}})
        self.check(3, reader.OPEN, totals={"behind_s": 100})
        self.check(18, reader.KEEP, "after 2 s")
        self.check(18, reader.CHANGE, "error 560557684", steps={"sound_again": {"plays_again": False, "back_after_s": "none", "code": 560557684}})
        self.check(17, reader.CHANGE, "Auto-Lock", steps={"work": {"still_unlocked": False}})
        self.check(35, reader.KEEP, "4 ms late, one of 10 s 21 ms")
        self.check(35, reader.CHANGE, "32.0 s", "One Dispatch timer", steps={"work": {"sleep_10s_late_ms": 32000}})
        self.check(35, reader.CHANGE, "see Q3", steps={"work": {"sleep_1s_late_ms": 9000}}, totals={"gaps": 1, "longest_gap_s": 9})
        self.check(23, reader.CHANGE, "AwayModeCopy", steps={"dark": {"stays_dark": False, "brightness": 0.4}})

    def test_the_processor_limit(self):
        ended = {"state": "ended", "ending": {"afterSeconds": 100, "byPulse": "processor", "processor60": 47}, "values": {"began_after_s": 58}}
        together = {"limit_two": ended, "limit_new": {"state": "skipped", "problem": "not_needed"},
                    "limit_one": {"state": "skipped", "problem": "not_needed"}}
        # As expected: every thread by itself.
        self.check(4, reader.CHANGE, "Per thread", "scope from App to Thread")
        self.check(5, reader.KEEP, "80 % over 60 s", "One busy thread ended Jarvis after 48 s")
        self.check(27, reader.CHANGE, "30 s for every call", "calls.rs")
        # All together.
        self.check(4, reader.KEEP, "after 42 s", "for the whole app", steps=together)
        self.check(5, reader.KEEP, "ended for it", steps=together)
        self.check(27, reader.OPEN, "all threads count together", steps=together)
        # One busy thread lived: there was no limit, and the other two steps prove nothing.
        for charging, why in [(True, "once more on battery"), (False, "a setting for developers")]:
            lived = {"limit_one": {"state": "done", "values": {"survived": True, "charging": charging}}}
            self.check(5, reader.KEEP, "The engine's rests stay", why, steps=lived)
            self.check(4, reader.OPEN, "no limit in this run", steps=lived)
            self.check(27, reader.OPEN, "no limit in this run", steps=lived)
        # Another limit; not ticked.
        self.check(5, reader.CHANGE, "cpu_ms 18000, window_ms 60000", steps={"speed_behind": {"limit_percent": 50}})
        self.check(27, reader.KEEP, "one budget for all", steps={"limit_new": ended})
        unticked = {name: {"state": "missing"} for name in ("limit_two", "limit_new", "limit_one")}
        self.check(4, reader.OPEN, "not ticked", steps=unticked)
        self.check(28, reader.CHANGE, "51 %", "on_own_thread", "proc_setthread_cpupercent")
        self.check(28, reader.KEEP, "does not take the call", steps={"chip": {"held_share": "none"}})
        self.check(28, reader.KEEP, "nothing changes", steps={"chip": {"held_share": 0.98}})

    def test_why_jarvis_ended(self):
        self.check(24, reader.KEEP, "limit_one: processor")
        ending = {"afterSeconds": 40, "byPulse": "processor"}
        self.check(24, reader.OPEN, "a day later", steps={"limit_one": {"state": "ended", "ending": ending}})
        self.check(24, reader.CHANGE, "iOS's word counts", steps={"limit_one": {"state": "ended", "ending": dict(ending, bySystem="memory")}})
        self.check(4, reader.OPEN, "ended during", steps={"limit_two": {"state": "ended", "ending": dict(ending, bySystem="memory")}})

    def test_memory_and_speed(self):
        self.check(6, reader.CHANGE, "3,400 MB", "6,144 MB")
        self.check(6, reader.KEEP, "6,144 MB, signed with", steps={"memory": {"limit_mb": 6144, "entitlement": True}, "speed_behind": {"limit_mb": 6144}})
        self.check(6, reader.CHANGE, "has no effect", steps={"memory": {"entitlement": True}})
        self.check(6, reader.CHANGE, "smaller of the two", steps={"speed_behind": {"limit_mb": 2000}})
        self.check(6, reader.KEEP, steps={"memory": {"raised_limit_mb": "none", "entitlement": "unknown"}})
        self.check(6, reader.CHANGE, "4 of its pages", "Sign with", steps={"work": {"page_reads": [900, 5, 5, 5, 5, 4, 4, 4, 4, 4]}})
        self.check(6, reader.CHANGE, "offer a smaller one", steps={"work": {"page_reads": [900, 5, 5, 400, 300, 500, 700, 700, 800, 900]}})
        self.check(32, reader.OPEN, "install one")
        reload = {"state": "done", "values": {"before_mb": 180, "open_mb": [900, 910], "after_mb": [190, 200]}}
        self.check(32, reader.KEEP, "180 MB before, and 200 MB after", "2 times", steps={"reload": reload})
        self.check(32, reader.CHANGE, "keeps its model open", steps={"reload": dict(reload, values={"before_mb": 180, "after_mb": [700, 1215]})})
        self.check(32, reader.CHANGE, "for its memory", "back 3 times", steps={"reload": {
            "state": "ended", "ending": {"byPulse": "memory"}, "values": {"before_mb": 180, "after_mb": [700, 1215, 1700]}}})
        self.check(7, reader.KEEP, "units of the fixed load", "90 % of the speed")
        self.check(7, reader.CHANGE, "PHONE_CHOSEN from 2 to 4", steps={"speed_front": {"rate_4": 300}})
        self.check(7, reader.KEEP, steps={"speed_front": {"rate_4": 300}, "limit_two": {"state": "missing"}})
        self.check(7, reader.CHANGE, "PHONE_CHOSEN from 2 to 1", steps={"speed_front": {"rate_2": 105, "rate_4": 110}})
        self.check(7, reader.CHANGE, "No 4B model", steps={"speed_behind": {"rate_2": 100}})

    def test_the_speed_of_a_model_is_judged_by_a_whole_step(self):
        def model(*rates):
            """Prompt and reply tokens a second with 1, 2 and 4 threads."""
            named = zip((1, 2, 4), rates)
            return {"works_with": "model", **{"%s_%d" % (name, n): rate for n, pair in named for name, rate in zip(("prompt", "reply"), pair)}}

        slow = model((12, 3), (20, 5), (24, 6))
        self.check(7, reader.CHANGE, "103, 62 and 52 s", "about 62 s", "124 s with its rests", "inferTimeout (180 s) to 370 s",
                   steps={"speed_front": slow, "speed_behind": slow})
        # All threads together may work for 30 s in any 60: two busy ones for a quarter of the time.
        together = {"state": "ended", "ending": {"afterSeconds": 100, "byPulse": "processor"}, "values": {"began_after_s": 58}}
        self.check(7, reader.CHANGE, "248 s with its rests", "to 740 s", steps={"speed_front": slow, "speed_behind": slow, "limit_two": together})
        fast = model((180, 9), (200, 15), (210, 18))
        self.check(7, reader.KEEP, "12, 9 and 8 s", "about 9 s", steps={"speed_front": fast, "speed_behind": fast})
        # The prompt gains nothing from a second thread and the reply very little: the total rate,
        # which was 100 and 200 in the example, does not count.
        matrix_unit = model((200, 14), (200, 15), (200, 15))
        self.check(7, reader.CHANGE, "PHONE_CHOSEN from 2 to 1", steps={"speed_front": matrix_unit, "speed_behind": matrix_unit})
        # Behind another app it was not measured: the speed in front is all there is.
        gone = {"state": "skipped", "problem": "no_runner"}
        self.check(7, reader.KEEP, "12, 9 and 8 s", steps={"speed_front": fast, "speed_behind": gone})
        self.check(7, reader.CHANGE, "inferTimeout (180 s) to 370 s", steps={"speed_front": slow, "speed_behind": gone})

    def test_what_the_replies_of_a_model_took_is_printed(self):
        costs = {"replies_2": 4, "new_tokens_2": 2000, "kept_tokens_2": 2400, "reply_tokens_2": 96, "prompt_ms_2": 8000, "reply_ms_2": 12000,
                 "waited_ms_2": 2000, "page_reads_2": 12}
        line = "2 threads: a reply read 500 tokens in 2.0 s and wrote 24 in 3.0 s, rested 0.5 s, waited 3 times for storage."
        self.check(7, reader.KEEP, "In front, " + line, "Behind another app, " + line, steps={"speed_front": costs, "speed_behind": costs})
        # A phone without a model has none of these, and a report from before does not have them.
        self.assertNotIn("a reply read", answers(TEXT)[7][1])

    def test_heat_and_the_chip(self):
        self.check(13, reader.KEEP, "100 % of the speed")
        self.check(13, reader.CHANGE, "60 % of the cool speed", "from 30,000 to 20,000",
                   steps={"work": {"speed": [100, 90, 80, 75, 70, 65, 62, 61, 60, 60], "serious_after_s": 400}})
        self.check(31, reader.OPEN, "install one")
        alone = {"works_with": "model", "engine_60": 31.2, "engine_rested_s": 90, "engine_alone_s": 120}
        self.check(31, reader.KEEP, "at most 31 processor seconds", "75 % of the time", steps={"work": alone})
        self.check(31, reader.CHANGE, "pace.rs", steps={"work": dict(alone, engine_60=41, engine_alone_s=20)})
        self.check(31, reader.CHANGE, "no task until", steps={"work": {"state": "ended", "ending": {"byPulse": "processor"}, "values": {"works_with": "model"}}})
        self.check(14, reader.KEEP, "512 bits wide")
        self.check(14, reader.KEEP, "graphics chip behind", steps={"chip": {"gpu_behind": True}})
        self.check(14, reader.CHANGE, "JARVIS_LLM=1", steps={"chip": {"engine": False}})
        self.check(14, reader.CHANGE, "phone_arch without i8mm", steps={"chip": {"i8mm": False}})
        built = {"engine_dotprod": True, "engine_i8mm": True, "engine_accelerate": True}
        self.check(14, reader.KEEP, "and Accelerate", steps={"speed_front": built})
        self.check(14, reader.CHANGE, "without Metal", steps={"speed_front": dict(built, engine_gpu=True)})
        self.check(14, reader.CHANGE, "built without Accelerate", steps={"speed_front": dict(built, engine_accelerate=False)})

    def test_touching_typing_reading(self):
        self.check(8, reader.KEEP, "0 of 200")
        self.check(8, reader.CHANGE, "3 of 200", "the first character alone", steps={"typing": {"missing": [0, 3, 0, 0, 0]}})
        self.check(8, reader.CHANGE, "the visible keys", steps={"settings": {"extra": 1}})
        self.check(8, reader.CHANGE, "120 ms a character", "from 150 to 100", steps={"typing": {"took_ms": [4000, 4800, 4100]}})
        self.check(9, reader.KEEP, "9 of 9")
        self.check(9, reader.CHANGE, "7.0 points", steps={"taps": {"off_max": 7}})
        self.check(9, reader.CHANGE, "holds a tap back", steps={"taps": {"took_max_ms": 2600}})
        self.check(9, reader.CHANGE, "8 of 9", "0.2 s", steps={"taps": {"landed": 8}})
        self.check(33, reader.KEEP, "left all 3 alone")
        self.check(33, reader.CHANGE, "in 2 of 3", "leaveAlertsAlone", steps={"odd_screens": {"alerts_answered": 2}})
        self.check(33, reader.CHANGE, "in 0 of 3", "has no switch", steps={"runner_link": {"lacks_alert_switch": True}})
        self.check(33, reader.OPEN, "No alert came up", steps={"odd_screens": {"alerts_shown": 0}})
        self.check(34, reader.KEEP, "90 levels are read in 260 ms, in 3 requests")
        self.check(34, reader.CHANGE, "cannot be read at all", "BoundedReader", steps={"odd_screens": {"deep_seen": 0}})
        self.check(34, reader.CHANGE, "Only the first 60 levels", steps={"odd_screens": {"deep_seen": 60}})
        self.check(34, reader.CHANGE, "saw nothing any more", steps={"odd_screens": {"sees_after": False}})
        self.check(29, reader.KEEP, "3 of 3", "2 of 2", "4 of 4")
        self.check(29, reader.CHANGE, "up to 3 s before the first touch", steps={"there_and_back": {"first_taps_landed": 1}})
        self.check(29, reader.CHANGE, "until nothing moves", steps={"taps": {"moving_ms": []}})
        self.check(29, reader.CHANGE, "until nothing moves", steps={"taps": {"moving_ms": [180, 5000]}})
        self.check(29, reader.CHANGE, "cannot switch off", steps={"runner_link": {"lacks_idle_switch": True}})
        self.check(29, reader.CHANGE, "press again", steps={"home": {"home_came": 3}})
        self.check(10, reader.KEEP, "Settings 420 ms", "Opening them took 180 ms")
        self.check(10, reader.CHANGE, "actTimeout from 20 s to 28 s", steps={"page": {"open_ms": 11000}})
        self.check(10, reader.CHANGE, "to 25 s", steps={"home": {"read_ms": [900, 10000]}})
        self.check(10, reader.CHANGE, "did not see it", steps={"page": {"page_seen": False, "page_asked": True, "read_ms": []}})
        self.check(10, reader.KEEP, "did not load", steps={"page": {"page_seen": False, "page_asked": False, "read_ms": []}})
        self.check(10, reader.CHANGE, "no time limit", "DirectTree", steps={"runner_link": {"lacks_direct_tree": True}})
        self.check(10, reader.CHANGE, "may not hold", "DirectTree", steps={"runner_link": {"lacks_tree_limit": True}})
        self.check(10, reader.CHANGE, "can take 30 s", steps={"runner_link": {"lacks_answer_limit": True}})
        self.check(10, reader.CHANGE, "Shorten", steps={"settings": {"elements": 1600}})
        self.check(20, reader.CHANGE, "BannerCover.identifier", steps={"banner": {"seen": False}})
        self.check(20, reader.CHANGE, "BannerGate", steps={"banner": {"held_back": False}})
        self.check(19, reader.CHANGE, "Worth building")
        self.check(19, reader.KEEP, "Too slow", steps={"there_and_back": {"to_jarvis_ms": [2000], "back_ms": [1500]}})

    def test_lock_live_activity_apple_and_the_installation(self):
        self.check(11, reader.KEEP, "It goes on")
        self.check(11, reader.CHANGE, "the runner is gone", steps={"lock": {"goes_on": False, "goes_on_after_s": "none"}})
        self.check(11, reader.CHANGE, "see nothing any more", "stays unlocked", steps={"lock": {"goes_on": False, "permission_gone": True}})
        self.check(11, reader.CHANGE, "LockJudge", steps={"lock": {"lock_screen_s": 15}})
        self.check(15, reader.CHANGE, "All 6 updates", "a static text at 300, 14, 40 by 37 points")
        self.check(15, reader.KEEP, "No update was seen", steps={"home": {"activity": "not_seen", "updates_seen": 0}})
        self.check(15, reader.OPEN, "not allowed", steps={"home": {"activity": "not_allowed"}})
        self.check(16, reader.KEEP, "stopped after 7 answers (rate limited)")
        self.check(16, reader.KEEP, "switched off", steps={"apple_front": {"state": "switched_off"}})
        self.check(16, reader.CHANGE, "no limit was met within 15", steps={"apple_behind": {"answered": 15, "stopped_by": "nothing"}})
        self.check(16, reader.CHANGE, "do not offer it", steps={"apple_behind": {"answered": 0}})
        self.check(21, reader.KEEP)
        self.check(21, reader.CHANGE, "typing for 4 s", steps={"typing": {"covered_s": 4}})
        self.check(21, reader.CHANGE, "runner_link", steps={"runner_link": {"question_up": True}})
        self.check(22, reader.CHANGE, "extension was taken out")
        self.check(22, reader.KEEP, steps={"phone": {"extension": True}})
        self.check(22, reader.CHANGE, "leaves it alone", "cannot be kept", steps={"phone": {"id_form": "other", "keychain": False}})
        self.check(30, reader.CHANGE, "recordings", steps={"runner_link": {"captured": True}})
        self.check(26, reader.CHANGE, "may be promised", steps={"night": {"hours": 8, "gaps": 0, "silences": 0, "silent_after_h": "none"}})
        self.check(26, reader.KEEP, "first after 3.0 hours", steps={"night": {"hours": 8, "gaps": 1, "silences": 9, "silent_after_h": 3}})
        rested = {"hours": 8, "gaps": 0, "silences": 0, "silent_after_h": "none", "blind": 0, "gone_after_h": "none", "rested_h": 2.5, "saw_after_rest": True}
        self.check(26, reader.CHANGE, "saw the screen after 2.5 hours without use", steps={"night": rested})
        self.check(26, reader.KEEP, "after 5.5 hours iOS let it see nothing any more; 2.5 hours without use before that", "started again",
                   steps={"night": dict(rested, blind=150, gone_after_h=5.5, saw_after_rest=False)})


class Reading(unittest.TestCase):
    def read(self, text, *options):
        with tempfile.TemporaryDirectory() as folder:
            path = os.path.join(folder, "report.txt")
            with open(path, "w", encoding="utf-8") as f:
                f.write(text)
            return subprocess.run([sys.executable, READER, *options, path], capture_output=True, text=True, timeout=60, check=False)

    def test_what_it_prints(self):
        done = self.read(TEXT)
        self.assertEqual((done.returncode, done.stderr), (0, ""))
        self.assertIn("Phone test of 2026-", done.stdout)
        self.assertIn("Jarvis 0.1.0 (commit 1a2b3c4)\n", done.stdout)
        self.assertLess(done.stdout.index("CHANGE"), done.stdout.index("KEEP"))
        self.assertIn("Q26: --all says why", done.stdout)
        self.assertIn("the step night was not part of this test", self.read(TEXT, "--all").stdout.lower())
        self.assertIn("(not finished)", self.read(changed(finished=False)).stdout)
        self.assertIn("Xcode was attached", self.read(changed(steps={"phone": {"debugger": True}})).stdout)
        self.assertNotIn("build for debugging", done.stdout)
        self.assertIn("a build for debugging", self.read(changed(steps={"phone": {"release": False}})).stdout)
        piped = subprocess.run([sys.executable, READER, "-"], input=TEXT, capture_output=True, text=True, timeout=60, check=False)
        self.assertEqual(piped.stdout, done.stdout)

    def test_a_report_that_a_mail_program_mangled_is_read_all_the_same(self):
        before, mark, rest = TEXT.partition(reader.MARK)
        wrapped = "\n".join(rest[i:i + 70] for i in range(0, len(rest), 70)).replace('"', "\u201d")
        self.assertEqual(self.read(before + mark + wrapped + "\n\nSent from my iPhone\n").stdout, self.read(TEXT).stdout)

    def test_a_report_that_is_not_whole_is_no_report(self):
        lines = TEXT.rstrip("\n").split("\n")
        mark = lines.index(reader.MARK)
        for text, why in [
            ("Hello", "missing"), (reader.MARK + "\n", "nothing under"), ("\n".join(lines[:-1]), "cut off"),
            ("\n".join(lines[:mark + 5] + lines[mark + 8:]), "3 of its"), (TEXT[:-200], "damaged"),
            (changed(quick=True), "short run"), (changed(jarvis_phone_test=2), "another version"),
        ]:
            done = self.read(text)
            self.assertEqual(done.returncode, 2, why)
            self.assertIn(why, done.stderr)
            self.assertEqual(done.stdout, "")
        missing = subprocess.run([sys.executable, READER, "/nonexistent"], capture_output=True, text=True, timeout=60, check=False)
        self.assertEqual(missing.returncode, 2)

    def test_steps_that_were_not_measured_answer_nothing(self):
        nothing = {line["step"]: {"state": "skipped", "problem": "no_runner"}
                   for line in map(json.loads, TEXT.partition(reader.MARK)[2].split()) if "step" in line}
        found = answers(changed(steps=nothing, totals={"runner_minutes": 0, "runner_losses": 0, "gaps": 0, "behind_s": 0, "longest_gap_s": 0}))
        self.assertEqual({kind for kind, _ in found.values()}, {reader.OPEN})


class Fetching(unittest.TestCase):
    ID, UDID = "org.example.helper", "00008150-000A1B2C3D4E001C"

    def setUp(self):
        self.root = tempfile.mkdtemp(prefix="jarvis report ")
        self.addCleanup(shutil.rmtree, self.root)
        self.fake, self.shell = os.path.join(self.root, "fake"), os.path.join(self.root, "Shell")
        scripts = os.path.join(self.shell, "scripts")
        os.makedirs(os.path.join(self.fake, "bin"))
        os.makedirs(os.path.join(scripts, "lib"))
        os.makedirs(os.path.join(self.shell, "Config"))
        for name in ("phone-test-report.sh", "phone-test-report.py", os.path.join("lib", "iphone.py")):
            shutil.copy(os.path.join(os.path.dirname(HERE), name), os.path.join(scripts, name))
        for tool in ("uname", "xcrun"):
            shutil.copy(os.path.join(HERE, "fake_mac.py"), os.path.join(self.fake, "bin", tool))
            os.chmod(os.path.join(self.fake, "bin", tool), 0o755)
        with open(os.path.join(self.shell, "Config", "Local.xcconfig"), "w", encoding="utf-8") as f:
            f.write("JARVIS_BUNDLE_ID = %s\nDEVELOPMENT_TEAM = A1B2C3D4E5\n" % self.ID)

    def phone(self, name="My iPhone", udid=UDID, pairing="paired"):
        return {"hardwareProperties": {"platform": "iOS", "deviceType": "iPhone", "udid": udid},
                "deviceProperties": {"name": name, "osVersionNumber": "27.1", "developerModeStatus": "enabled"},
                "connectionProperties": {"pairingState": pairing, "tunnelState": "disconnected"}}

    def fetch(self, *arguments, devices=None, report=TEXT, app=ID):
        files = {} if report is None else {app: {"Documents/jarvis-phone-test.txt": report}}
        with open(os.path.join(self.fake, "scenario.json"), "w", encoding="utf-8") as f:
            json.dump({"devices": [self.phone()] if devices is None else devices, "files": files}, f)
        path = os.path.join(self.fake, "bin") + ":" + os.path.dirname(sys.executable) + ":/usr/bin:/bin"
        return subprocess.run(["/bin/bash", os.path.join(self.shell, "scripts", "phone-test-report.sh"), *arguments], cwd=self.root,
                              env={"PATH": path, "FAKE_MAC": self.fake, "HOME": self.root}, capture_output=True, text=True, timeout=60, check=False)

    def test_it_fetches_and_reads(self):
        done = self.fetch()
        self.assertEqual((done.returncode, done.stderr), (0, ""))
        self.assertIn("CHANGE", done.stdout)
        with open(os.path.join(self.shell, "build", "phone-test", "report.txt"), encoding="utf-8") as f:
            self.assertEqual(f.read(), TEXT)
        out = os.path.join(self.root, "a folder", "mine.txt")
        done = self.fetch("--out", out, "--all")
        self.assertIn("NOT ANSWERED", done.stdout)
        self.assertTrue(os.path.exists(out))

    def test_every_way_it_stops_says_what_to_do(self):
        for arguments, scenario, why in [
            ((), {"devices": []}, "no iPhone is connected"),
            ((), {"devices": [self.phone(pairing="unpaired")]}, "no iPhone is connected"),
            ((), {"devices": [self.phone(), self.phone("Other", "00008150-0")]}, 'more than one iPhone is connected: "My iPhone" "Other"'),
            (("--device", "Nobody"), {}, 'no iPhone called "Nobody"'),
            ((), {"report": None}, "there is no report to fetch"),
            ((), {"app": "com.example.other"}, "there is no report to fetch"),
        ]:
            done = self.fetch(*arguments, **scenario)
            self.assertEqual((done.returncode, done.stdout), (1, ""), why)
            self.assertIn(why, done.stderr)
            self.assertIn("What to do: ", done.stderr)
        self.assertEqual(self.fetch("--device", "Other", devices=[self.phone(), self.phone("Other", "00008150-0")]).returncode, 0)
        os.remove(os.path.join(self.shell, "Config", "Local.xcconfig"))
        self.assertIn("--bundle-id ID", self.fetch().stderr)
        self.assertEqual(self.fetch("--bundle-id", self.ID).returncode, 0)
        self.assertEqual(self.fetch("--nonsense").returncode, 2)

    def test_an_older_report_never_passes_for_the_new_one(self):
        self.assertEqual(self.fetch().returncode, 0)
        done = self.fetch(report=None)
        self.assertEqual((done.returncode, done.stdout), (1, ""))


if __name__ == "__main__":
    unittest.main()
