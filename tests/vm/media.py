"""Films, music, photos and calls, for tests/vm/run.py: what people play and
watch, the keys for it, a headset that is plugged in meanwhile, the screen that
has to stay on, subtitles, and a camera, microphone and shared screen in the
browser.
"""
import os
import time

from run import desk
from week import at_home, logs, say, until

# name -> how ffmpeg makes it: a moving picture with a clock, and a tone.
PIC = "-f lavfi -i testsrc2=s=640x360:r=25:d=20"
TONE = "-f lavfi -i sine=440:d=20"
FILMS = {
    "phone.mp4": "-c:v libx264 -pix_fmt yuv420p -c:a aac",
    "iphone.mov": "-c:v libx265 -pix_fmt yuv420p10le -tag:v hvc1 -x265-params log-level=1 -c:a aac",
    "bluray.mkv": "-c:v libx264 -pix_fmt yuv420p -c:a ac3",
    "uhd.mkv": "-c:v libx265 -pix_fmt yuv420p10le -x265-params log-level=1 -c:a eac3",
    "dts.mkv": "-c:v libx264 -pix_fmt yuv420p -ar 48000 -ac 2 -c:a dca -strict -2",
    "truehd.mkv": "-c:v libx264 -pix_fmt yuv420p -ar 48000 -c:a truehd -strict -2",
    "anime.mkv": "-c:v libx264 -pix_fmt yuv420p10le -c:a flac",
    "web.webm": "-c:v libvpx-vp9 -cpu-used 8 -deadline realtime -c:a libopus",
    "av1.mp4": "-c:v libsvtav1 -preset 12 -c:a aac",
    "av1.mkv": "-c:v libsvtav1 -preset 12 -pix_fmt yuv420p10le -c:a libopus",
    "dvd.mpg": "-c:v mpeg2video -b:v 2M -c:a mp2",
    "dvd.vob": "-f vob -s 720x480 -c:v mpeg2video -b:v 2M -ar 48000 -c:a ac3",
    "tv.ts": "-c:v libx264 -pix_fmt yuv420p -c:a aac",
    "camera.mts": "-f mpegts -c:v libx264 -pix_fmt yuv420p -c:a ac3",
    "old.avi": "-c:v mpeg4 -vtag XVID -c:a libmp3lame",
    "windows.wmv": "-c:v wmv2 -b:v 1M -c:a wmav2",
    "flash.flv": "-c:v libx264 -pix_fmt yuv420p -c:a aac",
    "old-phone.3gp": "-s 352x288 -c:v h263 -ar 32000 -ac 1 -c:a aac",
}
SONGS = {
    "song.mp3": "-c:a libmp3lame", "song.flac": "-c:a flac", "song.m4a": "-c:a aac", "apple.m4a": "-c:a alac", "book.m4b": "-f mp4 -c:a aac",
    "song.ogg": "-c:a libvorbis", "song.opus": "-c:a libopus", "song.wma": "-c:a wmav2", "song.wav": "-c:a pcm_s24le", "song.aiff": "-c:a pcm_s16be",
    "song.aac": "-c:a aac", "surround.ac3": "-c:a ac3", "song.wv": "-c:a wavpack", "memo.amr": "-ar 8000 -ac 1 -c:a libopencore_amrnb",
    "song.mka": "-c:a libopus", "ring.m4r": "-f ipod -c:a aac", "song.mp2": "-c:a mp2",
}
SRT = "1\n00:00:00,000 --> 00:00:19,000\nHELLO UNDER THE FILM\n"


def samples(r, films=tuple(FILMS), songs=tuple(SONGS)):
    desk(r, "mkdir -p ~/Videos ~/Music")
    r.m.ok("cat > /home/test/Videos/sidecar.srt <<'END'\n" + SRT + "END\ncp /home/test/Videos/sidecar.srt /home/test/Videos/film.srt; chown test /home/test/Videos/*.srt")
    jobs = [f"$f {PIC} {TONE} {how} {n} || echo FAILED {n}" for n, how in FILMS.items() if n in films]
    jobs += [f"$f {TONE} -metadata title='A Song' -metadata artist=Somebody {how} ~/Music/{n} || echo FAILED {n}" for n, how in SONGS.items() if n in songs]
    if songs:
      jobs += [f"$f {PIC} {TONE} -i film.srt -i film.srt -map 0 -map 1 -map 2 -map 3 -c:v libx264 -pix_fmt yuv420p -c:a aac -c:s:0 srt -c:s:1 ass -metadata:s:s:0 language=eng -metadata:s:s:1 language=spa inside.mkv || echo FAILED inside",
             f"$f {PIC} {TONE} -c:v libx264 -pix_fmt yuv420p -c:a aac -metadata:s:v:0 rotate=90 sidecar.mp4 || echo FAILED sidecar",
             "$f -f lavfi -i testsrc2=s=3840x2160:r=60:d=12 -f lavfi -i sine=440:d=12 -c:v libx264 -preset ultrafast -pix_fmt yuv420p -c:a aac uhd60.mp4 || echo FAILED 4k"]
    for j in jobs:
        got, said = desk(r, "cd ~/Videos; f='ffmpeg -hide_banner -loglevel error -nostdin -y'; " + j, 300)
        if said.strip():
            print(said.strip()[-400:], flush=True)
    say(r, "samples", "ls -la ~/Videos ~/Music")


def status(r):
    return desk(r, "playerctl -a metadata --format '{{playerName}} {{status}} {{position}} {{mpris:length}} {{title}}' 2>&1")[1].strip()


def s_play(r):
    """Films and music of every usual kind, subtitles, the play keys, and the screen that stays on."""
    r.m.sound = True
    r.m.light_sleep = True
    at_home(r, packages=("gst-plugin-va",))  # an upgrade brings it (upgrade-packages.txt)
    say(r, "what is there", "pacman -Q | grep -iE 'gst|gstreamer|pipewire|wireplumber|libva|ffmpeg|playerctl|mesa|vulkan|x26|dav1d|svt|libcamera|bluez|ldac|aptx|lc3|fdk|heif|avif|jxl|portal|cosmic'; pacman -Qi cosmic-player cosmic-settings-daemon gst-plugins-bad gst-libav pipewire-audio | grep -E '^(Name|Version|Depends|Optional|  )'; ls /usr/lib/dri/*_drv_video.so /usr/lib/spa-0.2/bluez5", person=False)
    say(r, "decoders", "gst-inspect-1.0 | grep -iE 'dec|demux|parse' | grep -iE '264|265|av1|vp9|vp8|aac|ac3|dca|dts|truehd|opus|alac|flac|mp3|mpg|mpeg|vorbis|wma|wmv|subparse|ssa|ass|pgs|dvd' | cut -c1-120; gst-inspect-1.0 va 2>&1 | head -20; gst-inspect-1.0 vaapi 2>&1 | head; gst-inspect-1.0 vulkan 2>&1 | grep dec")
    say(r, "who opens what", "for k in audio/mpeg audio/flac audio/mp4 audio/x-m4b audio/ogg audio/x-opus+ogg audio/x-ms-wma audio/x-wav audio/x-aiff audio/aac audio/ac3 audio/x-mpegurl video/mp4 video/x-matroska video/webm video/quicktime video/mp2t video/mpeg video/x-msvideo video/vnd.avi video/x-ms-wmv video/x-flv video/3gpp video/x-m4v video/ogg application/x-matroska inode/directory; do echo \"$k: $(xdg-mime query default $k) $(gio mime $k 2>/dev/null | head -1)\"; done")
    samples(r)
    for n in [f"Videos/{n}" for n in (*FILMS, "inside.mkv", "sidecar.mp4", "uhd60.mp4")] + [f"Music/{n}" for n in SONGS]:
        name = n.split("/")[1]
        kind = desk(r, f"k=$(xdg-mime query filetype ~/{n}); echo \"$k $(xdg-mime query default $k)\"")[1].strip()
        desk(r, f"(RUST_LOG=warn setsid gio open ~/{n} > /tmp/open.log 2>&1 &); sleep 6")
        a = status(r)
        r.m.shot("play-" + name.replace(".", "-"))
        time.sleep(1.5)
        b = status(r)
        say(r, name, f"echo '{kind}'; tail -c 600 /tmp/open.log")
        streams = desk(r, "wpctl status | sed -n '/Streams/,/Video/p' | grep -c 'active'")[1].strip()
        pos = [next((int(w) for w in s.split()[2:3] if w.isdigit()), 0) for s in (a, b)]
        r.expect(pos[1] > pos[0] > 0 and streams != "0", f"{name} plays: {a} | {b} | sound {streams}")
        desk(r, "pkill -u test -x cosmic-player; sleep 1")
    say(r, "how the picture is worked out", "cd ~/Videos; (timeout 9 cosmic-player uhd60.mp4 > /tmp/4k.log 2>&1 &); sleep 5; top -b -n1 | head -14; tail -3 /tmp/4k.log")

    double_clicks(r)
    awake(r)
    logs(r)


def further(was, now):
    """playerctl adds the moment since it asked to a film that says it plays, so a hair further is still standing."""
    return bool(was and now) and float(now) - float(was) > 0.5


def play_keys(r):
    """The play key goes to what played last, not to something paused before it."""
    say(r, "the service", "systemctl --user status discovery-play-keys --no-pager | head -12; cat /usr/share/dbus-1/services/*playerctld*; gst-inspect-1.0 va 2>&1 | grep -v MESA | head -12")
    # By the place in the film: cosmic-player 1.12 goes on saying "Playing" when its play key paused it.
    at = lambda n: desk(r, f"for p in $(playerctl -l); do case \"$(playerctl -p $p metadata xesam:url)\" in *{n}*) playerctl -p $p position;; esac; done")[1].strip()

    def moves():
        was = at("phone"), at("tv")
        time.sleep(1.5)
        return tuple(further(a, b) for a, b in zip(was, (at("phone"), at("tv"))))

    for on in (False, True):
        desk(r, f"systemctl --user {'start' if on else 'stop'} discovery-play-keys; cd ~; for n in phone.mp4 tv.ts; do (setsid cosmic-player ~/Videos/$n > /tmp/p.log 2>&1 &); sleep 4; [ $n != phone.mp4 ] || {{ playerctl pause; sleep 1; }}; done")
        first = moves()
        r.m.run("python3 /root/press.py 164")
        then = moves()
        r.m.run("python3 /root/press.py 164")
        last = moves()
        say(r, "players", "playerctl -l; busctl --user list | grep -i mpris")
        print("with the service" if on else "without it", first, then, last, flush=True)
        if on:
            r.expect((first, then, last) == ((False, True), (False, False), (False, True)), f"the play key stops and starts the film that plays, not the one paused before: {first} {then} {last}")
            r.m.shot("two-players")
        desk(r, "pkill -u test -x cosmic-player; sleep 1")


# Keys of a headset or keyboard that isn't QEMU's own: Bluetooth's are made the same way.
PRESS = r"""import fcntl, os, struct, sys, time
f = os.open('/dev/uinput', os.O_WRONLY)
fcntl.ioctl(f, 0x40045564, 1)
for c in (163, 164, 165, 166, 200, 201): fcntl.ioctl(f, 0x40045565, c)
fcntl.ioctl(f, 0x405c5503, struct.pack('HHHH80sI', 5, 1, 1, 1, b'Headphones (AVRCP)', 0)); fcntl.ioctl(f, 0x5501)
time.sleep(2)
for c in map(int, sys.argv[1:]):
    for v in (1, 0):
        os.write(f, struct.pack('llHHi', 0, 0, 1, c, v) + struct.pack('llHHi', 0, 0, 0, 0, 0)); time.sleep(0.1)
time.sleep(1)
"""


def s_keys(r):
    """The play keys of a keyboard and of headphones; a photo from a phone held upright."""
    r.m.sound = True
    at_home(r)
    r.m.ok("cat > /root/press.py <<'END'\n" + PRESS + "\nEND\nmodprobe uinput")
    samples(r, ["phone.mp4", "tv.ts"], [])
    desk(r, "(setsid cosmic-player ~/Videos/phone.mp4 > /tmp/p.log 2>&1 &); sleep 5")
    def moves():
        was = desk(r, "playerctl position")[1].strip()
        time.sleep(1.2)
        return further(was, desk(r, "playerctl position")[1].strip())

    r.expect(moves(), "the film plays")
    r.m.key("audioplay")
    time.sleep(1)
    r.expect(not moves(), "a keyboard's play key pauses the film")
    for name, code, plays in (("play or pause", 164, True), ("pause", 201, False), ("pause", 201, False), ("play", 200, True), ("pause", 201, False)):
        r.m.run(f"python3 /root/press.py {code}")
        now = moves()
        r.expect(now == plays, f"headphones' {name} key ({code}): plays {now}")
    say(r, "what it said", "journalctl -b --no-pager | grep -iE 'playerctl|shortcut|spawn' | tail", person=True)
    desk(r, "pkill -u test -x cosmic-player; sleep 1")
    play_keys(r)
    from run import CURL, WEB
    import shutil
    shutil.copy(os.path.join(os.path.dirname(os.path.abspath(__file__)), "samples/portrait.jpg"), os.path.join(r.a.work, "web"))
    desk(r, f"mkdir -p ~/photos; {CURL} -o ~/photos/portrait.jpg {WEB}/portrait.jpg; cp ~/photos/portrait.jpg ~/photos/second.jpg; (setsid cosmic-files ~/photos > /tmp/f.log 2>&1 &); sleep 6")
    # COSMIC's viewer and Files show a phone's photo lying on its side as of 1.12: looked at, not judged.
    r.m.shot("photo-in-files")
    desk(r, "pkill -u test -x cosmic-files; (setsid gio open ~/photos/portrait.jpg > /tmp/f.log 2>&1 &); sleep 6")
    r.m.shot("photo-open")
    logs(r)


def double_clicks(r):
    """Opened from Files, which looks for the app in a way of its own."""
    for n in ("Videos/tv.ts", "Videos/camera.mts", "Music/song.aiff", "Music/song.aac", "Music/song.opus", "Music/book.m4b", "Music/song.wma", "Music/memo.amr"):
        name = n.split("/")[1]
        desk(r, f"rm -rf ~/one; mkdir ~/one; cp ~/{n} ~/one/; (setsid cosmic-files ~/one > /tmp/f.log 2>&1 &); sleep 5")
        r.m.key("right")
        time.sleep(0.5)
        r.m.key("ret")
        time.sleep(6)
        r.expect("Playing" in status(r), f"Files opens {name}: {status(r)}")
        if "Playing" not in status(r):
            r.m.shot("files-" + name)
        desk(r, "pkill -u test -x cosmic-player; pkill -u test -x cosmic-files; sleep 1")


def dark(r):
    """What the screen does."""
    return desk(r, "cat /sys/class/drm/card*-Virtual-1/dpms /sys/class/drm/card*-Virtual-1/enabled | xargs; loginctl show-session $(loginctl list-sessions --no-legend | awk '$3==\"test\"{print $1; exit}') -p LockedHint")[1].split("\n")[0]


def awake(r):
    """The screen goes off after 20 seconds with nothing playing, and stays on during a film."""
    idle = "~/.config/cosmic/com.system76.CosmicIdle/v1"
    say(r, "idle before", f"cat {idle}/* 2>/dev/null; pgrep -a cosmic-idle")
    desk(r, f"mkdir -p {idle}; printf 'Some(20000)' > {idle}/screen_off_time; printf 'None' > {idle}/suspend_on_ac_time; sleep 1")
    r.m.key("shift")
    time.sleep(35)
    off = dark(r)
    r.m.shot("idle-nothing")
    r.expect("Off" in off or "disabled" in off, f"the screen goes off with nothing playing: {off}")

    def back():
        from run import PW
        r.m.key("shift")
        time.sleep(3)
        r.m.type(PW + "\n")
        time.sleep(4)
    back()
    r.m.shot("back")
    look = "busctl --user --no-pager introspect org.freedesktop.ScreenSaver /org/freedesktop/ScreenSaver | head -12; journalctl --user -b --no-pager | grep -iE 'inhibit|screensaver' | tail"
    say(r, "who can keep it on", look)
    for name, cmd in (("a film", "cosmic-player ~/Videos/long.mp4"), ("a song", "cosmic-player ~/Music/long.mp3")):
        desk(r, "cd ~/Videos; [ -e long.mp4 ] || ffmpeg -loglevel error -nostdin -stream_loop 6 -i phone.mp4 -c copy long.mp4; [ -e ~/Music/long.mp3 ] || ffmpeg -loglevel error -nostdin -stream_loop 6 -i ~/Music/song.mp3 -c copy ~/Music/long.mp3")
        desk(r, f"(setsid {cmd} > /tmp/p.log 2>&1 &); sleep 3")
        r.m.key("shift")
        time.sleep(40)
        now = dark(r)
        say(r, name, f"echo '{now}'; tail -3 /tmp/p.log")
        r.m.shot("idle-" + name.split()[-1])
        print("PLAYING", status(r))
        if name == "a film":
            r.expect("On" in now, f"the screen stays on during {name}: {now}")
            desk(r, "playerctl pause")
            time.sleep(35)
            print("paused for 35 s:", dark(r))
        desk(r, "pkill -u test -x cosmic-player; sleep 1")
        back()


def s_sound(r):
    """A headset is plugged in while something plays, and taken out again; a second one; the microphone."""
    r.m.sound = True
    at_home(r)
    desk(r, "(setsid sh -c 'gst-launch-1.0 audiotestsrc wave=ticks is-live=true ! audioconvert ! audioresample ! pulsesink' > /tmp/tone.log 2>&1 &); sleep 3")
    look = "wpctl status | sed -n '/^Audio/,/^Video/p'; pw-link -l | grep -A2 -i gst; wpctl get-volume @DEFAULT_AUDIO_SINK@"
    say(r, "playing", look + "; cat /tmp/tone.log")
    name = lambda: desk(r, "wpctl inspect @DEFAULT_AUDIO_SINK@ | grep node.name; pw-link -l | grep -B1 -i 'gst' | grep -i alsa_output | head -1")[1].replace("\n", " ")
    first = name()
    for n in (1, 2):
        r.m.qmp("device_add", driver="usb-audio", id=f"head{n}", audiodev="a0", bus="xhci.0")
        time.sleep(6)
        now = name()
        r.m.shot(f"headset-{n}")
        say(r, f"headset in, time {n}", look)
        r.expect("usb" in now.split("node.name")[1].split()[1], f"sound goes to a headset by itself: {now}")
        r.expect(desk(r, "wpctl get-volume @DEFAULT_AUDIO_SINK@")[1].strip() != "", "it has a volume")
        r.m.qmp("device_del", id=f"head{n}")
        time.sleep(5)
        now = name()
        say(r, f"headset out, time {n}", look)
        r.expect(now == first, f"and back to the speakers: {now}")
    # Chosen by hand: it stays chosen.
    r.m.qmp("device_add", driver="usb-audio", id="head3", audiodev="a0", bus="xhci.0")
    time.sleep(6)
    say(r, "speakers chosen", "id=$(wpctl status | sed -n '/Sinks/,/Sources/p' | grep -i built | grep -oE '[0-9]+\\.' | head -1 | tr -d .); wpctl set-default $id; sleep 2; " + look)
    r.m.qmp("device_del", id="head3")
    time.sleep(4)
    r.m.qmp("device_add", driver="usb-audio", id="head4", audiodev="a0", bus="xhci.0")
    time.sleep(6)
    say(r, "in again after the speakers were chosen", look)
    desk(r, "(setsid cosmic-settings sound > /tmp/s.log 2>&1 &); sleep 9")
    r.m.shot("sound-page")
    say(r, "crackles", "journalctl --user -b --no-pager -u pipewire -u wireplumber -u pipewire-pulse | tail -40; pw-top -b -n 2 | tail -12")
    logs(r)


PAGE = r"""<!doctype html><title>t</title><style>body{margin:0;background:#234}#b{position:fixed;inset:0;font:40px sans-serif;width:100%;height:60%}video{width:300px;height:170px}</style>
<button id=b autofocus>press</button><div style="position:fixed;bottom:0" id=v></div><script>
const say=(...w)=>fetch('/log',{method:'POST',body:w.join(' ')});
const wait=ms=>new Promise(d=>setTimeout(d,ms));
onerror=e=>say('error',e);
(async()=>{
 const v=document.createElement('video');
 for(const t of ['video/mp4; codecs="avc1.64002a, mp4a.40.2"','video/mp4; codecs="hvc1.2.4.L153.B0"','video/mp4; codecs="av01.0.08M.08"','video/webm; codecs="vp9, opus"','video/x-matroska','audio/mpeg','audio/flac','audio/mp4; codecs="ec-3"','audio/ogg; codecs=opus','application/vnd.apple.mpegurl'])
  say('can',t,'=>',v.canPlayType(t)||'NO','mse',window.MediaSource&&MediaSource.isTypeSupported(t));
 for(const [k,c] of [['com.widevine.alpha','video/mp4; codecs="avc1.42E01E"'],['org.w3.clearkey','video/mp4; codecs="avc1.42E01E"']])
  try{const a=await navigator.requestMediaKeySystemAccess(k,[{initDataTypes:['cenc'],videoCapabilities:[{contentType:c,robustness:''}]}]);await a.createMediaKeys();say('drm',k,'yes')}catch(e){say('drm',k,e)}
 if(location.hash=='#films')for(const n of ['phone.mp4','iphone.mov','uhd.mkv','web.webm','av1.mp4','av1.mkv','bluray.mkv','sidecar.mp4']){
  const f=document.createElement('video');f.src='/Videos/'+n;document.getElementById('v').replaceChildren(f);
  try{await f.play();await wait(3000);const q=f.getVideoPlaybackQuality();say('film',n,f.currentTime.toFixed(1),f.videoWidth+'x'+f.videoHeight,'dropped',q.droppedVideoFrames,'of',q.totalVideoFrames)}catch(e){say('film',n,'FAILED',e,f.error&&f.error.message)}f.pause()}
 say('devices',(await navigator.mediaDevices.enumerateDevices()).map(d=>d.kind+':'+d.label).join(', '));
 say('ready');
})();
const show=async(n,s)=>{const f=document.createElement('video');f.muted=true;f.srcObject=s;document.getElementById('v').appendChild(f);await f.play();await wait(3000);
 const c=document.createElement('canvas');c.width=64;c.height=36;const x=c.getContext('2d');x.drawImage(f,0,0,64,36);const d=x.getImageData(0,0,64,36).data;let u=new Set();for(let i=0;i<d.length;i+=4)u.add(d[i]>>4|d[i+1]>>4<<4|d[i+2]>>4<<8);
 say(n,'works',s.getTracks().map(t=>t.kind+':'+t.label+':'+t.muted).join(', '),f.videoWidth+'x'+f.videoHeight,'colours',u.size,'at',f.currentTime.toFixed(1))};
let n=0;b.onclick=async()=>{n++;say('pressed',n);try{
 if(n==1)await show('camera',await navigator.mediaDevices.getUserMedia({video:true,audio:true}));
 else await show('screen',await navigator.mediaDevices.getDisplayMedia({video:true,audio:n>2}))}catch(e){say(n==1?'camera':'screen','FAILED',e)}};
</script>"""
SERVER = r"""import http.server, os
class H(http.server.SimpleHTTPRequestHandler):
    def log_message(self, *a): pass
    def do_POST(self):
        with open('/tmp/web.log', 'ab') as f: f.write(self.rfile.read(int(self.headers['Content-Length'])) + b'\n')
        self.send_response(204); self.end_headers()
os.chdir('/home/test')
http.server.ThreadingHTTPServer(('127.0.0.1', 8123), H).serve_forever()
"""


def s_calls(r):
    """The browser: what it plays, the camera and microphone, sharing the screen; recording it."""
    r.m.sound = True
    at_home(r)
    until(r, "flatpak list --app --columns=application | grep -q zen", 400)
    say(r, "zen", "flatpak info app.zen_browser.zen; flatpak info --show-permissions app.zen_browser.zen; flatpak list --columns=application,branch,version", person=False)
    say(r, "a camera", "modprobe vivid n_devs=1 node_types=0x1 2>&1; sleep 3; ls -la /dev/video* /dev/media*; lsmod | grep -E 'vivid|uvc|v4l'; modinfo v4l2loopback 2>&1 | head -2", person=False)
    say(r, "camera, as the sound server sees it", "wpctl status | sed -n '/^Video/,/^Settings/p'; cat /usr/share/xdg-desktop-portal/*portals.conf; ls /usr/share/xdg-desktop-portal/portals; busctl --user get-property org.freedesktop.portal.Desktop /org/freedesktop/portal/desktop org.freedesktop.portal.Camera IsCameraPresent; busctl --user get-property org.freedesktop.portal.Desktop /org/freedesktop/portal/desktop org.freedesktop.portal.ScreenCast AvailableSourceTypes; busctl --user get-property org.freedesktop.portal.Desktop /org/freedesktop/portal/desktop org.freedesktop.portal.ScreenCast version")
    samples(r)
    r.m.ok("cat > /home/test/page.html <<'END'\n" + PAGE + "\nEND\ncat > /home/test/web.py <<'END'\n" + SERVER + "\nEND\nchown test /home/test/page.html /home/test/web.py")
    desk(r, "(setsid python3 ~/web.py > /tmp/py.log 2>&1 &); sleep 1")
    desk(r, "(setsid flatpak run app.zen_browser.zen about:blank > /tmp/zen.log 2>&1 &); sleep 30")
    r.m.shot("zen")
    say(r, "playing with the graphics chip", "flatpak run --command=sh app.zen_browser.zen -c 'ls /usr/lib/x86_64-linux-gnu/GL/default/lib/dri/*video* /usr/lib/x86_64-linux-gnu/dri/intel-vaapi-driver 2>&1 | head'")

    def zen(where, *prefs):
        """Started again with these settings, in a full window."""
        mine = "".join(f'user_pref("{k}", {v});\\n' for k, v in (("media.autoplay.default", "0"), ("zen.welcome-screen.seen", "true"), *prefs))
        desk(r, f"flatpak kill app.zen_browser.zen; sleep 3; for d in ~/.var/app/app.zen_browser.zen/.zen/*/; do printf '{mine}' > \"$d/user.js\"; done; : > /tmp/web.log; (setsid flatpak run app.zen_browser.zen --new-window {where} > /tmp/zen.log 2>&1 &)")
    desk(r, "mkdir -p ~/.config/cosmic/com.system76.CosmicComp/v1; cd ~/.config/cosmic/com.system76.CosmicComp/v1; printf %s '(state: Enabled, acceleration: Some((profile: Some(Flat), speed: 0.0)))' > x.new; mv x.new input_default")
    page = "http://localhost:8123/page.html"
    zen(page + "#films", ("media.eme.enabled", "true"))
    until(r, "grep -q ready /tmp/web.log", 150)
    r.m.shot("zen-films")
    got, said = say(r, "the browser says", "cat /tmp/web.log; tail -5 /tmp/zen.log")
    r.expect(said.count("film ") >= 8 and "FAILED" not in said, "the browser plays every film")
    time.sleep(40)
    desk(r, ": > /tmp/web.log")
    zen(page, ("media.eme.enabled", "true"))
    until(r, "grep -q ready /tmp/web.log", 90)
    got, said = say(r, "protected films", "cat /tmp/web.log; find ~/.var/app/app.zen_browser.zen/.zen -ipath '*widevine*' | head")
    print("WIDEVINE", "drm com.widevine.alpha yes" in said)
    # The camera: asked the first time, then allowed.
    r.m.key("ret")
    time.sleep(5)
    r.m.shot("camera-asked")
    say(r, "camera", "cat /tmp/web.log")
    zen(page, ("media.navigator.permission.disabled", "true"))
    until(r, "grep -q ready /tmp/web.log", 90)
    time.sleep(3)
    r.m.shot("before-camera")
    r.m.key("ret")
    time.sleep(8)
    r.m.shot("camera-two")
    got, said = say(r, "camera, always allowed", "cat /tmp/web.log; wpctl status | grep -A8 Streams")
    r.expect("camera works" in said, "a camera and microphone work in the browser")
    for n in (1, 2):
        r.m.key("ret")
        time.sleep(6)
        r.m.shot(f"share-asked-{n}")
        r.m.press(640, 400)
        time.sleep(1)
        r.m.shot(f"share-picked-{n}")
        r.m.key("ret")
        time.sleep(8)
        r.m.shot(f"shared-{n}")
        got, said = say(r, "sharing", "cat /tmp/web.log; journalctl --user -b --no-pager | grep -iE 'portal|screencast|pipewire' | tail -12")
    r.expect("screen works" in said, "the screen can be shared")
    desk(r, "flatpak kill app.zen_browser.zen; sleep 1")
    # Snapshot, the camera app, and GNOME's way of recording.
    say(r, "camera app", "timeout 300 flatpak install -y --noninteractive flathub org.gnome.Snapshot 2>&1 | tail -2", person=False, wait=320)
    desk(r, "(setsid flatpak run org.gnome.Snapshot > /tmp/snap.log 2>&1 &); sleep 12")
    r.m.shot("camera-app")
    say(r, "camera app", "tail /tmp/snap.log; flatpak permission-show org.gnome.Snapshot; flatpak permissions devices")
    logs(r)


SCENARIOS = {"media-play": s_play, "media-sound": s_sound, "media-calls": s_calls, "media-keys": s_keys}
