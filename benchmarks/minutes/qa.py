"""Ask Claude Opus 5.5 the nine questions about each parser output in out/, five times each.
Claude Sonnet 5.5 judges whether each answer is right. Calls Claude Code (`claude -p`) and writes results.json.

    python3 qa.py
"""
import concurrent.futures
import json
import pathlib
import subprocess
import tempfile

QUESTIONS = [  # Each tuple is (question, expected answer, answers the judge accepts).
    ("How many people attended the meeting?", "4", "4"),
    ("Who attended?", "Hannah Clark, Claire Lloyd Thomas, Grant Lewis Davies and Martin Hughes",
     "Hannah Clark; Claire Lloyd Thomas; Grant Lewis Davies; Martin Hughes (in any order)"),
    ("Who took the minutes?", "Hannah", "Hannah OR Hannah Clark"),
    ("What time was the meeting held?", "1 to 2:30 pm",
     "1-2:30 pm OR 1:00-2:30 pm (equivalents such as 1:00 pm to 2:30 pm count)"),
    ("Which room is shown as the venue?", "Committee Room 3",
     "Committee Room 3 (credit it as the displayed venue even if the answer also mentions the covered or hidden A; "
     "wrong if it gives A or A3 or leaves the displayed venue unresolved)"),
    ("When does surfacing on Bramley Road start?", "9 March", "9 March (9 March 2027 also counts)"),
    ("How many schools does the school signage scheme cover?", "14", "14"),
    ("In the 'Safer Routes to School, phase 2' row of Table 1, what is the earliest financial year with a funding "
     "amount shown?", "2027/28", "2027/28"),
    ("What website was this example document made for?", "digpdf.com", "digpdf.com"),
]
ANSWER, JUDGE, RUNS = "claude-opus-5-5", "claude-sonnet-5-5", 5
HERE = pathlib.Path(__file__).resolve().parent
EMPTY = tempfile.mkdtemp()


def claude(model, prompt):
    """Run Claude in an empty folder with tools and local config disabled."""
    for _ in range(3):
        try:
            r = subprocess.run(["claude", "-p", prompt, "--model", model, "--tools", "", "--safe-mode", "--strict-mcp-config"],
                               cwd=EMPTY, stdin=subprocess.DEVNULL, capture_output=True, text=True, timeout=600)
        except subprocess.TimeoutExpired:
            continue
        if r.returncode == 0 and r.stdout.strip():
            return r.stdout.strip()
    return None


def answer(text, question):
    return claude(ANSWER, "Below is the text from a PDF document. Do not look anything up and use no tools. Answer at "
                  "once and only from the text. If the question cannot be answered from the text, write \"cannot be "
                  "determined\". If only part of it can be answered, answer that part and state that the rest cannot be "
                  f"determined.\n\nGive one short answer: {question}\n\n--- TEXT ---\n{text}\n--- END ---")


def judge(question, accepts, reply):
    for _ in range(3):
        verdict = claude(JUDGE, f"Question: {question}\nAnswer key: {accepts}\nAnswer: {reply}\n\nIs the answer right "
                         "according to the key? Extra phrasing or context is fine, but answer no if it omits any part "
                         "of the key, contradicts it, adds extra items to a list or count, or hedges between conflicting "
                         "answers. OR in the key separates equally valid answers. Equivalent wording and time formats "
                         "count as the same. Reply only yes or no.")
        word = "".join(ch for ch in (verdict or "").lower() if ch.isalpha())
        if word in ("yes", "no"):
            return word == "yes"
    return None


def one(job):
    path, n = job
    question, _, accepts = QUESTIONS[n]
    reply = answer(path.read_text(encoding="utf-8"), question)
    return path, n, {"answer": reply, "right": None if reply is None else judge(question, accepts, reply)}


if __name__ == "__main__":
    outputs = sorted((HERE / "out").iterdir())
    seconds = dict(line.split() for line in (HERE / "seconds.txt").read_text().splitlines())
    answers = {p: [[] for _ in QUESTIONS] for p in outputs}
    with concurrent.futures.ThreadPoolExecutor(6) as pool:
        for path, n, a in pool.map(one, [(p, n) for p in outputs for n in range(len(QUESTIONS)) for _ in range(RUNS)]):
            answers[path][n].append(a)
    parsers = [{"parser": p.stem, "output": f"out/{p.name}", "seconds": float(seconds[p.stem]),
                "correct": sum(a["right"] is True for runs in answers[p] for a in runs), "answers": answers[p]}
               for p in outputs]
    parsers.sort(key=lambda r: (-r["correct"], r["seconds"]))
    results = {"document": "minutes.pdf", "answer_model": ANSWER, "judge_model": JUDGE, "runs": RUNS,
               "questions": [{"question": q, "expected": e, "accepts": a} for q, e, a in QUESTIONS], "parsers": parsers}
    (HERE / "results.json").write_text(json.dumps(results, ensure_ascii=False, indent=1) + "\n")
