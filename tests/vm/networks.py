"""A day of Wi-Fi trouble, for tests/vm/run.py: a pretend router in a room of its
own (a network namespace), on a pretend Wi-Fi chip (mac80211_hwsim). It can be
a hotel's sign-in page, have nothing behind it, be switched off and come back.
"""
import shlex
import time

from run import desk, signed_in
from week import say, until

WIFI, KEY = "Maple House", "cedar-lamp-44"

# Answers every name with itself and every page as /run/router says:
# "full" (as NetworkManager's own page would), "portal", or "dead".
WEB_PAGES = """
import http.server
class H(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        mode = open("/run/router").read().strip()
        if mode == "dead":
            self.close_connection = True
            return
        body = b"NetworkManager is online\\n" if mode == "full" else b"<title>Welcome, please sign in</title>"
        self.send_response(200 if mode == "full" else 302)
        if mode != "full":
            self.send_header("Location", "http://10.77.0.1/welcome")
        self.send_header("X-NetworkManager-Status", "online" if mode == "full" else "no")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)
    def log_message(self, *a):
        pass
http.server.ThreadingHTTPServer(("0.0.0.0", 80), H).serve_forever()
"""


class Router:
    def __init__(self, r):
        self.r = r
        r.m.ok("modprobe mac80211_hwsim radios=2; udevadm settle; sleep 5; nmcli dev set wlan1 managed no; ip netns add home; "
               "iw phy $(cat /sys/class/net/wlan1/phy80211/name) set netns name home; sleep 2; ip netns exec home ip link set lo up; "
               f"printf '%s' {shlex.quote(WEB_PAGES)} > /run/router.py; echo full > /run/router; "
               "printf 'ctrl_interface=/run/wpa-home\\nnetwork={\\n ssid=\"%s\"\\n psk=\"%s\"\\n mode=2\\n frequency=2437\\n key_mgmt=WPA-PSK\\n proto=RSN\\n pairwise=CCMP\\n}\\n' "
               f"{shlex.quote(WIFI)} {shlex.quote(KEY)} > /run/router.conf")
        self.on()
        r.m.ok("systemd-run --collect -q -u home-web -p NetworkNamespacePath=/run/netns/home python3 /run/router.py")
        # Not held by the rules for this computer's own copy.
        loose = "$([ -d /sys/kernel/security/apparmor ] && command -v aa-exec >/dev/null && echo aa-exec -p unconfined --)"
        r.m.ok(f"systemd-run --collect -q -u home-dns -p NetworkNamespacePath=/run/netns/home {loose} dnsmasq --keep-in-foreground --conf-file=/dev/null "
               "--interface=wlan1 --bind-dynamic --dhcp-range=10.77.0.50,10.77.0.90,5m --address=/#/10.77.0.1 --no-resolv --no-hosts --pid-file= --dhcp-leasefile=/run/home.leases --user=root; sleep 2; "
               "[ \"$(systemctl is-active home-web home-dns home-wifi | sort -u)\" = active ] || { journalctl -b --no-pager -u home-web -u home-dns -u home-wifi | tail -30; false; }")

    def on(self):
        self.r.m.ok("systemctl reset-failed home-wifi 2>/dev/null; systemd-run --collect -q -u home-wifi -p NetworkNamespacePath=/run/netns/home wpa_supplicant -i wlan1 -c /run/router.conf; sleep 4; "
                    "ip netns exec home ip addr replace 10.77.0.1/24 dev wlan1")

    def off(self):
        self.r.m.ok("systemctl stop home-wifi")

    def mode(self, name):
        self.r.m.ok(f"echo {name} > /run/router")


def join(r, key):
    """As the installer does (probe::connect)."""
    return r.m.run(f"for n in $(seq 12); do nmcli -t -f SSID dev wifi list --rescan yes | grep -qxF {shlex.quote(WIFI)} && break; sleep 3; done; LC_ALL=C nmcli --wait 30 device wifi connect {shlex.quote(WIFI)} password {shlex.quote(key)} 2>&1", wait=120)


def reach(r, want, seconds=40):
    return until(r, f"[ \"$(nmcli networking connectivity check)\" = {want} ]", seconds, person=False)


def s_networks(r):
    """Wi-Fi from the installer on, a wrong password, a sign-in page, a router that goes and comes back, a VPN's leftovers."""
    r.live()
    home = Router(r)
    r.m.qmp("set_link", name="net0", up=False)
    got, said = join(r, "not-the-password")
    print(said)
    r.expect(got != 0 and ("ecrets were required" in said or "password" in said), f"a wrong password is known as one: {said.strip()[-200:]}")
    got, said = join(r, KEY)
    r.expect(got == 0, f"the right one joins, after the wrong one: {said.strip()[-300:]}")
    if got:
        say(r, "why not", "journalctl -b --no-pager -o cat -u NetworkManager -u home-dns -u home-wifi | tail -60; journalctl -b -k --no-pager -o cat | grep DENIED | tail -5", person=False)
    say(r, "joined on the stick", "nmcli -t -e no -f TYPE,FILENAME connection show --active; ls -la /etc/NetworkManager/system-connections; nmcli general", person=False)
    r.install(live=False, autologin=True)
    r.boot()
    kept = say(r, "on the new system", f"nmcli -t -f NAME,TYPE con show; stat -c '%a %U' /etc/NetworkManager/system-connections/*; grep -h ^psk= /etc/NetworkManager/system-connections/*", person=False)[1]
    r.expect("600 root" in kept and KEY in kept, "the installer's Wi-Fi is there after restarting")
    r.fetch_upgrade()
    r.m.ok("pacman -Sy", wait=200)
    new = r.stage()
    got, said = r.m.run("/var/tmp/up/discovery stage-packages networkmanager-vpn-plugin-openvpn gvfs-dnssd iw 2>&1", wait=600)
    r.check(got == 0, f"the new parts are added: {said.strip()[-300:]}")
    # Offline while an update is owed, and then the computer is restarted.
    cable = r.m.ok("nmcli -t -f NAME,TYPE con show --active | sed -n 's/:802-3-ethernet$//p' | head -1").strip()
    r.m.ok(f"nmcli con mod {shlex.quote(cable)} connection.autoconnect no")
    r.restart()
    r.check(r.version() == new, f"this build runs ({r.build()})")
    signed_in(r)
    say(r, "offline", "nmcli general; nmcli dev; timedatectl | head -4; cat /run/discovery/setup-status.json", person=False)
    r.m.ok("systemctl enable --now discovery-auto-update.timer")
    r.m.run("timeout 200 systemctl start discovery-auto-update.service", wait=220)
    said = say(r, "the weekly update, offline", "systemctl show -P SubState -P ExecMainStatus discovery-auto-update.service; ls /var/lib/discovery/weekly-update-waits; journalctl -b -u discovery-auto-update --no-pager -o cat | tail -12", person=False)[1]
    r.expect("75" in said and "No such" not in said, "it is put off, and noted")
    r.expect("isn't connected to a network" in r.m.run("discovery update --latest --anyway 2>&1", wait=300)[1], "an update asked for says that no network is connected")
    # The Wi-Fi the installer used comes back by itself.
    began = "systemctl show -P ExecMainStartTimestampMonotonic discovery-auto-update.service"
    before = r.m.ok(began).strip()
    home = Router(r)
    country = say(r, "the Wi-Fi's country", "iw reg get; cat /etc/conf.d/wireless-regdom 2>/dev/null | grep -v '^#'", person=False)[1]
    r.expect("country US" in country, "the Wi-Fi knows its country from the time zone")
    r.expect(until(r, f"nmcli -t -f NAME con show --active | grep -qxF {shlex.quote(WIFI)}", 90, person=False), "the Wi-Fi joined in the installer connects by itself")
    r.expect(reach(r, "full"), "and NetworkManager finds the internet through it")
    r.expect(until(r, f"[ \"$({began})\" != {before} ]", 40, person=False), "the update that was owed starts at once, after a restart too")
    say(r, "the services", "systemctl list-units 'discovery-*' --all --no-pager | cat; journalctl -b -u discovery-auto-update --no-pager -o cat | tail", person=False)
    until(r, "[ \"$(systemctl show -P ActiveState discovery-auto-update.service)\" != activating ] || [ \"$(systemctl show -P SubState discovery-auto-update.service)\" = auto-restart ]", 150, person=False)
    # Hotel, and nothing behind the router.
    ask = lambda: r.m.run("discovery update --latest --anyway 2>&1", wait=400)[1]
    for mode, state, words in (("portal", "portal", "sign in first"), ("dead", "limited", "no internet right now")):
        home.mode(mode)
        r.expect(reach(r, state, 60), f"NetworkManager calls it {state}")
        said = ask()
        r.expect(words in said, f"an update says why: {said.strip()[-300:]}")
    home.mode("full")
    r.expect(reach(r, "full"), "the internet is back")
    # The router restarts.
    home.off()
    time.sleep(25)
    r.expect(r.m.run(f"nmcli -t -f NAME con show --active | grep -qxF {shlex.quote(WIFI)}")[0] != 0, "the router is gone")
    home.on()
    t = time.time()
    r.expect(until(r, f"nmcli -t -f NAME con show --active | grep -qxF {shlex.quote(WIFI)}", 200, person=False), f"the Wi-Fi comes back by itself once the router does ({time.time() - t:.0f} s)")
    # A leftover kill switch, as Proton VPN makes it: NetworkManager no longer looks for the internet.
    r.m.ok("busctl set-property org.freedesktop.NetworkManager /org/freedesktop/NetworkManager org.freedesktop.NetworkManager ConnectivityCheckEnabled b false; nmcli con add type dummy ifname pvpnksintrf0 con-name pvpn-killswitch ipv4.method manual ipv4.addresses 100.85.0.1/24 ipv4.gateway 100.85.0.1 ipv4.route-metric 98 && nmcli con up pvpn-killswitch; sleep 4")
    say(r, "a kill switch left behind", "nmcli general; ip route; ip -o route get 1.1.1.1; curl -sS -m 5 http://example.com 2>&1 | head -3", person=False)
    said = ask()
    r.expect("kill switch" in said, f"an update names the kill switch: {said.strip()[-300:]}")
    # What Local AI's "fix my computer" does about it.
    r.m.ok("nmcli con delete pvpn-killswitch; sleep 3")
    say(r, "looking again", "cat /var/lib/NetworkManager/NetworkManager-intern.conf; busctl get-property org.freedesktop.NetworkManager /org/freedesktop/NetworkManager org.freedesktop.NetworkManager ConnectivityCheckEnabled", person=False)
    home.mode("portal")
    r.expect(reach(r, "portal"), "without it a sign-in page is noticed again")
    home.mode("full")
    r.expect(reach(r, "full") and r.m.run("curl -sS -m 5 http://example.com")[0] == 0, "without it the internet is back")
    # An OpenVPN file, with a server at the router.
    r.m.ok(r"""mkdir -p /run/vpn && cd /run/vpn
openssl req -x509 -newkey rsa:2048 -nodes -days 30 -subj /CN=ca -keyout ca.key -out ca.crt 2>/dev/null
for n in server client; do
  openssl req -newkey rsa:2048 -nodes -subj /CN=$n -keyout $n.key -out $n.csr 2>/dev/null
  printf "basicConstraints=CA:FALSE\nkeyUsage=digitalSignature,keyEncipherment\nextendedKeyUsage=${n}Auth\n" > $n.ext
  openssl x509 -req -in $n.csr -CA ca.crt -CAkey ca.key -CAcreateserial -days 30 -extfile $n.ext -out $n.crt 2>/dev/null
done
printf 'port 1194\nproto udp4\ndev tun9\nserver 10.99.0.0 255.255.255.0\ntopology subnet\nca ca.crt\ncert server.crt\nkey server.key\ndh none\nkeepalive 5 30\n' > server.conf
{ printf 'client\ndev tun\nproto udp\nremote 10.77.0.1 1194\nnobind\nremote-cert-tls server\n'
  echo '<ca>'; cat ca.crt; echo '</ca>'; echo '<cert>'; cat client.crt; echo '</cert>'; echo '<key>'; cat client.key; echo '</key>'; } > /home/test/work.ovpn
chown test:test /home/test/work.ovpn
systemd-run --collect -q -u home-vpn -p NetworkNamespacePath=/run/netns/home -p WorkingDirectory=/run/vpn openvpn --config server.conf; sleep 3
systemctl is-active home-vpn || { journalctl -u home-vpn --no-pager | tail; false; }""")
    got, said = desk(r, "systemd-run --user --quiet --collect --wait --pipe -- nmcli connection import type openvpn file /home/test/work.ovpn < /dev/null 2>&1", 60)
    if got:
        print("as the person:", said)
        got, said = r.m.run("cp /home/test/work.ovpn /root/; nmcli connection import type openvpn file /root/work.ovpn 2>&1")
    r.expect(got == 0, f"an OpenVPN file is taken: {said.strip()[-200:]}")
    got, said = r.m.run("nmcli --wait 40 con up work 2>&1; sleep 2; ping -c 2 -W 3 10.99.0.1", wait=90)
    r.expect(got == 0, f"and connects: {said.strip()[-300:]}")
    if got:
        say(r, "why not", "journalctl -b --no-pager -o cat -u NetworkManager -u home-vpn | tail -40; journalctl -b -k --no-pager -o cat | grep DENIED | tail", person=False)
    r.m.run("nmcli con down work")
    # Storage on the home network.
    r.m.ok(r"""cat > /run/nas.sh <<'END'
for d in /run/avahi-daemon /run/dbus; do mkdir -p $d; mount -t tmpfs tmpfs $d; done
echo attic > /proc/sys/kernel/hostname
dbus-daemon --session --address=unix:path=/run/dbus/system_bus_socket --nofork --nopidfile &
sleep 1
printf '[server]\nhost-name=attic\nuse-ipv6=no\n' > /run/nas-avahi.conf
aa-exec -p unconfined -- avahi-daemon -f /run/nas-avahi.conf --no-drop-root --no-chroot --no-rlimits &
sleep 2
exec avahi-publish -s "Attic storage" _smb._tcp 445
END
systemd-run --collect -q -u home-nas -p NetworkNamespacePath=/run/netns/home -p PrivateMounts=yes unshare --uts bash /run/nas.sh; sleep 8""")
    say(r, "on the network", "timeout 15 avahi-browse -rpt _smb._tcp; gio list network:///; gio mount -li | grep -i dns; firewall-cmd --get-active-zones", person=True)
    r.expect(until(r, "gio list -d network:/// | grep -qi attic", 40), "storage at home shows up under Networks in Files")
    r.m.ok(f"nmcli con mod {shlex.quote(cable)} connection.autoconnect yes; nmcli con up {shlex.quote(cable)}")
    r.m.run("discovery update --cancel", wait=200)
    r.healthy("after all that")


SCENARIOS = {"networks": s_networks}
