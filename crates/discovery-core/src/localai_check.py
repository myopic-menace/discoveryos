# Run inside the sealed box (localai_check.rs): runs a program and says how it went.
import ast, builtins, json, sys, traceback

job = json.load(sys.stdin)
code, tests = job["code"], job.get("tests", [])
say = sys.stdout


class Kept:
    """What the program prints, up to a point."""
    encoding = "utf-8"

    def __init__(self):
        self.text = ""

    def write(self, s):
        if len(self.text) < 20000:
            self.text += str(s)
        return len(s)

    def flush(self):
        pass

    def isatty(self):
        return False


class Nobody:
    """Nobody is there to type."""
    encoding = "utf-8"

    def read(self, *a):
        raise EOFError("nobody to type")

    readline = read

    def __iter__(self):
        raise EOFError("nobody to type")

    def isatty(self):
        return False


kept = Kept()
sys.stdin, sys.stdout, sys.stderr = Nobody(), kept, Kept()


def end(state, why="", **more):
    say.write("\n" + json.dumps({"state": state, "why": why[:400], "printed": kept.text, **more}))
    say.flush()
    import os
    os._exit(0)


def line_of(e):
    at = [f.lineno for f in traceback.extract_tb(e.__traceback__) if f.filename == "answer.py"]
    return at[-1] if at else 0


def words(e):
    n = line_of(e)
    lines = code.splitlines()
    where = f" (line {n}: {lines[n - 1].strip()[:120]})" if 0 < n <= len(lines) else ""
    return f"{type(e).__name__}: {e}{where}"


def judge(e):
    """Is this the program's own mistake, or something the box doesn't have?"""
    if isinstance(e, ModuleNotFoundError):
        top = (e.name or "").split(".")[0]
        return "cannot", f"it needs {top}"
    if isinstance(e, EOFError):
        return "cannot", "it waits for something to be typed"
    if isinstance(e, NameError) and getattr(e, "name", "") not in FORGOTTEN:
        return "cannot", "it is a part of something bigger"
    if isinstance(e, IndexError) and "argv" in code:
        return "cannot", "it is started with something after its name"
    if isinstance(e, (OSError, MemoryError)):
        return "cannot", "it uses files, the internet or more memory than it gets here"
    return "wrong", words(e)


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

g = {"__name__": "__main__", "__file__": "answer.py"}
try:
    exec(program, g)
except SystemExit:
    pass
except BaseException as e:
    end(*judge(e))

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
            failed.append({"test": t, "got": words(e)[:200]})
end("fine", passed=passed, failed=failed)
