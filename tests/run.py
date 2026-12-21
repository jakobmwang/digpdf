"""Runs digpdf on every PDF in tests/coverage and tests/robustness and compares its output with tests/expected.

    python3 tests/run.py [DIGPDF]

DIGPDF is the program to test. By default it is rust/target/release/digpdf, as built by
`cargo build --release --manifest-path rust/Cargo.toml`, or else `digpdf` on the PATH.

The output must match the expected document byte for byte, except for the version in <meta name="generator">.
When digpdf cannot read a file (it is damaged beyond what pdfium opens, or it is no PDF), it must exit with code 1,
write nothing to stdout and say why on stderr; the expected document is then the empty document, which has no pages.
Only the Python standard library is used."""
import pathlib
import re
import shutil
import subprocess
import sys

TESTS = pathlib.Path(__file__).resolve().parent
FOLDERS = ("coverage", "robustness")
GENERATOR = re.compile(rb'<meta name="generator" content="digpdf [^"]*">')
TIMEOUT = 600  # seconds for one file; the slowest test file takes a few seconds


def program():
    if len(sys.argv) > 1:
        return sys.argv[1]
    built = TESTS.parent / "rust" / "target" / "release" / "digpdf"
    for path in (built, built.with_suffix(".exe")):
        if path.is_file():
            return str(path)
    found = shutil.which("digpdf")
    if not found:
        sys.exit("no digpdf: build it with cargo, install it, or give its path")
    return found


def same(got, want):
    return GENERATOR.sub(b"", got) == GENERATOR.sub(b"", want)


def check(digpdf, pdf, expected):
    """None when digpdf's output for pdf is the expected document, else what differs."""
    want = expected.read_bytes()
    try:
        r = subprocess.run([digpdf, str(pdf)], capture_output=True, timeout=TIMEOUT)
    except subprocess.TimeoutExpired:
        return "no output within %d s" % TIMEOUT
    if r.returncode == 0:
        if same(r.stdout, want):
            return None
        got_lines, want_lines = r.stdout.split(b"\n"), want.split(b"\n")
        for k, (g, w) in enumerate(zip(got_lines, want_lines)):
            if not same(g, w):
                return "line %d differs" % (k + 1)
        return "%d lines, expected %d" % (len(got_lines), len(want_lines))
    if r.returncode == 1 and not r.stdout and r.stderr.strip() and b"<div data-page" not in want:
        return None
    reason = r.stderr.decode("utf-8", "replace").strip().splitlines()[-1:] or ["no message"]
    return "exit code %d: %s" % (r.returncode, reason[0])


def main():
    digpdf = program()
    passed, failed = 0, []
    for folder in FOLDERS:
        for pdf in sorted((TESTS / folder).glob("*.pdf")):
            expected = TESTS / "expected" / folder / (pdf.name + ".html")
            if not expected.is_file():
                failed.append("%s/%s: no expected output" % (folder, pdf.name))
                continue
            problem = check(digpdf, pdf, expected)
            if problem is None:
                passed += 1
            else:
                failed.append("%s/%s: %s" % (folder, pdf.name, problem))
    for line in failed:
        print("FAIL", line)
    print("%d of %d passed (%s)" % (passed, passed + len(failed), digpdf))
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
