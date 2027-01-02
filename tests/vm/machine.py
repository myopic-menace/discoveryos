"""A virtual computer for testing DiscoveryOS: the real ISO, the real boot
loader, the real drive lock. Only the Python standard library and QEMU.

Commands run inside through a small helper that the virtual computer's
firmware hands to systemd (system credentials, `man systemd.system-credentials`).
Nothing on the ISO or on the installed system is changed for the tests.
"""
import base64
import json
import os
import re
import shutil
import socket
import subprocess
import time

HERE = os.path.dirname(os.path.abspath(__file__))

# Answers one command per line on the second serial port.
AGENT = r"""[Unit]
Description=Test helper
DefaultDependencies=no
ConditionPathExists=!/etc/initrd-release
After=systemd-remount-fs.service systemd-tmpfiles-setup-dev.service
Conflicts=shutdown.target
IgnoreOnIsolate=yes
[Service]
Type=exec
Environment=HOME=/root TERM=dumb PATH=/usr/local/bin:/usr/bin
ExecStart=/usr/bin/bash -c 'stty -F /dev/ttyS1 115200 raw -echo; exec 3<>/dev/ttyS1; echo "@HELLO $$(cat /proc/sys/kernel/random/boot_id)" >&3; while read -r tag id cmd <&3; do [ "$$tag" = @RUN ] || continue; out=$$(setsid bash -c "$$(echo "$$cmd" | base64 -d)" 2>&1 </dev/null | tail -c 200000 | base64 -w0; exit $${PIPESTATUS[0]}); echo "@OUT $$id $$? $$out" >&3; done'
Restart=always
"""
# Says when the drive's password is being asked for (inside the startup image).
ASKING = r"""[Unit]
Description=Test helper: the password is being asked for
DefaultDependencies=no
ConditionPathExists=/etc/initrd-release
[Service]
Type=simple
ExecStart=/bin/sh -c 'while :; do for f in /run/systemd/ask-password/ask.*; do [ -e "$$f" ] && [ "$$f" != "$$was" ] && was=$$f && echo "@ASK $$f" > /dev/ttyS1; done; sleep 0.3; done'
"""
DROPIN = "[Unit]\nWants=%s\n"

KEYS = {"\t": "tab", " ": "spc", "-": "minus", "\n": "ret", ".": "dot", "\x1b": "esc", "/": "slash", ",": "comma", ";": "semicolon", "'": "apostrophe",
        "=": "equal", "`": "grave_accent", "\\": "backslash", "[": "bracket_left", "]": "bracket_right"}
SHIFTED = {":": "semicolon", "?": "slash", "_": "minus", "+": "equal", "~": "grave_accent", "|": "backslash", '"': "apostrophe", "<": "comma", ">": "dot",
           "!": "1", "@": "2", "#": "3", "$": "4", "%": "5", "^": "6", "&": "7", "*": "8", "(": "9", ")": "0"}
# Where Colemak's letters are, by the names of a US keyboard's keys.
COLEMAK = dict(zip("qwfpgjluy;" "arstdhneio" "zxcvbkm", "qwertyuiop" "asdfghjkl;" "zxcvbnm"))


class Trouble(Exception):
    pass


class Machine:
    def __init__(self, folder, disk_gb=40, memory=4096, name="vm", secure=False):
        self.dir = folder
        os.makedirs(folder, exist_ok=True)
        self.name = name
        self.memory = memory
        # Firmware that can enforce Secure Boot (without keys: "setup mode"), and a security chip.
        self.secure = secure
        self.tpm = None
        self.disk = os.path.join(folder, "disk.qcow2")
        self.vars = os.path.join(folder, "vars.fd")
        # A graphics card that draws for itself (virgl). It needs a screen to
        # draw on: run under xvfb-run. Without it, the desktop finds no
        # graphics card it can use, and COSMIC draws with the processor.
        self.graphics = False
        # Sleeps the way laptops do (s2idle): the firmware here starts over instead of waking from the deeper kind.
        self.light_sleep = False
        self.tablet = False  # a pointer that goes straight to a place (comeback.py)
        # A real USB stick: this file is the stick, and the drive is there from
        # the start. Its size on the screen, and a mouse that goes where it is told.
        self.stick = None
        self.screen = None
        self.firmware = "/usr/share/OVMF/OVMF_CODE_4M" + (".secboot" if secure else "") + ".fd"
        self.proc = None
        self.buf = b""
        self.n = 0
        self.shots = 0
        # Other drives in it: (name, GB). They come up as /dev/disk/by-id/virtio-NAME.
        self.others = []
        # The keyboard the person types on: letter -> key (COLEMAK). Empty: a US one.
        self.keys = {}
        # Screens that can be connected (second_screen), the first one always is.
        self.screens = 1
        # Speakers and a microphone, as a sound card on the board has them (silent).
        self.sound = False
        self.kvm = os.access("/dev/kvm", os.W_OK)
        self.slow = 1 if self.kvm else 8
        if not os.path.exists(self.disk):
            subprocess.run(["qemu-img", "create", "-q", "-f", "qcow2", self.disk, f"{disk_gb}G"], check=True)
        if not os.path.exists(self.vars):
            shutil.copy("/usr/share/OVMF/OVMF_VARS_4M.fd", self.vars)
        for unit, text in {
            "systemd.extra-unit.vmtest.service": AGENT,
            "systemd.extra-unit.vmtest-ask.service": ASKING,
            "systemd.unit-dropin.basic.target~vmtest": DROPIN % "vmtest.service",
            "systemd.unit-dropin.sysinit.target~vmtest": DROPIN % "vmtest-ask.service",
        }.items():
            with open(os.path.join(folder, unit + ".smbios"), "w") as f:
                f.write(f"io.systemd.credential.binary:{unit}={base64.b64encode(text.encode()).decode()}")

    # ------------------------------------------------------------ power

    def start(self, iso=None, network=True, extra=()):
        if self.proc:
            raise Trouble("already running")
        self.buf = b""
        for s in ("qmp", "serial"):
            path = os.path.join(self.dir, s)
            if os.path.exists(path):
                os.unlink(path)
        # A plain mouse: the VMware one swallows moves sent to it (nudge).
        a = ["qemu-system-x86_64", "-name", self.name, "-machine", "q35,vmport=off" + (",smm=on" if self.secure else ""), "-accel", "kvm" if self.kvm else "tcg,thread=multi",
             "-cpu", "host" if self.kvm else "max", "-smp", "4", "-m", str(self.memory),
             "-drive", f"if=pflash,format=raw,readonly=on,file={self.firmware}",
             "-drive", f"if=pflash,format=raw,file={self.vars}",
             "-drive", f"if=none,id=d0,file={self.disk},cache=writeback,discard=unmap", "-device", "pcie-root-port,id=port1,chassis=1,slot=1",
             "-device", "qemu-xhci,id=xhci", *(["-device", "usb-tablet,bus=xhci.0"] if self.tablet else []),
             *(["-device", "virtio-vga-gl", "-display", "gtk,gl=on"] if self.graphics else
                 ["-vga", "none", "-device", f"virtio-vga,id=video0,max_outputs={self.screens}", "-display", "none", *(i for n in range(2, self.screens + 1) for i in ("-vnc", f"unix:{self.dir}/screen{n},display=video0,head={n - 1}"))] if self.screens > 1 else ["-vga", "virtio", "-display", "none"]), "-device", "virtio-rng-pci",
             *(["-global", "ICH9-LPC.disable_s3=1"] if self.light_sleep else []),
             "-chardev", f"socket,id=s1,path={self.dir}/serial,server=on,wait=off",
             "-serial", f"file:{self.dir}/console.log", "-serial", "chardev:s1",
             "-qmp", f"unix:{self.dir}/qmp,server=on,wait=off",
             "-nic", "user,id=net0,model=virtio-net-pci" if network else "none"]
        if self.sound:
            a += ["-audiodev", "none,id=a0", "-device", "ich9-intel-hda", "-device", "hda-duplex,audiodev=a0"]
        if self.secure:
            state = os.path.join(self.dir, "tpm")
            os.makedirs(state, exist_ok=True)
            self._stop_tpm()
            self.tpm = subprocess.Popen(["swtpm", "socket", "--tpm2", "--tpmstate", f"dir={state}", "--ctrl", f"type=unixio,path={self.dir}/tpm.sock"])
            for _ in range(100):
                if os.path.exists(f"{self.dir}/tpm.sock"):
                    break
                time.sleep(0.05)
            a += ["-global", "driver=cfi.pflash01,property=secure,value=on", "-chardev", f"socket,id=tpm,path={self.dir}/tpm.sock",
                  "-tpmdev", "emulator,id=tpm0,chardev=tpm", "-device", "tpm-crb,tpmdev=tpm0"]
        for f in sorted(os.listdir(self.dir)):
            if f.endswith(".smbios"):
                a += ["-smbios", f"type=11,path={self.dir}/{f}"]
        # No start order from outside (bootindex): the firmware would then drop
        # entries of its own, "DiscoveryOS" among them. To start from the USB
        # stick, the drive is plugged in once the stick's system runs.
        self.disk_in = not iso
        if self.screen:
            a += ["-device", "usb-tablet,bus=xhci.0", "-global", f"virtio-vga.xres={self.screen[0]}", "-global", f"virtio-vga.yres={self.screen[1]}"]
        if self.stick:
            a += ["-drive", f"if=none,id=stick,format=raw,file={self.stick}", "-device", "usb-storage,id=stick,drive=stick,removable=on,bus=xhci.0"]
        if iso:
            a += ["-drive", f"if=none,id=cd,media=cdrom,readonly=on,file={iso}", "-device", "ide-cd,drive=cd"]
        else:
            a += ["-device", "nvme,id=nv,drive=d0,serial=vmtest,bus=port1"]
        for name, gb in self.others:
            path = os.path.join(self.dir, f"{name}.qcow2")
            if not os.path.exists(path):
                subprocess.run(["qemu-img", "create", "-q", "-f", "qcow2", path, f"{gb}G"], check=True)
            a += ["-drive", f"if=none,id=o-{name},file={path},cache=writeback,discard=unmap", "-device", f"virtio-blk-pci,drive=o-{name},serial={name}"]
        self.err = open(os.path.join(self.dir, "qemu.log"), "ab")
        self.proc = subprocess.Popen(a + list(extra), stderr=self.err, stdout=self.err)
        self.serial = self._connect("serial")
        self.serial.setblocking(False)
        self.qmp_sock = self._connect("qmp")
        self.qmp_file = self.qmp_sock.makefile("rw")
        self.qmp_file.readline()
        self.qmp("qmp_capabilities")
        self.boot_id = None

    def plug_in_disk(self):
        if not self.disk_in:
            self.qmp("device_add", driver="nvme", id="nv", drive="d0", serial="vmtest", bus="port1")
            self.disk_in = True
            self.ok("for n in $(seq 60); do [ -b /dev/nvme0n1 ] && break; sleep 0.5; done; udevadm settle; [ -b /dev/nvme0n1 ]")

    def _connect(self, name):
        for _ in range(100):
            try:
                s = socket.socket(socket.AF_UNIX)
                s.connect(os.path.join(self.dir, name))
                return s
            except OSError:
                if self.proc.poll() is not None:
                    raise Trouble("QEMU did not start: " + open(os.path.join(self.dir, "qemu.log")).read()[-2000:])
                time.sleep(0.1)
        raise Trouble("QEMU does not answer")

    def qmp(self, cmd, **args):
        self.qmp_file.write(json.dumps({"execute": cmd, "arguments": args}) + "\n")
        self.qmp_file.flush()
        while True:
            line = self.qmp_file.readline()
            if not line:
                raise Trouble("the virtual computer is gone")
            r = json.loads(line)
            if "error" in r:
                raise Trouble(f"{cmd}: {r['error']}")
            if "return" in r:
                return r["return"]

    def _stop_tpm(self):
        if self.tpm:
            self.tpm.terminate()
            self.tpm.wait()
            self.tpm = None
        if os.path.exists(f"{self.dir}/tpm.sock"):
            os.unlink(f"{self.dir}/tpm.sock")

    def pull_plug(self):
        """Power cut."""
        if self.proc:
            self.proc.kill()
            self.proc.wait()
            self.proc = None

    def off(self, wait=240):
        """Shut down the way the power menu does, and wait until it is off."""
        self.tell("systemctl poweroff")
        self.wait_off(wait)

    def wait_off(self, wait=240):
        try:
            self.proc.wait(wait * self.slow)
        except subprocess.TimeoutExpired:
            self.shot("does-not-switch-off")
            raise Trouble("the computer did not switch off")
        self.proc = None

    def reset(self):
        """The reset button."""
        self.qmp("system_reset")
        self.boot_id = None

    # ------------------------------------------------------------ what gets plugged in

    def make_stick(self, name, gb=2):
        """A USB stick, empty. plug() puts it in, pull() takes it out, again and again."""
        path = os.path.join(self.dir, f"{name}.qcow2")
        subprocess.run(["qemu-img", "create", "-q", "-f", "qcow2", path, f"{gb}G"], check=True)
        self.qmp("blockdev-add", **{"driver": "qcow2", "node-name": f"s-{name}", "discard": "unmap", "file": {"driver": "file", "filename": path}})

    def plug(self, name, wait=20):
        self.qmp("device_add", driver="usb-storage", id=f"u-{name}", drive=f"s-{name}", serial=name, removable=True, bus="xhci.0")
        dev = f"/dev/disk/by-id/usb-QEMU_QEMU_HARDDISK_{name}-0:0"
        self.ok(f"for n in $(seq {wait * 2}); do [ -b {dev} ] && break; sleep 0.5; done; udevadm settle; [ -b {dev} ]")
        return self.ok(f"readlink -f {dev}").strip()

    def pull(self, name):
        self.qmp("device_del", id=f"u-{name}")
        time.sleep(3)

    def second_screen(self, n, on, size=(1600, 900)):
        """Screen `n` is plugged in, or taken away. A window onto it that says how big it is does that (VNC's own message)."""
        import socket
        import struct
        s = socket.socket(socket.AF_UNIX)
        s.settimeout(10)
        s.connect(f"{self.dir}/screen{n}")
        try:
            f = s.makefile("rb")
            f.read(12)
            s.sendall(b"RFB 003.008\n")
            f.read(f.read(1)[0])
            s.sendall(b"\x01")
            f.read(4)
            s.sendall(b"\x01")
            head = f.read(24)
            f.read(struct.unpack(">I", head[20:24])[0])
            w, h = size if on else (0, 0)
            s.sendall(struct.pack(">BxHHBx", 251, w, h, 1) + struct.pack(">IHHHHI", 0, 0, 0, w, h, 0))
            time.sleep(1)
        finally:
            s.close()
        time.sleep(4)

    # ------------------------------------------------------------ screen and keys

    def shot(self, name, screen=0):
        self.shots += 1
        path = os.path.join(self.dir, f"{self.shots:02d}-{name}.png")
        try:
            self.qmp("screendump", filename=path, format="png", **({"device": "video0", "head": screen} if self.screens > 1 else {}))
        except (Trouble, OSError, ValueError):
            return None
        return path

    def key(self, *codes):
        self.qmp("send-key", keys=[{"type": "qcode", "data": c} for c in codes])
        time.sleep(0.12)

    def type(self, text):
        for c in text:
            self.key(*self.keys_for(c))

    def keys_for(self, c):
        """The keys to press for this letter, on the person's own keyboard."""
        if c.lower() in self.keys:
            at = self.keys[c.lower()]
            return (*(["shift"] if c.isupper() else []), KEYS.get(at, at))
        if c == ":" and ";" in self.keys:
            return ("shift", self.keys[";"])
        if c.isupper():
            return ("shift", c.lower())
        return ("shift", SHIFTED[c]) if c in SHIFTED else (KEYS.get(c, c),)

    def with_super(self, *c):
        """A shortcut of the desktop: Super and that letter."""
        self.key("meta_l", *c[:-1], *self.keys_for(c[-1]))

    def nudge(self, dx, dy):
        """The person's own mouse moves a little."""
        self.qmp("input-send-event", events=[{"type": "rel", "data": {"axis": a, "value": v}} for a, v in (("x", dx), ("y", dy))])
        time.sleep(0.05)

    def press(self, x, y):
        """The person's own mouse goes to a place on the screen and presses there
        (with acceleration switched off, and from a corner)."""
        for _ in range(40):
            self.nudge(-100, -100)
        for i in range(max(x, y) // 50 + 1):
            step = [min(50, max(0, v - 50 * i)) for v in (x, y)]
            self.nudge(*step)
        time.sleep(0.4)
        for down in (True, False):
            self.qmp("input-send-event", events=[{"type": "btn", "data": {"button": "left", "down": down}}])
            time.sleep(0.12)

    def click_low(self):
        """A click near the bottom, a little right of the middle: where Local AI's box for questions is."""
        for _ in range(30):
            self.nudge(-120, 120)
        for _ in range(112):
            self.nudge(8, 0)
        for _ in range(10):
            self.nudge(0, -8)
        for down in (True, False):
            self.qmp("input-send-event", events=[{"type": "btn", "data": {"button": "left", "down": down}}])
            time.sleep(0.1)
        time.sleep(0.5)

    # ------------------------------------------------------------ talking to the system inside

    def _line(self, until):
        while b"\n" not in self.buf:
            if self.proc.poll() is not None:
                raise Trouble("the virtual computer switched off")
            if time.time() > until:
                return None
            try:
                d = self.serial.recv(65536)
                if d:
                    self.buf += d
                    continue
            except BlockingIOError:
                pass
            time.sleep(0.05)
        line, self.buf = self.buf.split(b"\n", 1)
        with open(os.path.join(self.dir, "serial.log"), "ab") as f:
            f.write(line[:300] + b"\n")
        line = line.decode(errors="replace").strip("\r")
        # The firmware and the kernel may have written to the port just before.
        return line[line.find("@"):] if "@" in line else line

    def wait_for(self, *tags, wait=120):
        until = time.time() + wait * self.slow
        while True:
            line = self._line(until)
            if line is None:
                return None
            if line.startswith("@HELLO"):
                self.boot_id = line.split()[1]
            for t in tags:
                if line.startswith(t):
                    return line

    def up(self, password=None, wait=240):
        """Wait until the system answers, typing the drive's password when asked.
        A list is typed one after the other, one each time it is asked."""
        guesses = [password] if isinstance(password, str) else list(password or [])
        until = time.time() + wait * self.slow
        typed = False
        while time.time() < until:
            left = (until - time.time()) / self.slow
            got = self.wait_for("@ASK", "@HELLO", wait=min(left, 30) if typed else left)
            if got is None and not typed:
                break
            if got and got.startswith("@HELLO"):
                return self.boot_id
            if password is None:
                raise Trouble("a password was asked for")
            if got and typed and len(guesses) > 1:
                guesses.pop(0)
            password = guesses[0]
            if got is None:
                # The question was there before its screen, and the keys went nowhere.
                for _ in range(len(password)):
                    self.key("backspace")
            time.sleep(2.5 * min(self.slow, 3))
            self.shot("unlock")
            self.type(password + "\n")
            typed = got is not None
        self.shot("does-not-start")
        raise Trouble(f"the system did not start (last heard: {self.buf[-300:]!r})")

    def tell(self, cmd):
        """Run a command without waiting for its answer."""
        self.n += 1
        self.serial.setblocking(True)
        self.serial.sendall(f"@RUN {self.n} {base64.b64encode(cmd.encode()).decode()}\n".encode())
        self.serial.setblocking(False)
        return self.n

    def run(self, cmd, wait=120):
        """(exit code, output)"""
        n = self.tell(cmd)
        until = time.time() + wait * self.slow
        while True:
            line = self._line(until)
            if line is None:
                self.shot("no-answer")
                raise Trouble(f"no answer to: {cmd}")
            m = re.match(rf"@OUT {n} (\d+) ?(.*)", line)
            if m:
                return int(m[1]), base64.b64decode(m[2]).decode(errors="replace")
            if line.startswith("@HELLO"):
                self.boot_id = line.split()[1]
                raise Trouble(f"the helper started over during: {cmd}")

    def ok(self, cmd, wait=120):
        code, out = self.run(cmd, wait)
        if code != 0:
            raise Trouble(f"'{cmd}' returned {code}:\n{out[-3000:]}")
        return out

    # ------------------------------------------------------------ the drive while it is off

    def save(self, name):
        """Keep the drive and the firmware settings as they are now."""
        assert self.proc is None
        subprocess.run(["qemu-img", "snapshot", "-c", name, self.disk], check=True)
        shutil.copy(self.vars, f"{self.vars}.{name}")

    def go_to(self, name):
        assert self.proc is None
        subprocess.run(["qemu-img", "snapshot", "-a", name, self.disk], check=True)
        shutil.copy(f"{self.vars}.{name}", self.vars)
