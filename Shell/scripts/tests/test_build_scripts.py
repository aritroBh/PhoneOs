#!/usr/bin/env python3
"""Runs the real build scripts (bootstrap.sh, sim-qa.sh and core/jarvis-ffi/scripts) with
stand-ins for cargo, swiftc and the tools of Xcode, on Linux and on a Mac:

    python3 Shell/scripts/tests/test_build_scripts.py

What is checked: a script that is told where to put its results deletes nothing it did not make;
a library of another build is never taken for the one just built; the phone's library has the fast
code for language models; everything runs under the bash 3.2 of macOS (on a Mac the tests use
/bin/bash; elsewhere JARVIS_TEST_BASH names one).

The stand-ins are this file too (`--as TOOL`). A stand-in library is a text file that says which
revision of the core it was built from, and with which options.
"""
import json
import os
import platform
import re
import shutil
import subprocess
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.realpath(__file__))
REPO = os.path.dirname(os.path.dirname(os.path.dirname(HERE)))
SCRIPTS = ["Shell/scripts/bootstrap.sh", "Shell/scripts/sim-qa.sh"] + [
    "core/jarvis-ffi/scripts/" + n for n in ("gen-swift.sh", "swift-smoke.sh", "build-xcframework.sh")]
CMAKE_FILE = "core/jarvis-llm/cmake/jarvis.cmake"
BASH = os.environ.get("JARVIS_TEST_BASH") or ("/bin/bash" if platform.system() == "Darwin" else shutil.which("bash"))


# ---------------------------------------------------------------- the stand-ins
def put(path, text, program=False):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w", encoding="utf-8") as f:
        f.write(text)
    if program:
        os.chmod(path, 0o755)


def read(path):
    with open(path, encoding="utf-8") as f:
        return f.read()


def value(args, name):
    return args[args.index(name) + 1] if name in args else None


def program(tool):
    return f'#!{sys.executable}\nimport os, sys\nos.execv(sys.executable, [sys.executable, "-I", {os.path.realpath(__file__)!r}, "--as", "{tool}"] + sys.argv[1:])\n'


def cargo(args):
    """Puts its output where cargo puts it: the configured folder, and below it a folder for the
    target when one is named or configured. A file that is there and up to date stays."""
    core = os.getcwd()
    target = os.environ.get("CARGO_TARGET_DIR") or os.environ.get("FAKE_TARGET_DIR") or os.path.join(core, "target")
    if args[0] == "metadata":
        print(json.dumps({"packages": [], "target_directory": target, "version": 1}, separators=(",", ":")))
        return
    if args[0] == "clean":
        shutil.rmtree(os.path.join(target, value(args, "--target"), "release/build", value(args, "-p")))
        return
    triple = value(args, "--target") or os.environ.get("FAKE_BUILD_TARGET") or ""
    folder = os.path.join(target, triple, "release" if "--release" in args else "debug")
    library = "core " + read(os.path.join(core, "revision")).strip() + "\n"
    if value(args, "--features") == "jarvis-llm/llama":
        library += llama(os.path.join(folder, "build/llama-cpp-sys-2/0123/out/build/CMakeCache.txt"))
    if "--lib" in args:
        static = "--crate-type" in args
        for extension in ["a"] if static else ["a", "so", "dylib"]:
            put(os.path.join(folder, "libjarvis_core_ffi." + extension), library)
    if "--bin" in args:
        put(os.path.join(folder, value(args, "--bin")), program("bindgen"), program=True)


def llama(cache):
    """llama.cpp's build: what CMake decided the first time stays, whatever is asked later."""
    if not os.path.exists(cache):
        wanted = {k: os.environ[k] for k in ("GGML_METAL", "GGML_CPU_KLEIDIAI", "GGML_CPU_ARM_ARCH") if k in os.environ}
        # The bindings switch it off for Apple; only the file read in between has a later word.
        include = os.environ.get("CMAKE_PROJECT_INCLUDE")
        said = read(include) if include else ""
        wanted["GGML_BLAS"] = "ON" if "set(GGML_BLAS ON" in said else "OFF"
        if "set(GGML_METAL ON" in said:
            wanted["GGML_METAL"] = "ON"
        if "set(JARVIS_VM_ALLOCATE ON" in said:
            wanted["JARVIS_VM_ALLOCATE"] = "ON"
        put(cache, "".join(f"{k}:STRING={v}\n" for k, v in wanted.items()))
    options = dict(line.split(":STRING=") for line in read(cache).splitlines())
    code = []
    if "i8mm" in options.get("GGML_CPU_ARM_ARCH", ""):
        code += ["sdot.4s", "smmla.4s"]
    if options["GGML_BLAS"] == "ON":
        code += ["_cblas_sgemm$NEWLAPACK$ILP64"]
    if options.get("JARVIS_VM_ALLOCATE") == "ON":
        code += ["_vm_deallocate"]
    if options.get("GGML_METAL") != "OFF":
        code += ["_ggml_backend_metal_init"]
    return "".join(f"has {c}\n" for c in code)


def bindgen(args):
    if args[0] == "generate":
        library, out = value(args, "--library"), value(args, "--out-dir")
        names = ["JarvisCore.swift", "JarvisCoreFFI.h", "JarvisCoreFFI.modulemap"]
    else:
        library, out = args[0], args[1]
        names = {"--swift-sources": ["JarvisCore.swift"], "--headers": ["JarvisCoreFFI.h"],
                 "--modulemap": [value(args, "--modulemap-filename")]}[args[2]]
    for name in names:
        put(os.path.join(out, name), read(library))


def swiftc(args):
    if "--version" in args:
        print("Swift version 0 (stand-in)")
        return
    out = value(args, "-o")
    folders = [args[i + 1] for i, a in enumerate(args) if a == "-L"]
    names = [os.path.join(d, "libjarvis_core_ffi." + e) for d in folders for e in ("so", "dylib", "a")]
    library = next((n for n in names if os.path.exists(n)), None)
    if os.path.basename(out) == "jarvis-smoke":
        put(out, f"#!/bin/sh\necho 'smoke ran against: {read(library).strip()}'\n", program=True)
    else:
        put(out, "module\n")
    if "-emit-module-path" in args:
        put(value(args, "-emit-module-path"), "module\n")


def xcodebuild(args):
    if "-version" in args:
        print("Xcode 26.6\nBuild version 1A1")
        return
    if "-create-xcframework" in args:
        library = args[args.index("-library") + 1]
        put(os.path.join(value(args, "-output"), "library.txt"), read(library))
        put(os.path.join(value(args, "-output"), "slices.txt"), " ".join(os.path.basename(os.path.dirname(a)) for a in args if a.endswith(".a")))


def rustup(args):
    print("aarch64-apple-ios\naarch64-apple-ios-sim\naarch64-apple-darwin")


def xcrun(args):
    if args[0] in ("llvm-objdump", "nm"):
        for line in read(args[-1]).splitlines():
            if line.startswith("has "):
                print("0:\t" + line[4:])
        # As the real one does with a library of Rust's: some members hold bitcode of a newer LLVM.
        if args[0] == "nm":
            sys.exit("nm: error: libjarvis_core_ffi.a(compiler_builtins.o): Unknown attribute kind (102)")
    elif args != ["simctl", "list", "runtimes"]:
        sys.exit("no simulator in this test")


def nothing(args):
    pass


# ---------------------------------------------------------------- the checkout they run in
class Scripts(unittest.TestCase):
    def setUp(self):
        self.top = os.path.realpath(tempfile.mkdtemp(prefix="jarvis-scripts-"))
        self.addCleanup(shutil.rmtree, self.top)
        self.repo, self.tools = os.path.join(self.top, "repo"), os.path.join(self.top, "tools")
        for script in SCRIPTS + [CMAKE_FILE]:
            to = os.path.join(self.repo, script)
            os.makedirs(os.path.dirname(to), exist_ok=True)
            shutil.copy2(os.path.join(REPO, script), to)
        self.core, self.shell = os.path.join(self.repo, "core"), os.path.join(self.repo, "Shell")
        put(self.core + "/Cargo.toml", 'version = "0"\n')
        put(self.core + "/jarvis-ffi/Cargo.toml", "")
        put(self.core + "/jarvis-ffi/swift-smoke/main.swift", "")
        self.revision("one")
        for tool in ("cargo", "swiftc", "xcodebuild", "xcrun", "rustup"):
            put(os.path.join(self.tools, tool), program(tool), program=True)
        for tool in ("xcodegen", "sw_vers", "lipo", "plutil", "cmake", "xcode-select"):
            put(os.path.join(self.tools, tool), program("nothing"), program=True)
        os.symlink(BASH, os.path.join(self.tools, "bash"))
        self.system("Linux")

    def revision(self, name):
        put(self.core + "/revision", name)

    def system(self, name):
        put(os.path.join(self.tools, "uname"), f"#!/bin/sh\necho {name}\n", program=True)

    def run_script(self, script, *args, **env):
        base = {k: v for k, v in os.environ.items() if not k.startswith(("CARGO", "JARVIS", "GITHUB", "FAKE"))}
        base.update(env, PATH=self.tools + os.pathsep + os.environ["PATH"], SWIFTC=os.path.join(self.tools, "swiftc"))
        done = subprocess.run([os.path.join(self.repo, script), *args], cwd=self.repo, env=base, text=True,
                              stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120)
        return done.returncode, done.stdout

    def good(self, script, *args, **env):
        code, out = self.run_script(script, *args, **env)
        self.assertEqual(code, 0, out)
        return out

    def owners(self, *names):
        """A folder of the owner with files no script made."""
        folder = os.path.join(self.top, "owner")
        for name in names:
            put(os.path.join(folder, name), "mine")
        return folder

    def kept(self, folder, *names):
        for name in names:
            self.assertTrue(os.path.exists(os.path.join(folder, name)), f"{name} was deleted")


class Deleting(Scripts):
    """FFI-2: a script that is told where to put its results replaces only its own files."""

    def test_gen_swift_keeps_other_sources(self):
        folder = self.owners("MyApp.swift", "Bridge.h", "other.modulemap")
        put(folder + "/JarvisCore.swift", "old")
        self.good("core/jarvis-ffi/scripts/gen-swift.sh", folder)
        self.kept(folder, "MyApp.swift", "Bridge.h", "other.modulemap")
        self.assertEqual(read(folder + "/JarvisCore.swift"), "core one\n")

    def sim_qa(self, *args):
        self.system("Darwin")
        return self.run_script("Shell/scripts/sim-qa.sh", "--skip-build", *args)

    def test_sim_qa_refuses_a_folder_with_other_files(self):
        folder = self.owners("tax.pdf", "photos/a.jpg")
        code, out = self.sim_qa("--out", folder)
        self.kept(folder, "tax.pdf", "photos/a.jpg")
        self.assertEqual(code, 2, out)
        self.assertIn("did not make", out)

    def test_sim_qa_does_not_empty_a_file_or_a_hidden_folder(self):
        folder = self.owners(".git/HEAD")
        code, _ = self.sim_qa("--out", folder)
        self.kept(folder, ".git/HEAD")
        self.assertEqual(code, 2)
        code, _ = self.sim_qa("--out", os.path.join(folder, ".git/HEAD"))
        self.kept(folder, ".git/HEAD")
        self.assertNotEqual(code, 0)

    def test_sim_qa_replaces_its_own_results(self):
        new, empty, default = self.top + "/new", self.top + "/empty", self.shell + "/build/qa"
        os.mkdir(empty)
        put(default + "/summary.md", "of a run before this rule: the default folder is the script's own")
        for folder in (new, empty, default):
            args = [] if folder == default else ["--out", folder]
            code, out = self.sim_qa(*args)
            # The stand-ins hold no xcframework, so the run ends there: after the folder was made.
            self.assertIn("xcframework is missing", out)
            self.assertEqual(os.listdir(folder), [".made-by-sim-qa"])
            put(folder + "/attachments/old.png", "result")
            self.assertIn("xcframework is missing", self.sim_qa(*args)[1])
            self.assertEqual(os.listdir(folder), [".made-by-sim-qa"], "the results of the last run are gone")


class OnlyAnIPhone(Scripts):
    """JARVIS_DEVICE_ONLY: whoever only installs Jarvis builds one library instead of three to five."""

    marker = "Shell/Sources/JarvisCore/OnlyForAnIPhone.swift"

    def setUp(self):
        super().setUp()
        self.system("Darwin")

    def slices(self):
        return read(self.shell + "/Frameworks/JarvisCoreFFI.xcframework/slices.txt")

    def test_one_library_one_rust_target_and_a_word_for_later(self):
        # No other target is there, and none is asked for.
        put(os.path.join(self.tools, "rustup"), "#!/bin/sh\necho aarch64-apple-ios\n", program=True)
        self.good("Shell/scripts/bootstrap.sh", JARVIS_DEVICE_ONLY="1")
        self.assertEqual(self.slices(), "ios-arm64")
        self.assertEqual([t for t in os.listdir(self.core + "/target") if "apple" in t], ["aarch64-apple-ios"])
        # A build for the simulator or the Mac says what is missing instead of failing to link.
        text = read(os.path.join(self.repo, self.marker))
        self.assertIn("#if !os(iOS) || targetEnvironment(simulator)\n#error(", text)
        self.assertIn("Shell/scripts/bootstrap.sh", text)
        put(os.path.join(self.tools, "rustup"), program("rustup"), program=True)
        self.good("Shell/scripts/bootstrap.sh")
        self.assertEqual(self.slices(), "ios-arm64 ios-sim macos")
        self.assertFalse(os.path.exists(os.path.join(self.repo, self.marker)))
        self.good("Shell/scripts/bootstrap.sh", JARVIS_DEVICE_ONLY="1")
        self.good("Shell/scripts/bootstrap.sh", JARVIS_LINK="host")
        self.assertFalse(os.path.exists(os.path.join(self.repo, self.marker)))

    def test_not_both(self):
        code, out = self.run_script("Shell/scripts/bootstrap.sh", JARVIS_DEVICE_ONLY="1", JARVIS_SIMULATOR_ONLY="1")
        self.assertNotEqual(code, 0)
        self.assertIn("leave nothing to build", out)


class OldLibraries(Scripts):
    """FFI-4, FFI-5, FFI-7: never the library of another build."""

    def installed(self):
        """What Package.swift or the app project could link, and what the bindings say."""
        shell = self.shell
        places = {"host": shell + "/Generated/lib/libjarvis_core_ffi.a",
                  "xcframework": shell + "/Frameworks/JarvisCoreFFI.xcframework/library.txt",
                  "bindings": shell + "/Sources/JarvisCore/JarvisCore.swift"}
        return {k: read(p).split()[1] for k, p in places.items() if os.path.exists(p)}

    def test_bootstrap_leaves_no_library_of_the_other_mode(self):
        bootstrap = "Shell/scripts/bootstrap.sh"
        self.system("Darwin")
        self.good(bootstrap, JARVIS_LINK="host")
        self.assertEqual(self.installed(), {"host": "one", "bindings": "one"})
        self.revision("two")
        self.good(bootstrap)
        self.assertEqual(self.installed(), {"xcframework": "two", "bindings": "two"})
        self.revision("three")
        self.good(bootstrap, JARVIS_LINK="host")
        self.assertEqual(self.installed(), {"host": "three", "bindings": "three"})

    def test_a_failed_bootstrap_keeps_what_works(self):
        self.system("Darwin")
        self.good("Shell/scripts/bootstrap.sh", JARVIS_LINK="host")
        put(os.path.join(self.tools, "cargo"), "#!/bin/sh\necho 'error: does not compile' >&2\nexit 101\n", program=True)
        self.assertNotEqual(self.run_script("Shell/scripts/bootstrap.sh")[0], 0)
        self.assertNotEqual(self.run_script("Shell/scripts/bootstrap.sh", JARVIS_LINK="host")[0], 0)
        self.assertEqual(self.installed(), {"host": "one", "bindings": "one"})

    def test_a_default_build_target_does_not_bring_the_old_library_back(self):
        out = self.top + "/bindings"
        for script, args in (("Shell/scripts/bootstrap.sh", []), ("core/jarvis-ffi/scripts/gen-swift.sh", [out])):
            self.revision("one")
            self.good(script, *args)
            self.revision("two")
            code, text = self.run_script(script, *args, FAKE_BUILD_TARGET="x86_64-unknown-linux-gnu")
            self.assertNotEqual(code, 0, f"{script} took an old library:\n{text}")
            self.assertIn("was not built", text)

    def test_the_static_half_of_the_smoke_test_runs_the_new_library(self):
        smoke = "core/jarvis-ffi/scripts/swift-smoke.sh"
        ran = lambda out: re.findall(r"smoke ran against: core (\w+)", out)
        self.assertEqual(ran(self.good(smoke, JARVIS_SMOKE_STATIC="1")), ["one", "one"])
        self.revision("two")
        self.assertEqual(ran(self.good(smoke, JARVIS_SMOKE_STATIC="1", FAKE_TARGET_DIR=self.top + "/fast")), ["two", "two"])
        self.revision("three")
        self.assertEqual(ran(self.good(smoke, JARVIS_SMOKE_STATIC="1", CARGO_TARGET_DIR=self.top + "/other")), ["three", "three"])

    def test_the_smoke_test_stops_when_its_library_was_built_elsewhere(self):
        smoke = "core/jarvis-ffi/scripts/swift-smoke.sh"
        self.good(smoke, JARVIS_SMOKE_STATIC="1")
        self.revision("two")
        code, out = self.run_script(smoke, JARVIS_SMOKE_STATIC="1", FAKE_BUILD_TARGET="x86_64-unknown-linux-gnu")
        self.assertNotEqual(code, 0, out)
        self.assertNotIn("core one", out)


class LanguageModels(Scripts):
    """The phone's library runs language models with the fast code, or is not built at all."""

    build = "core/jarvis-ffi/scripts/build-xcframework.sh"

    def setUp(self):
        super().setUp()
        self.system("Darwin")
        self.device = self.core + "/target/aarch64-apple-ios/release"
        self.simulator = self.core + "/target/aarch64-apple-ios-sim/release"

    def code(self, folder):
        return [line[4:] for line in read(folder + "/libjarvis_core_ffi.a").splitlines()[1:]]

    def test_the_phone_gets_all_of_it_and_the_simulator_what_every_mac_can_run(self):
        self.good(self.build)
        everywhere = ["_cblas_sgemm$NEWLAPACK$ILP64", "_vm_deallocate"]
        self.assertEqual(self.code(self.device), ["sdot.4s", "smmla.4s", *everywhere])
        self.assertEqual(self.code(self.simulator), everywhere)
        self.assertEqual(self.code(self.core + "/target/aarch64-apple-darwin/release"), [])

    def test_code_for_the_graphics_chip_is_found(self):
        """iOS refuses it behind another app. Kept from a build of its own, CMake's file says OFF."""
        put(os.path.join(self.repo, CMAKE_FILE), "set(GGML_BLAS ON\nset(JARVIS_VM_ALLOCATE ON\nset(GGML_METAL ON\n")
        code, out = self.run_script(self.build)
        self.assertNotEqual(code, 0, out)
        self.assertIn("Metal", out)

    def test_a_kept_build_with_other_options_is_thrown_away(self):
        for old in ("GGML_BLAS:STRING=OFF\nGGML_METAL:STRING=OFF\n", "GGML_CPU_ARM_ARCH:STRING=armv8.2-a\nGGML_BLAS:STRING=ON\n",
                    # As every build was before ggml.c was corrected.
                    "GGML_BLAS:BOOL=ON\nGGML_METAL:STRING=OFF\nGGML_CPU_KLEIDIAI:STRING=OFF\n"):
            for folder in (self.device, self.simulator):
                put(folder + "/build/llama-cpp-sys-2/0123/out/build/CMakeCache.txt", old)
            self.good(self.build)
            self.assertIn("smmla.4s", self.code(self.device))
            self.assertEqual(self.code(self.simulator), ["_cblas_sgemm$NEWLAPACK$ILP64", "_vm_deallocate"])
        # One with today's options is kept.
        self.assertNotIn("building it again", self.good(self.build))

    def test_without_the_fast_code_there_is_no_library(self):
        put(os.path.join(self.repo, CMAKE_FILE), "# says nothing\n")
        code, out = self.run_script(self.build)
        self.assertNotEqual(code, 0, out)
        self.assertIn("cblas_sgemm", out)
        self.assertFalse(os.path.exists(self.repo + "/build/JarvisCore.xcframework"))

    def test_a_library_that_keeps_a_closed_models_memory_is_refused(self):
        put(os.path.join(self.repo, CMAKE_FILE), "set(GGML_BLAS ON\n")
        code, out = self.run_script(self.build)
        self.assertNotEqual(code, 0, out)
        self.assertIn("vm_deallocate", out)
        self.assertFalse(os.path.exists(self.repo + "/build/JarvisCore.xcframework"))

    def test_without_language_models_nothing_of_it_is_there(self):
        for env in ({"JARVIS_LLM": "0"}, {"JARVIS_SIMULATOR_ONLY": "1"}):
            self.good(self.build, **env)
            self.assertEqual(self.code(self.simulator), [])
        self.assertNotEqual(self.run_script(self.build, JARVIS_LLM="maybe")[0], 0)


class OldBash(Scripts):
    """FFI-3: under `set -u` bash 3.2 stops at an empty array."""

    def test_the_bash_under_test_runs_the_scripts(self):
        self.good("core/jarvis-ffi/scripts/gen-swift.sh")
        self.good("core/jarvis-ffi/scripts/gen-swift.sh", JARVIS_FFI_PROFILE="release", JARVIS_FFI_FEATURES="panic-hooks")
        self.good("Shell/scripts/bootstrap.sh", JARVIS_FFI_PROFILE="debug")

    def test_no_script_expands_a_possibly_empty_array_bare(self):
        """For machines without bash 3.2: an array that starts empty is expanded as
        ${a[@]+"${a[@]}"}, unless the script asks for its length first."""
        files = subprocess.run(["git", "ls-files", "*.sh"], cwd=REPO, text=True, stdout=subprocess.PIPE, check=True).stdout.split()
        self.assertGreater(len(files), 8)
        for name in files:
            text = read(os.path.join(REPO, name))
            for array in set(re.findall(r"\b(\w+)=\(\)", text)):
                if "${#%s[@]}" % array in text:
                    continue
                for number, line in enumerate(text.splitlines(), 1):
                    bare = line.replace('${%s[@]+"${%s[@]}"}' % (array, array), "")
                    if '"${%s[@]}"' % array in bare:
                        self.fail(f"{name}:{number}: {array} may be empty here")

    def test_no_script_quotes_words_with_printf(self):
        """`printf %q` of bash 3.2 looks at single bytes. On a Mac a folder called 日本 came out half as
        it is and half as numbers: no text any more, and nothing to paste."""
        files = subprocess.run(["git", "ls-files", "*.sh"], cwd=REPO, text=True, stdout=subprocess.PIPE, check=True).stdout.split()
        used = [f"{name}:{number}" for name in files for number, line in enumerate(read(os.path.join(REPO, name)).splitlines(), 1)
                if "%q" in line and not line.lstrip().startswith("#")]
        self.assertEqual(used, [])


if __name__ == "__main__":
    if sys.argv[1:2] == ["--as"]:
        globals()[sys.argv[2]](sys.argv[3:])
    else:
        unittest.main(verbosity=2)
