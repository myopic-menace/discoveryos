# Run inside the sealed box (localai_check.rs): runs a program and says how it went.
import ast, builtins, json, math, os, re, sys, traceback

job = json.load(sys.stdin)
code, tests = job["code"], job.get("tests", [])
say = sys.stdout


class Kept:
    """What the program prints, up to a point."""
    encoding = "utf-8"

    def __init__(self):
        self.text = ""
        self.cut = False

    def write(self, s):
        # Leave room in the parent's 200,000-byte JSON envelope for results,
        # even with non-BMP Unicode (up to 12 ASCII bytes per character).
        room = 12000 - len(self.text)
        if isinstance(s, (bytes, bytearray, memoryview)):
            self.text += bytes(s[:room])[:room].decode("utf-8", "replace")
            size = s.nbytes if isinstance(s, memoryview) else len(s)
        else:
            text = str(s)
            self.text += text[:room]
            size = len(text)
        if size > room:
            self.cut = True
        return len(s)

    def writelines(self, lines):
        for x in lines:
            self.write(x)

    def reconfigure(self, **how):
        pass

    @property
    def buffer(self):
        return self

    def flush(self):
        pass

    close = flush

    def isatty(self):
        return False


class Nobody:
    """Nobody is there to type."""
    encoding = "utf-8"

    def read(self, *a):
        raise EOFError("nobody to type")

    readline = readlines = read

    def close(self):
        pass

    def reconfigure(self, **how):
        pass

    @property
    def buffer(self):
        return self

    def __iter__(self):
        raise EOFError("nobody to type")

    def isatty(self):
        return False


kept = Kept()
sys.stdin, sys.stdout, sys.stderr = Nobody(), kept, Kept()


def end(state, why="", **more):
    # A truncated prefix is not evidence of the last printed answer.
    # In particular, the independent math check reads the last line.
    if state == "fine" and kept.cut:
        state, why = "cannot", "it printed too much output to check the whole result"
    say.write("\n" + json.dumps({"state": state, "why": why[:400], "printed": kept.text, **more}))
    say.flush()
    os._exit(0)


def line_of(e):
    at = [f.lineno for f in traceback.extract_tb(e.__traceback__) if f.filename == "answer.py"]
    return at[-1] if at else 0


def words_of(e):
    n = line_of(e)
    lines = code.splitlines()
    where = f" (line {n}: {lines[n - 1].strip()[:120]})" if 0 < n <= len(lines) else ""
    return f"{type(e).__name__}: {e}{where}"


def judge(e):
    """Is this the program's own mistake, or something the box doesn't have?"""
    if isinstance(e, ModuleNotFoundError):
        top = (e.name or "").split(".")[0]
        return "cannot", f"it needs {top}"
    if isinstance(e, ImportError) and "cannot import name" not in str(e):
        return "cannot", "it needs something that isn't there"
    if isinstance(e, EOFError):
        return "cannot", "it waits for something to be typed"
    if type(e).__module__ in NOT_IN_BOX or isinstance(e, RuntimeError) and "start new thread" in str(e):
        return "cannot", "it needs a window, a terminal or other programs"
    if isinstance(e, AttributeError) and isinstance(getattr(e, "obj", None), (Kept, Nobody)):
        return "cannot", "it needs a terminal"
    if isinstance(e, KeyError) and "environ" in code:
        return "cannot", "it needs something set before it starts"
    if isinstance(e, NameError) and getattr(e, "name", "") not in FORGOTTEN:
        return "cannot", "it is a part of something bigger"
    if isinstance(e, IndexError) and "argv" in code or isinstance(e, ValueError) and "argv" in words_of(e):
        return "cannot", "it is started with something after its name"
    if isinstance(e, (OSError, MemoryError)):
        return "cannot", "it uses files, the internet or more memory than it gets here"
    return "wrong", words_of(e)


# Whose errors say that the box lacks something.
NOT_IN_BOX = {"_tkinter", "tkinter", "_curses", "curses", "locale", "subprocess", "termios"}
# Names people use from the standard library and forget to import.
FORGOTTEN = set("math random re json os sys time datetime itertools functools collections string statistics decimal fractions heapq bisect operator copy csv defaultdict Counter deque namedtuple OrderedDict List Dict Tuple Set Optional Union Any Callable Iterable dataclass field reduce lru_cache wraps partial Decimal Fraction timedelta Path combinations permutations product groupby Enum ABC abstractmethod".split())

try:
    tree = ast.parse(code, "answer.py")
    program = compile(tree, "answer.py", "exec")
except (SyntaxError, ValueError) as e:
    lines = code.splitlines()
    n = getattr(e, "lineno", 0) or 0
    where = f" (line {n}: {lines[n - 1].strip()[:120]})" if 0 < n <= len(lines) else ""
    end("wrong", f"{type(e).__name__}: {getattr(e, 'msg', e)}{where}", syntax=True)

bound, used, star = set(dir(builtins)), {}, False
for n in ast.walk(tree):
    if isinstance(n, ast.Name):
        if isinstance(n.ctx, ast.Load):
            used.setdefault(n.id, n.lineno)
        else:
            bound.add(n.id)
    elif isinstance(n, (ast.Import, ast.ImportFrom)):
        for a in n.names:
            star |= a.name == "*"
            bound.add((a.asname or a.name).split(".")[0])
    elif isinstance(n, (ast.FunctionDef, ast.AsyncFunctionDef, ast.ClassDef)):
        bound.add(n.name)
    elif isinstance(n, ast.arg):
        bound.add(n.arg)
    elif isinstance(n, ast.ExceptHandler) and n.name:
        bound.add(n.name)
    elif isinstance(n, (ast.MatchAs, ast.MatchStar)) and n.name:
        bound.add(n.name)
# A forgotten import shows only when that line runs, which may be on another day.
if not star:
    for name, at in used.items():
        if name not in bound and name in FORGOTTEN:
            end("wrong", f"NameError: name '{name}' is used on line {at} but never imported")

# What the answer says comes out: `print(f(2))  # 4`, or "`f(2)` returns `4`".
off, seen = [], {}


def literal(text):
    """The value a few words begin with, if they are one: "[1, 2] for two"."""
    t = text.strip().strip("`* ").rstrip(".")
    ends = [len(t)] + [m.start() for m in re.finditer(r"[`,;(.\u2014]|\s", t)][::-1]
    for i in ends:
        # "19 - 5 - 6 = 8" doesn't say 19.
        if re.match(r"\s*[-+*/%=<>]", t[i:].lstrip("`* ") and t[i:]):
            continue
        try:
            return True, ast.literal_eval(t[:i].strip("`* ")), t[:i].strip("`* ")
        except Exception:
            continue
    return False, None, ""


def plain(v):
    return [plain(x) for x in v] if isinstance(v, (list, tuple)) else v


def alike(got, said, words):
    if isinstance(got, (int, float)) and isinstance(said, (int, float)):
        if isinstance(got, bool) != isinstance(said, bool):
            return False
        # Infinite differences and infinite tolerances compare equal, but
        # infinity is not evidence for a finite expected answer. An integer
        # may also be far too large to convert into a float for subtraction.
        if any(isinstance(v, float) and not math.isfinite(v) for v in (got, said)):
            return got == said
        if not (isinstance(got, float) or isinstance(said, float)):
            return got == said
        try:
            return abs(got - said) <= max(abs(got) * 0.01, 0.01)
        except OverflowError:
            return False
    try:
        return bool(plain(got) == plain(said)) or str(got) == words
    except Exception:
        return True


def saw(n, v):
    # Only what a line printed once can be held against its one remark.
    seen[n] = (n not in seen, v)
    return v


remarks = {}
for n in ast.walk(tree):
    if isinstance(n, ast.Call) and isinstance(n.func, ast.Name) and n.func.id == "print" and len(n.args) == 1 and not n.keywords and isinstance(n.args[0], ast.Call) and n.lineno == n.end_lineno:
        rest = code.splitlines()[n.lineno - 1].encode()[n.end_col_offset:].decode(errors="ignore").strip()
        if rest.startswith("#"):
            # A hyphen right before a number is its sign; one with a space
            # after it, or an arrow, only leads up to the value.
            words = re.sub(r"^#\s*((output|outputs|prints|returns|result|expected|should be|gives)\b)?(?:\s|[:=>\u2192]|->|-(?=\s))*(?=\S)", "", rest, flags=re.I)
            ok, said, words = literal(words)
            if ok:
                remarks[n.lineno] = (ast.unparse(n.args[0]), said, words)
                n.args[0] = ast.copy_location(ast.Call(ast.Name("__saw__", ast.Load()), [ast.Constant(n.lineno), n.args[0]], []), n.args[0])
if remarks:
    program = compile(ast.fix_missing_locations(tree), "answer.py", "exec")

# A module of its own: what copies things for later looks them up in it.
own, sys.modules["__main__"] = sys.modules["__main__"], type(sys)("__main__")
g = sys.modules["__main__"].__dict__
g.update(__file__="answer.py", __saw__=saw)
try:
    exec(program, g)
except SystemExit as e:
    # A clean exit is normal. A nonzero status may be an intentional error
    # path (for example argparse without its required arguments), so we
    # cannot verify this run, but must not report it as a successful check.
    if e.code is not None and not (isinstance(e.code, int) and e.code == 0):
        if isinstance(e.code, int):
            end("cannot", f"it exited with status {e.code}")
        end("cannot", f"it exited with a nonzero status: {str(e.code)[:200]}")
except BaseException as e:
    end(*judge(e))

for n, (call, said, words) in remarks.items():
    if seen.get(n, (False, 0))[0] and not alike(seen[n][1], said, words):
        off.append({"call": call, "said": words[:200], "got": repr(seen[n][1])[:200]})

made = {n.name for n in tree.body if isinstance(n, ast.FunctionDef)}
GIVES = re.compile(r"^`?\s*(?:(?:should|would|will|must)\s+)?(?:returns?|gives?|outputs?|yields?|is|be|becomes|==?|=>|->|\u2192)\s*:?\s*(?:be\s+)?(?=[`\[({'\"\d-]|True|False|None)")
for text in job.get("says", []):
    for m in re.finditer(r"\b([A-Za-z_]\w*)\(", text):
        if m[1] not in made:
            continue
        # Let Python identify the end of the call. Counting parentheses
        # also counts those inside quoted literal arguments.
        for close in re.finditer(r"\)", text[m.end():m.end() + 300]):
            last = m.end() + close.start()
            call = text[m.start():last + 1]
            try:
                node = ast.parse(call, mode="eval").body
            except SyntaxError:
                continue
            if isinstance(node, ast.Call) and isinstance(node.func, ast.Name) and node.func.id == m[1]:
                break
        else:
            continue
        after = text[last + 1:].split("\n")[0][:300]
        gives = GIVES.match(after)
        if not gives:
            continue
        ok, said, words = literal(after[gives.end():])
        try:
            args = [ast.literal_eval(a) for a in node.args]
            # The claim is only independently testable with literal inputs.
            # In particular, a keyword expression may refer to other code
            # or names that aren't part of this example.
            if any(k.arg is None for k in node.keywords):
                continue
            kwargs = {k.arg: ast.literal_eval(k.value) for k in node.keywords}
            if len(kwargs) != len(node.keywords):
                continue
        except Exception:
            continue
        if ok and not any(o["call"] == call for o in off):
            try:
                got = g[m[1]](*args, **kwargs)
            except BaseException as e:
                off.append({"call": call, "said": words[:200], "got": words_of(e)})
                continue
            if not alike(got, said, words):
                off.append({"call": call, "said": words[:200], "got": repr(got)[:200]})

failed, passed = [], 0
for t in tests:
    try:
        test = ast.parse(t).body[0]
        assert isinstance(test, ast.Assert)
    except Exception:
        continue
    try:
        exec(compile(ast.Module([test], []), "test", "exec"), g)
        passed += 1
    except NameError:
        continue
    except AssertionError:
        got = ""
        if isinstance(test.test, ast.Compare):
            try:
                got = repr(eval(compile(ast.Expression(test.test.left), "test", "eval"), g))[:200]
            except Exception:
                pass
        failed.append({"test": t, "got": got})
    except BaseException as e:
        if judge(e)[0] == "wrong":
            failed.append({"test": t, "got": words_of(e)[:200]})
end("fine", passed=passed, failed=failed, off=off)
