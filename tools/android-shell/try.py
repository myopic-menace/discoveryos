#!/usr/bin/env python3
"""Tries the app made from try.html on an emulated phone: `sample` puts a small
book and PDF into the page, `phone` presses everything and checks what comes.
Used by the "Try an Android app" workflow."""
import base64, io, json, os, re, struct, subprocess, sys, time, wave, zipfile, zlib

ID = "local.discovery.appshellcheck"
ADB = os.environ.get("ANDROID_HOME", "") + "/platform-tools/adb"


def png(w, h, rgb):
    raw = b"".join(b"\0" + bytes(rgb) * w for _ in range(h))
    part = lambda k, d: struct.pack(">I", len(d)) + k + d + struct.pack(">I", zlib.crc32(k + d))
    return b"\x89PNG\r\n\x1a\n" + part(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0)) + part(b"IDAT", zlib.compress(raw)) + part(b"IEND", b"")


def epub():
    x = '<?xml version="1.0"?><html xmlns="http://www.w3.org/1999/xhtml"><head><title/><script>alert(1)</script></head><body>%s</body></html>'
    b = io.BytesIO()
    with zipfile.ZipFile(b, "w", zipfile.ZIP_DEFLATED) as z:
        z.writestr("mimetype", "application/epub+zip", zipfile.ZIP_STORED)
        z.writestr("META-INF/container.xml", '<container xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="OEBPS/book.opf"/></rootfiles></container>')
        z.writestr("OEBPS/book.opf", '<package xmlns="http://www.idpf.org/2007/opf" xmlns:dc="http://purl.org/dc/elements/1.1/"><metadata><dc:title>The Kettle</dc:title><dc:creator>A. Writer</dc:creator><meta name="cover" content="c"/></metadata><manifest><item id="n" href="toc.ncx" media-type="application/x-dtbncx+xml"/><item id="c" href="images/the%20cover.png" media-type="image/png"/><item id="a" href="text/one.xhtml" media-type="application/xhtml+xml"/><item id="b" href="text/two.xhtml" media-type="application/xhtml+xml"/></manifest><spine><itemref idref="a"/><itemref idref="b"/></spine></package>')
        z.writestr("OEBPS/toc.ncx", '<ncx xmlns="http://www.daisy.org/z3986/2005/ncx/"><navMap><navPoint><navLabel><text>Morning</text></navLabel><content src="text/one.xhtml"/></navPoint><navPoint><navLabel><text>Evening</text></navLabel><content src="text/two.xhtml#x"/></navPoint></navMap></ncx>')
        z.writestr("OEBPS/text/one.xhtml", x % '<h1>Morning</h1><p onclick="alert(2)">Steam&nbsp;rose.</p><img src="../images/the%20cover.png" onerror="alert(3)"/><a href="two.xhtml#x">On</a>')
        z.writestr("OEBPS/text/two.xhtml", x % '<h1 id="x">Evening</h1><p>It cooled.</p>')
        z.writestr("OEBPS/images/the cover.png", png(30, 40, (47, 125, 79)))
    return b.getvalue()


def pdf():
    text = [b"BT /F 40 Tf 40 300 Td (Page %d words) Tj ET" % i for i in (1, 2)]
    objs = [b"<</Type/Catalog/Pages 2 0 R>>", b"<</Type/Pages/Kids[3 0 R 4 0 R]/Count 2>>"]
    objs += [b"<</Type/Page/Parent 2 0 R/MediaBox[0 0 400 600]/Contents %d 0 R/Resources<</Font<</F 7 0 R>>>>>>" % n for n in (5, 6)]
    objs += [b"<</Length %d>>stream\n%s\nendstream" % (len(t), t) for t in text] + [b"<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>"]
    out, at = b"%PDF-1.4\n", []
    for i, o in enumerate(objs):
        at.append(len(out))
        out += b"%d 0 obj%s endobj\n" % (i + 1, o)
    x = len(out)
    return out + b"xref\n0 8\n0000000000 65535 f \n" + b"".join(b"%010d 00000 n \n" % a for a in at) + b"trailer<</Size 8/Root 1 0 R>>\nstartxref\n%d\n%%%%EOF" % x


def adb(*a, out=True):
    r = subprocess.run([ADB, *a], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120)
    return r.stdout.decode("utf-8", "replace") if out else r.stdout


def sh(*a):
    return adb("shell", *a)


marks = 0


def mark():
    """What is read from here on is new. (Clearing the log doesn't always work.)"""
    global marks
    marks += 1
    sh("log", "-p", "i", "-t", "chromium", "MARK-%d-" % marks)


def said():
    """All CHECK lines since the last mark, the newest of each."""
    got = {}
    for m in re.finditer(r"CHECK ([^=\n]+)=(.*?)\"?, source:", adb("logcat", "-d", "chromium:I", "*:S").split("MARK-%d-" % marks)[-1]):
        got[m[1]] = m[2]
    return got


def wait(name, secs=15):
    end = time.time() + secs
    while time.time() < end:
        s = said()
        if name in s or name + " failed" in s:
            return s.get(name, "FAILED: " + s.get(name + " failed", ""))
        time.sleep(0.7)
    return "nothing"


def press(name):
    sh("am", "start", "-n", ID + "/app.discovery.shell.Press", "-d", "press:" + name, "--es", "press", name)


def do(name, wants=None, secs=15):
    mark()
    press(name)
    return wait(wants or name, secs)


def tap(pattern, tries=8):
    """Tap the first thing on the screen whose words, description or id match."""
    for _ in range(tries):
        sh("uiautomator", "dump", "/sdcard/ui.xml")
        ui = sh("cat", "/sdcard/ui.xml")
        for node in re.findall(r"<node [^>]*>", ui):
            names = [re.search(k + r'="([^"]*)"', node) for k in ("text", "content-desc", "resource-id")]
            if any(n and re.search(pattern, n[1], re.I) for n in names):
                x1, y1, x2, y2 = map(int, re.search(r'bounds="\[(\d+),(\d+)\]\[(\d+),(\d+)\]"', node).groups())
                if x2 > x1 and y2 > y1:
                    sh("input", "tap", str((x1 + x2) // 2), str((y1 + y2) // 2))
                    return True
        time.sleep(1.5)
    words = [w for w in re.findall(r'(?:text|content-desc)="([^"]+)"', ui)][:25]
    print("  not on the screen:", pattern, "| there is:", str(words)[:160])
    return False


def screen():
    sh("uiautomator", "dump", "/sdcard/ui.xml")
    return re.findall(r'(?:text|content-desc)="([^"]+)"', sh("cat", "/sdcard/ui.xml"))[:25]


pictures = []


def picture(name):
    f = name + ".png"
    open(f, "wb").write(adb("exec-out", "screencap", "-p", out=False))
    pictures.append(f)


wrong = []


def check(what, got, wants):
    ok = bool(re.search(wants, str(got)))
    print(("ok    " if ok else "WRONG ") + what + ": " + str(got)[:300].replace("\n", " "), flush=True)
    if not ok:
        wrong.append(what)
        # What the app itself complained about, the newest last.
        mine = [l for l in adb("logcat", "-d", "-v", "tag", "*:I").splitlines() if re.search(r"CHECK .*failed|MediaPlayer|AudioFocus|MediaFocus|E/AndroidRuntime|Music|appshellcheck", l) and "Skipping" not in l]
        print("\n".join("      " + l[:200] for l in mine[-8:]))
        picture("wrong%d" % len(wrong)) if len(wrong) < 4 else None


def start(clear=True):
    if clear:
        mark()
    sh("am", "start", "-n", ID + "/app.discovery.shell.Main", "-a", "android.intent.action.MAIN", "-c", "android.intent.category.LAUNCHER")


def phone(first, second, api):
    adb("root"); time.sleep(3); adb("wait-for-device")
    w = io.BytesIO()
    with wave.open(w, "wb") as f:
        f.setnchannels(1); f.setsampwidth(1); f.setframerate(8000); f.writeframes(bytes(range(256)) * 32 * 20)
    open("Phone song.wav", "wb").write(w.getvalue())
    sh("mkdir", "-p", "/sdcard/Music")
    adb("push", "Phone song.wav", "/sdcard/Music/Phone song.wav")
    sh("content", "call", "--method", "scan_volume", "--uri", "content://media", "--arg", "external_primary")
    sh("am", "broadcast", "-a", "android.intent.action.MEDIA_SCANNER_SCAN_FILE", "-d", "'file:///sdcard/Music/Phone%20song.wav'")
    print(adb("install", first).strip())
    for p in ("POST_NOTIFICATIONS", "READ_MEDIA_AUDIO", "READ_EXTERNAL_STORAGE", "ACCESS_FINE_LOCATION", "ACCESS_COARSE_LOCATION", "ACTIVITY_RECOGNITION", "CAMERA", "health.READ_STEPS", "health.READ_SLEEP", "health.READ_WEIGHT", "health.READ_HEART_RATE"):
        sh("pm", "grant", ID, "android.permission." + p)

    start()
    check("opens", wait("internet", 30), "none")
    s = said()
    check("the page has the phone", s.get("phone"), "object")
    before = int(s.get("opened", 0))
    do("files", "files", 25)
    s = said()
    check("a file is kept", s.get("kept"), "Kept words: \u00e9\u4e16 text/plain")
    check("a big one too", s.get("big"), "^3000000$")
    check("read from the middle", s.get("range"), "^206 2000000 true$")
    check("a file is forgotten", s.get("forgot"), "true")
    check("a picture gets small", s.get("small"), "^480x270$")
    check("they are listed", s.get("files"), "^2$")
    do("books", "text", 25)
    s = said()
    check("an EPUB opens", s.get("epub"), r"^text\|The Kettle\|A\. Writer\|2\|Morning/Evening$")
    check("its chapter is clean", s.get("chapter"), "^0 Morning 30x40 1$")
    check("its cover", s.get("cover"), "^30x40$")
    check("a PDF opens", s.get("pdf"), "^pages 2 600x900$")
    check("its words", s.get("pdftext"), "Page 2 words" if api >= 35 else "^$")
    check("a text file", s.get("text"), "<p>One &lt;b>")
    picture("open")

    check("music plays", do("music", "song", 25), "^0 Tone 1 true")
    sh("input", "keyevent", "KEYCODE_SLEEP")
    time.sleep(9)
    sh("input", "keyevent", "KEYCODE_WAKEUP"); sh("wm", "dismiss-keyguard"); time.sleep(1)
    st = do("state")
    check("it went on with the screen off", st, r'playing\\*":true.*index\\*":1')
    st = do("seek", "state")
    check("to a place in the song", st, r'at\\*":2[0-9]')
    sh("cmd", "statusbar", "expand-notifications"); time.sleep(2)
    picture("music"); sh("cmd", "statusbar", "collapse")
    sh("input", "keyevent", "KEYCODE_MEDIA_PAUSE"); time.sleep(1.5)
    check("a headphone button pauses", do("state"), r'playing\\*":false')
    sh("input", "keyevent", "KEYCODE_MEDIA_PLAY"); time.sleep(1.5)
    check("and plays", do("state"), r'playing\\*":true')
    sh("am", "force-stop", ID); time.sleep(1)
    start(); wait("internet", 20)
    check("the place is remembered", do("state"), r'playing\\*":false.*index\\*":1')
    check("and it goes on there", do("resume", "state"), r'playing\\*":true.*at\\*":[1-3][0-9]')
    check("the phone's songs", do("songs", "songs"), r"^[1-9]\d* .*Phone song 20 163884")
    check("one of them plays", wait("state"), r'Phone song.*playing\\*":true')
    check("and stops", do("stop", "stopped"), "true")

    sh("settings", "put", "secure", "location_mode", "3")
    for _ in range(3):
        adb("emu", "geo", "fix", "-79.9959", "40.4406"); time.sleep(1)
    check("where it is", do("where", "where", 30), r"^40\.44 -80\.00|^40\.44 -79\.")
    check("steps", do("steps"), r"today|doesn't count steps")
    check("health", do("health"), r"^\d+ \d+ \d+$" if api >= 34 else "needs Android 14")
    check("live camera", do("camera", "camera", 25), "^1$")
    check("the apps", do("apps"), r"^\d+ 192x192 false$")
    check("opens an app", do("open", "openapp"), "true")
    time.sleep(2)
    check("which is in front", sh("dumpsys", "activity", "activities"), "(?i)resumed.*settings")

    # A photo with the phone's own camera.
    for p in ("CAMERA", "RECORD_AUDIO", "ACCESS_FINE_LOCATION", "ACCESS_COARSE_LOCATION", "READ_EXTERNAL_STORAGE", "WRITE_EXTERNAL_STORAGE"):
        sh("pm", "grant", "com.android.camera2", "android.permission." + p)
    mark(); press("photo"); time.sleep(5)
    for _ in range(4):
        if tap("shutter|^take photo", 1):
            break
        tap("^(next|allow only while using the app|allow|while using the app|only this time|ok|got it|deny)$", 1)
    time.sleep(3)
    tap("done_button|^done$|confirm|^ok$", 4)
    if "camera2" in adb("logcat", "-d", "-b", "crash"):
        print("      this phone's own camera app crashes, so no photo:", " ".join(re.findall(r"(?:Exception|Error)[^\n]*", adb("logcat", "-d", "-b", "crash")))[:300])
    else:
        check("a photo", wait("photo", 15), r"^image/jpeg true 480x")

    # Keeping, saving, bringing back.
    tap("^close app$", 1)
    start(False); time.sleep(2)
    mark(); press("save"); time.sleep(3)
    check("asks where to save", tap("^save$"), "True")
    check("saved", wait("saved"), "true")
    check("two glasses", (do("add", "drinks"), do("add", "drinks"))[1], "^2$")
    mark(); press("backup"); time.sleep(4)
    tap("^save$")
    check("backed up", wait("backup", 20), "true")
    mark(); press("restore"); time.sleep(4)
    if not tap("^Shell Check backup", 3):
        tap("show roots", 2); tap("^downloads$", 2); tap("^Shell Check backup", 3)
    check("brought back", wait("kept drinks", 25), "^2$")

    # The widget, placed and pressed with the app not running.
    mark(); press("addwidget"); time.sleep(4)
    check("offers the widget", tap("^add automatically$", 2) or tap("^add to home screen$|^add$"), "True")
    time.sleep(2); sh("input", "keyevent", "HOME"); time.sleep(3)
    # Two home screens now, so Android asks which.
    if any("Launcher as Home" in w for w in screen()):
        tap("^always$", 2); time.sleep(3)
    sh("am", "kill", ID); time.sleep(2)
    print("  running:", sh("pidof", ID).strip() or "no")
    mark()
    # Older home screens put it on the next page.
    if not tap(r"^\+1 glass$", 2):
        sh("input", "swipe", "900", "1000", "100", "1000", "200"); time.sleep(2); mark()
        check("a button on the widget", tap(r"^\+1 glass$", 3), "True")
    check("it counts with the app closed", wait("drinks", 20), "^3$")
    time.sleep(3)
    sh("uiautomator", "dump", "/sdcard/ui.xml")
    check("the widget says so", " ".join(re.findall(r'text="([^"]+)"', sh("cat", "/sdcard/ui.xml"))), "Water today 3 of 8")
    picture("widget")
    sh("am", "kill", ID); start(); wait("internet", 20)
    check("and the app knows", said().get("kept drinks"), "^3$")

    do("remind", "calls")
    time.sleep(12)
    check("a reminder rings", sh("dumpsys", "notification", "--noredact"), "Tea is ready")

    print(adb("install", "-r", second).strip())
    time.sleep(2); start(); wait("internet", 20)
    check("a new version keeps everything", said().get("opened", 0), r"^\d+$")
    check("  and goes on counting", int(said().get("opened", 0)) > before, "True")
    check("  the drinks too", said().get("kept drinks"), "^3$")

    if api >= 29:
        check("not the home screen", do("home", "ishome"), "false")
        sh("cmd", "role", "add-role-holder", "android.app.role.HOME", ID); time.sleep(2)
        check("the home screen", do("home", "ishome"), "true")
        # The first time or two it opens anew, as the home screen.
        for _ in range(3):
            sh("am", "start", "-a", "android.settings.SETTINGS"); time.sleep(3); mark()
            sh("input", "keyevent", "HOME")
            if wait("homebutton", 7) == "heard":
                break
        check("the home button comes here", sh("dumpsys", "activity", "activities"), "(?i)resumed.*appshellcheck")
        check("  and the page hears it", wait("homebutton", 5), "heard")
    crash = adb("logcat", "-d", "-b", "crash")
    check("nothing crashed", ID in crash and crash[-3000:], "^False$")


def sheet():
    from PIL import Image
    a = [Image.open(f).convert("RGB") for f in pictures]
    a = [i.resize((300, 300 * i.height // i.width)) for i in a]
    s = Image.new("RGB", (310 * len(a) - 10, a[0].height))
    for n, i in enumerate(a):
        s.paste(i, (310 * n, 0))
    b = io.BytesIO(); s.save(b, "JPEG", quality=68)
    print("BEGIN-PICTURE"); print(base64.encodebytes(b.getvalue()).decode().strip()); print("END-PICTURE")


if sys.argv[1] == "sample":
    p = open(sys.argv[2], encoding="utf-8").read()
    print(p.replace("/*SAMPLES*/{}", json.dumps({"epub": base64.b64encode(epub()).decode(), "pdf": base64.b64encode(pdf()).decode()})))
else:
    try:
        phone(sys.argv[2], sys.argv[3], int(sys.argv[4]))
    finally:
        sheet()
    if wrong:
        sys.exit("WRONG: " + ", ".join(wrong))
