#!/usr/bin/env bash
# Checks Power Saver on battery (build 5.12): iso/airootfs/usr/lib/discovery/bin/power-auto
# The checks are single-quoted on purpose: check() evaluates them later.
# shellcheck disable=SC2016
set -euo pipefail
cd "$(dirname "$0")/.."
T="$(mktemp -d)"; trap 'rm -rf "$T"' EXIT
pass=0
check() { if eval "$2"; then pass=$((pass + 1)); printf '  ok   %s\n' "$1"; else printf '  FAIL %s\n' "$1"; exit 1; fi; }
PS="$T/ps"; mkdir -p "$PS/ACAD" "$PS/BAT1" "$PS/hidpp_battery_0" "$T/etc/discovery"
echo Mains > "$PS/ACAD/type"; echo Battery > "$PS/BAT1/type"; echo System > "$PS/BAT1/scope"
echo Battery > "$PS/hidpp_battery_0/type"; echo Device > "$PS/hidpp_battery_0/scope"
echo balanced > "$T/profile"
cat > "$T/ppc" <<P
#!/bin/sh
case "\$1" in get) cat "$T/profile" ;; set) echo "\$2" > "$T/profile" ;; esac
P
chmod 755 "$T/ppc"
run() { DISCOVERY_DMI="$T/dmi" DISCOVERY_ROOT="$T" DISCOVERY_POWER_SUPPLY="$PS" DISCOVERY_TEST_PPC="$T/ppc" DISCOVERY_POWER_RUN="$T/run/booted" bash iso/airootfs/usr/lib/discovery/bin/power-auto >/dev/null; }
AC=ACAD
plug() { echo "$1" > "$PS/$AC/online"; }
reboot() { rm -f "$T/run/booted"; }
prof() { [ "$(cat "$T/profile")" = "$1" ]; }

plug 1; run
check "plugged in at startup: Balanced is left alone" 'prof balanced'
plug 0; run
check "unplugged: Power Saver" 'prof power-saver'
plug 1; run
check "plugged in again: back to Balanced" 'prof balanced'
echo performance > "$T/profile"; plug 0; run; plug 1; run
check "Performance comes back after a trip on battery" 'prof performance'
plug 0; run; echo balanced > "$T/profile"; run
check "a profile picked by hand on battery stays while on battery" 'prof balanced'
plug 1; run
check "and is not changed when plugged in again" 'prof balanced'
plug 0; run; reboot; echo balanced > "$T/profile"; run
check "a restart on battery does not undo a hand-picked profile" 'prof balanced'
plug 1; run; echo off > "$T/etc/discovery/power-saver"; plug 0; run
check "switched off: nothing changes" 'prof balanced'
rm "$T/etc/discovery/power-saver"; plug 1; run
# Build 5.15: Power Saver picked by hand on mains stays after a trip on battery.
echo power-saver > "$T/profile"; plug 0; run; plug 1; run
check "Power Saver picked by hand on mains is still there after unplugging and plugging in" 'prof power-saver'
# A profile change that fails is tried again at the next event.
echo balanced > "$T/profile"; run
cat > "$T/ppc" <<P
#!/bin/sh
case "\$1" in get) cat "$T/profile" ;; set) exit 1 ;; esac
P
plug 0; run
check "a refused change leaves the profile alone" 'prof balanced'
cat > "$T/ppc" <<P
#!/bin/sh
case "\$1" in get) cat "$T/profile" ;; set) echo "\$2" > "$T/profile" ;; esac
P
run
check "and is tried again on the next event" 'prof power-saver'
plug 1; run
check "plugged in after that: Balanced" 'prof balanced'
# The daemon can switch profiles even if its reply is lost. Recover across
# a reboot, including when the charger comes back before another retry.
cp "$T/ppc" "$T/working-ppc"
cat > "$T/ppc" <<P
#!/bin/sh
case "\$1" in
    get) cat "$T/profile" ;;
    set) echo "\$2" > "$T/profile"; exit 1 ;;
esac
P
echo performance > "$T/profile"; plug 0; run
check "the switch took effect despite the lost reply" 'prof power-saver'
cp "$T/working-ppc" "$T/ppc"; reboot; run; plug 1; run
check "a restart during the switch keeps the original AC profile" 'prof performance'
# A successful reply without a change must not consume the transition.
cat > "$T/ppc" <<P
#!/bin/sh
case "\$1" in get) cat "$T/profile" ;; set) exit 0 ;; esac
P
reboot; plug 0; run
check "an unconfirmed switch does not mark the boot complete" 'prof performance && [ ! -e "$T/run/booted" ]'
cp "$T/working-ppc" "$T/ppc"; run
check "the next event retries an unconfirmed switch" 'prof power-saver'
plug 1; run
check "and restores the saved profile" 'prof performance'
# Fail only the final write, after the daemon has changed the profile.
cat > "$T/ppc" <<P
#!/bin/sh
case "\$1" in
    get) cat "$T/profile" ;;
    set) echo "\$2" > "$T/profile"; mkdir "$T/var/lib/discovery/power-auto.tmp" ;;
esac
P
reboot; plug 0; run
check "no boot marker after a failed final write" '[ ! -e "$T/run/booted" ]'
rmdir "$T/var/lib/discovery/power-auto.tmp"; cp "$T/working-ppc" "$T/ppc"
plug 1; run
check "reconnecting before a retry restores the saved profile" 'prof performance'
echo balanced > "$T/profile"
# A charger plugged in again while the switch to Power Saver is still being
# made: its own event starts nothing (the service is busy), so the switch
# looks once more before it ends.
cat > "$T/ppc" <<P
#!/bin/sh
case "\$1" in get) cat "$T/profile" ;; set) echo "\$2" > "$T/profile"; [ -e "$T/flap" ] && rm "$T/flap" && echo 1 > "$PS/ACAD/online" ;; esac
exit 0
P
touch "$T/flap"; plug 0; run
check "plugged in again while switching to Power Saver: Balanced, not left on Power Saver" 'prof balanced && grep -qx "source=ac" "$T/var/lib/discovery/power-auto"'
plug 0; run
check "and the next unplug switches as usual" 'prof power-saver'
plug 1; run
# A full drive: the note of the power source cannot be written.
mkdir "$T/var/lib/discovery/power-auto.tmp"; plug 0; run
check "the power source cannot be noted (a full drive): Power Saver is not left switched on" 'prof balanced'
plug 1; run; rmdir "$T/var/lib/discovery/power-auto.tmp"; plug 0; run
check "with room again it switches as before" 'prof power-saver'
plug 1; run
check "and back when plugged in" 'prof balanced'
# A USB-C charger that reports itself as USB_PD, and no "Mains" at all.
mv "$PS/ACAD" "$PS/ucsi0"; echo USB_PD > "$PS/ucsi0/type"; AC=ucsi0
plug 0; run
check "a USB-C (USB_PD) charger unplugged: Power Saver" 'prof power-saver'
plug 1; run
check "and plugged in: Balanced" 'prof balanced'
plug 0; run; plug 2; run
check "a USB-C charger on a programmable voltage (online 2) is a charger too" 'prof balanced'
rm -rf "${PS:?}/BAT1" "${T:?}/var"; run
check "no battery of its own (a mouse battery only): nothing changes" 'prof balanced'
# Build 5.32: a Steam Deck keeps its profile on battery unless switched on by hand.
mkdir -p "$PS/BAT1" "$T/dmi"; echo Battery > "$PS/BAT1/type"; echo System > "$PS/BAT1/scope"; echo Valve > "$T/dmi/sys_vendor"
reboot; echo balanced > "$T/profile"; plug 1; run; plug 0; run
check "Steam Deck on battery: games keep Balanced" 'prof balanced'
echo on > "$T/etc/discovery/power-saver"; plug 1; run; plug 0; run
check "Steam Deck with Power Saver switched on by hand: Power Saver" 'prof power-saver'
rm -f "$T/etc/discovery/power-saver" "$T/dmi/sys_vendor"
check "Zen's default settings: the copy in /usr matches the one new installs get" 'cmp -s iso/airootfs/usr/share/discovery/zen/discovery.js iso/airootfs/var/lib/flatpak/extension/app.zen_browser.zen.systemconfig/x86_64/stable/defaults/pref/discovery.js'
# shellcheck disable=SC2016
check "the power services are switched on for installed systems" 'for u in discovery-power.service discovery-memory.service discovery-zen-defaults.service; do grep -qx "$u" iso/airootfs/usr/share/discovery/enable-units.txt || exit 1; done'
# App updates wait for the charger (build 5.20).
B="$T/bin"; mkdir -p "$B"
printf '#!/bin/sh\necho "$*" >> "%s/flatpak.log"\ncase "$1 $2" in "info --system") exit 0 ;; esac\nexit 0\n' "$T" > "$B/flatpak"
printf '#!/bin/sh\n[ -e "%s/on-battery" ] && exit 1\nexit 0\n' "$T" > "$B/discovery"
# No real waiting while "offline" below.
printf '#!/bin/sh\nexit 0\n' > "$B/sleep"
chmod 755 "$B/flatpak" "$B/discovery" "$B/sleep"
fup() { PATH="$B:$PATH" DISCOVERY_CMD="$B/discovery" DISCOVERY_FLATPAK_STAMP="$T/stamp" bash iso/airootfs/usr/lib/discovery/bin/flatpak-auto-update >/dev/null; }
touch "$T/on-battery"; rm -f "$T/flatpak.log"; fup
check "app updates wait while on battery" '[ ! -e "$T/flatpak.log" ] && [ ! -e "$T/stamp" ]'
rm "$T/on-battery"; fup
check "plugged in: app updates run and are marked done" 'grep -q "^update --system" "$T/flatpak.log" && [ -e "$T/stamp" ]'
rm -f "$T/flatpak.log"; fup
check "they run at most once a day (plugging in again does nothing)" '[ ! -e "$T/flatpak.log" ]'
# A clock corrected after the computer was set far into the future.
touch -d '+400 days' "$T/stamp"; fup
check "a future timestamp does not postpone app updates for months" 'grep -q "^update --system" "$T/flatpak.log" && [ -z "$(find "$T/stamp" -newermt now)" ]'
rm -f "$T/flatpak.log"
touch -d "25 hours ago" "$T/stamp"; fup
check "a day later they run again" 'grep -q "^update --system" "$T/flatpak.log"'
# One app whose update fails: the rest still gets its turn, and the day is not marked done.
cp "$B/flatpak" "$T/flatpak.ok"
printf '#!/bin/sh\necho "$*" >> "%s/flatpak.log"\ncase "$1" in update) exit 1 ;; info) echo org.freedesktop.Platform/x86_64/25.08; [ "$2" = --system ] && [ "$3" = --show-runtime ] ;; esac\n' "$T" > "$B/flatpak"
touch -d "25 hours ago" "$T/stamp"; rm -f "$T/flatpak.log" "$T/code"; fup || echo "$?" > "$T/code"
check "one app's failed update doesn't stop Zen's codecs, and it is tried again later" 'grep -q "^install .*codecs-extra" "$T/flatpak.log" && [ "$(cat "$T/code" 2>/dev/null)" = 1 ] && [ -n "$(find "$T/stamp" -mmin +1200)" ]'
printf '#!/bin/sh\necho "$*" >> "%s/flatpak.log"\n[ "$*" != "info --system org.gtk.Gtk3theme.adw-gtk3-dark" ]\n' "$T" > "$B/flatpak"
touch -d "25 hours ago" "$T/stamp"; rm -f "$T/flatpak.log"; fup
check "GTK 3 apps get the dark part of their theme too" 'grep -q "^install .*adw-gtk3-dark$" "$T/flatpak.log"'
cp "$T/flatpak.ok" "$B/flatpak"
printf '#!/bin/sh\necho none\n' > "$B/nmcli"; chmod 755 "$B/nmcli"
touch -d "25 hours ago" "$T/stamp"; rm -f "$T/flatpak.log" "$T/code"; fup || echo "$?" > "$T/code"
check "offline: nothing is tried, the day is not marked done, and it asks to be run again later" '[ ! -e "$T/flatpak.log" ] && [ -n "$(find "$T/stamp" -mmin +1200)" ] && [ "$(cat "$T/code" 2>/dev/null)" = 75 ]'
printf '#!/bin/sh\necho full\n' > "$B/nmcli"; fup
check "back online they run" 'grep -q "^update --system" "$T/flatpak.log" && [ -z "$(find "$T/stamp" -mmin +1200)" ]'
# The power source changes while the connectivity check is in progress.
printf '#!/bin/sh\ntouch "%s/on-battery"\necho full\n' "$T" > "$B/nmcli"
touch -d "25 hours ago" "$T/stamp"; rm -f "$T/flatpak.log"; fup
check "unplugging while connectivity is checked defers the update" '[ ! -e "$T/flatpak.log" ] && [ -n "$(find "$T/stamp" -mmin +1200)" ]'
rm -f "$T/on-battery" "$B/nmcli"
check "the app update service looks again a few hours after being offline" 'grep -qx "Restart=on-failure" iso/airootfs/usr/lib/systemd/system/discovery-flatpak-update.service && grep -qx "RestartPreventExitStatus=1" iso/airootfs/usr/lib/systemd/system/discovery-flatpak-update.service'
# shellcheck disable=SC2016
# The Wi-Fi country, from the time zone.
CR="$T/country"; mkdir -p "$CR/etc/conf.d" "$CR/usr/share/zoneinfo"
printf 'AD\t+4230\tEurope/Andorra\nUS\t+340308\tAmerica/Los_Angeles\tPacific\n' > "$CR/usr/share/zoneinfo/zone.tab"
echo "L America/Los_Angeles US/Pacific" > "$CR/usr/share/zoneinfo/tzdata.zi"
printf '#!/bin/sh\necho "$*" > "%s/iw.log"\n' "$T" > "$B/iw"; chmod +x "$B/iw"
country() { rm -f "$T/iw.log"; ln -sfn "../usr/share/zoneinfo/$1" "$CR/etc/localtime"; DISCOVERY_ROOT="$CR" PATH="$B:$PATH" sh iso/airootfs/usr/lib/discovery/bin/wifi-country; cat "$T/iw.log" 2>/dev/null; true; }
check "the Wi-Fi learns its country from the time zone, by an older name of it too" '[ "$(country America/Los_Angeles)" = "reg set US" ] && [ "$(country US/Pacific)" = "reg set US" ] && [ "$(country Europe/Andorra)" = "reg set AD" ]'
check "a time zone that is no place says no country" '[ -z "$(country UTC)" ]'
echo 'WIRELESS_REGDOM="DE"' > "$CR/etc/conf.d/wireless-regdom"
check "a country set by hand stays" '[ -z "$(country America/Los_Angeles)" ]'

check "the charger rule also starts app updates" 'grep -q "ATTR{online}==\"1|2\".*updates-go-on charger" iso/airootfs/usr/lib/udev/rules.d/90-discovery-power.rules'
# shellcheck disable=SC2016
check "idle power never touches USB, USB4/Thunderbolt, storage, network, graphics, sound, PCIe bridges or the management engine" 'grep -q "ATTR{class}==\"0x01\*|0x02\*|0x03\*|0x04\*|0x0604\*|0x0780\*|0x0c03\*|0x0c0a\*\", GOTO=\"discovery_pci_pm_end\"" iso/airootfs/usr/lib/udev/rules.d/91-discovery-pci-pm.rules'
check "the setup timer has no fixed wake-up at startup and is stopped by the run" '! grep -q OnBootSec iso/airootfs/usr/lib/systemd/system/discovery-setup.timer && grep -q "stop\", \"discovery-setup.timer\"" crates/discovery/src/main.rs'
# 5.50: the network hook starts the set-up job only while there is work left.
NH=iso/airootfs/usr/lib/NetworkManager/dispatcher.d/50-discovery-setup
NR="$T/nm-root"; mkdir -p "$NR/var/lib/discovery" "$NR/etc/discovery" "$NR/run/discovery"
: > "$NR/var/lib/discovery/setup-queue.json"; : > "$NR/etc/discovery/version"
printf '#!/bin/sh\n[ "$1" = is-active ] && exit 3\necho "$*" >> "%s/systemctl.log"\n' "$T" > "$B/systemctl"; chmod 755 "$B/systemctl"
nmhook() { rm -f "$T/systemctl.log"; DISCOVERY_ROOT="$NR" PATH="$B:$PATH" sh "$NH" wlan0 "$1"; }
nmhook up
check "getting online starts the app set-up when it has not run since startup" 'grep -q "^start --no-block discovery-setup.timer discovery-setup.service" "$T/systemctl.log"'
printf '{"state":"waiting","current":"","done":3,"total":5,"failed":[],"deferred":[],"detail":""}' > "$NR/run/discovery/setup-status.json"; nmhook up
check "and while apps are still waiting" '[ -s "$T/systemctl.log" ]'
printf '{"state":"done","current":"","done":5,"total":5,"failed":[],"deferred":[],"detail":""}' > "$NR/run/discovery/setup-status.json"; nmhook up
check "once everything is set up, waking or changing Wi-Fi starts nothing" '[ ! -e "$T/systemctl.log" ]'
printf '{"state":"attention","current":"","done":4,"total":5,"failed":["x"],"deferred":[],"detail":""}' > "$NR/run/discovery/setup-status.json"; nmhook connectivity-change
check "nor when what is left needs a person" '[ ! -e "$T/systemctl.log" ]'
# 5.187: looking for the internet again after Proton VPN's kill switch.
mkdir -p "$NR/var/lib/NetworkManager"; printf '[connectivity]\n.was.enabled=\nenabled=false\n' > "$NR/var/lib/NetworkManager/NetworkManager-intern.conf"
printf '#!/bin/sh\ncat "%s/kinds"\n' "$T" > "$B/nmcli"; printf '#!/bin/sh\necho "$*" >> "%s/busctl.log"\n' "$T" > "$B/busctl"; chmod +x "$B/nmcli" "$B/busctl"
printf '802-11-wireless\ndummy\n' > "$T/kinds"; nmhook up; nmhook down
check "while a kill switch is there, NetworkManager keeps from looking" '[ ! -e "$T/busctl.log" ]'
rm "$T/kinds"; nmhook up
check "nor when it can't be asked" '[ ! -e "$T/busctl.log" ]'
echo 802-11-wireless > "$T/kinds"; nmhook down
check "without one it looks for the internet and sign-in pages again" 'grep -q "ConnectivityCheckEnabled b true" "$T/busctl.log"'
rm "$T/busctl.log" "$NR/var/lib/NetworkManager/NetworkManager-intern.conf"; nmhook up
check "and a choice in the settings files is left alone" '[ ! -e "$T/busctl.log" ]'
rm "$B/nmcli" "$B/busctl"
# 5.187: updates that were put off while offline.
rm -f "$NR/var/lib/discovery/setup-queue.json"
printf '#!/bin/sh\ncase "$1" in show) [ "$4" = "$(cat "%s/waits" 2>/dev/null)" ] && echo auto-restart || echo dead ;; is-enabled) [ ! -e "%s/weekly-off" ] ;; *) echo "$*" >> "%s/systemctl.log" ;; esac\n' "$T" "$T" "$T" > "$B/systemctl"
export DISCOVERY_GO_ON="$PWD/iso/airootfs/usr/lib/discovery/bin/updates-go-on"; chmod +x "$DISCOVERY_GO_ON"
nmhook up
check "with no update put off, getting online starts nothing" '[ ! -e "$T/systemctl.log" ]'
echo discovery-flatpak-update.service > "$T/waits"; nmhook connectivity-change
check "app updates that wait for their next try go on once online" '[ "$(cat "$T/systemctl.log")" = "restart --no-block discovery-flatpak-update.service" ]'
touch "$NR/var/lib/discovery/weekly-update-waits"; rm "$T/waits"; nmhook up
check "a weekly update still owed after a restart starts" '[ "$(cat "$T/systemctl.log")" = "start --no-block discovery-auto-update.service" ]'
echo discovery-auto-update.service > "$T/waits"; nmhook up
check "and one that waits three hours doesn't wait them out" '[ "$(cat "$T/systemctl.log")" = "restart --no-block discovery-auto-update.service" ]'
touch "$T/weekly-off"; nmhook up
check "but not with weekly updates switched off" '[ ! -e "$T/systemctl.log" ]'
rm -f "$T/weekly-off" "$T/systemctl.log"; echo discovery-flatpak-update.service > "$T/waits"; DISCOVERY_ROOT="$NR" PATH="$B:$PATH" sh "$DISCOVERY_GO_ON" charger
check "a charger starts both, also app updates that wait for their next try" '[ "$(cat "$T/systemctl.log")" = "$(printf "restart --no-block discovery-flatpak-update.service\\nstart --no-block discovery-auto-update.service")" ]'
rm -f "$T/waits"; unset DISCOVERY_GO_ON; rm "$NR/var/lib/discovery/weekly-update-waits"
rm -f "$B/systemctl"
check "the note the hook reads is written the way it expects" 'grep -q "serde_json::to_string(self)" crates/discovery-core/src/setup.rs && grep -q "setup-status.json" crates/discovery-core/src/setup.rs'
# 5.51: after waking, accounts are only asked to start Solaar over when a Logitech device is connected.
MA=iso/airootfs/usr/lib/discovery/bin/mice-after-sleep
HR="$T/hidraw"; mkdir -p "$HR/hidraw0/device" "$T/run-user/0"
printf 'DRIVER=hid-generic\nHID_ID=0018:0000093A:00000274\nHID_NAME=PIXA3854:00 093A:0274\n' > "$HR/hidraw0/device/uevent"
printf '#!/bin/sh\necho "$*" >> "%s/systemctl.log"\n' "$T" > "$B/systemctl"; chmod 755 "$B/systemctl"
woke() { rm -f "$T/systemctl.log"; DISCOVERY_HIDRAW="$HR" DISCOVERY_RUN_USER="$T/run-user" PATH="$B:$PATH" sh "$MA"; }
woke
check "waking with no Logitech mouse or receiver asks no account anything" '[ ! -e "$T/systemctl.log" ]'
mkdir -p "$HR/hidraw1/device"; printf 'HID_ID=0003:0000046D:0000C52B\nHID_NAME=Logitech USB Receiver\n' > "$HR/hidraw1/device/uevent"; woke
check "with a receiver connected, each account starts Solaar over" 'grep -q -- "--user --machine=root@ --no-block start discovery-mice.service" "$T/systemctl.log"'
printf 'HID_ID=0005:00000000:00000000\nHID_NAME=MX Master 3S\n' > "$HR/hidraw1/device/uevent"; woke
check "also for a Bluetooth mouse that arrived without its ids" '[ -s "$T/systemctl.log" ]'
rm -f "$B/systemctl"
# 5.34: user.slice is frozen while sleep hooks run, so a hook that waits on an
# account (runuser, su, systemctl --user) holds the desktop frozen after waking.
check "no sleep hook talks to a frozen account" '! grep -lE "runuser|(^|[^a-z])su |systemctl[^#]*--user|--machine" iso/airootfs/usr/lib/systemd/system-sleep/* && for h in iso/airootfs/usr/lib/systemd/system-sleep/*; do sh -n "$h" || exit 1; done'
check "the mouse wake hook hands Solaar to the system manager, a few seconds later" 'grep -q "systemd-run --no-block" iso/airootfs/usr/lib/systemd/system-sleep/discovery-mice-wake && grep -q "on-active" iso/airootfs/usr/lib/systemd/system-sleep/discovery-mice-wake && sh -n iso/airootfs/usr/lib/discovery/bin/mice-after-sleep'
check "Solaar outlives the unit that starts it over (a finished one-shot unit ends what it started)" 'grep -qx "KillMode=process" iso/airootfs/usr/lib/systemd/user/discovery-mice.service && ! grep -q "^RemainAfterExit" iso/airootfs/usr/lib/systemd/user/discovery-mice.service'
check "the sleep hook records the last sleep" 'bash -n iso/airootfs/usr/lib/systemd/system-sleep/discovery-power && grep -q last-sleep iso/airootfs/usr/lib/systemd/system-sleep/discovery-power'
# The hook itself, on a pretend laptop: 20 minutes asleep, 15 of them in the
# deepest state, 0.4 Wh used.
SS="$T/sleepsys"; mkdir -p "$SS/class/power_supply/BAT1" "$SS/class/power_supply/mouse" "$SS/devices/system/cpu/cpuidle"
echo Battery > "$SS/class/power_supply/mouse/type"; echo Device > "$SS/class/power_supply/mouse/scope"; echo 5 > "$SS/class/power_supply/mouse/energy_now"
echo Battery > "$SS/class/power_supply/BAT1/type"; echo 50000000 > "$SS/class/power_supply/BAT1/energy_now"
echo 1000000 > "$SS/devices/system/cpu/cpuidle/low_power_idle_system_residency_us"
echo "100.00 30.00" > "$T/uptime"
hook() { DISCOVERY_SLEEP_UPTIME="$T/uptime" DISCOVERY_SLEEP_SYS="$SS" DISCOVERY_SLEEP_PRE="$T/run/sleep-before" DISCOVERY_SLEEP_LAST="$T/last-sleep" bash iso/airootfs/usr/lib/systemd/system-sleep/discovery-power "$1" "${2:-suspend}"; }
hook pre
check "before sleep: the time, the deep-sleep counter and the battery are noted" 'grep -q "^res=1000000$" "$T/run/sleep-before" && grep -q "^energy=50000000$" "$T/run/sleep-before" && grep -Eq "^when=[0-9]+$" "$T/run/sleep-before"'
# The clock jumped. Uptime, including sleep, advanced 20 minutes.
sed -i 's/^when=.*/when=1/' "$T/run/sleep-before"
echo "1300.00 70.00" > "$T/uptime"
echo 49600000 > "$SS/class/power_supply/BAT1/energy_now"; echo 901000000 > "$SS/devices/system/cpu/cpuidle/low_power_idle_system_residency_us"
hook post
check "after waking: how long, how deep and how much battery" 'grep -Eq "^seconds=120[0-9]$" "$T/last-sleep" && grep -q "^deep_us=900000000$" "$T/last-sleep" && grep -q "^used_uwh=400000$" "$T/last-sleep" && [ ! -e "$T/run/sleep-before" ]'
# A battery that reports charge and voltage instead of energy.
rm "$SS/class/power_supply/BAT1/energy_now"; echo 4000000 > "$SS/class/power_supply/BAT1/charge_now"; echo 15000000 > "$SS/class/power_supply/BAT1/voltage_now"
hook pre
check "a battery that reports charge: energy worked out from it" 'grep -q "^energy=60000000$" "$T/run/sleep-before"'
# A desktop: no battery and no deep-sleep counter still gets its record.
rm -rf "$SS/class/power_supply/BAT1" "$SS/devices/system/cpu/cpuidle/low_power_idle_system_residency_us" "$T/last-sleep"
hook pre; hook post
check "a computer without either still records how long it slept" 'grep -q "^seconds=" "$T/last-sleep" && ! grep -q "deep_us\|used_uwh" "$T/last-sleep"'
# A battery that reports charge: the design voltage at both readings, so a
# lower voltage after a night is not counted as energy used.
P="$SS/class/power_supply"; mkdir -p "$P/BAT1" "$SS/devices/system/cpu/cpuidle"; echo Battery > "$P/BAT1/type"
echo 3500000 > "$P/BAT1/charge_now"; echo 12000000 > "$P/BAT1/voltage_now"; echo 11400000 > "$P/BAT1/voltage_min_design"
hook pre; echo 3281000 > "$P/BAT1/charge_now"; echo 11800000 > "$P/BAT1/voltage_now"; hook post
check "a battery that reports charge: a lower voltage after sleep is not counted as energy used" 'grep -qx "used_uwh=2496600" "$T/last-sleep"'
# Two batteries (some laptops) are added up; one taken out is skipped.
rm -f "$P/BAT1/charge_now" "$P/BAT1/voltage_now" "$P/BAT1/voltage_min_design"; mkdir -p "$P/BAT0" "$P/BAT2"
echo Battery > "$P/BAT0/type"; echo Battery > "$P/BAT2/type"; echo 0 > "$P/BAT2/present"
echo 20000000 > "$P/BAT0/energy_now"; echo 30000000 > "$P/BAT1/energy_now"
hook pre; echo 28000000 > "$P/BAT1/energy_now"; hook post
check "two batteries are added up" 'grep -qx "used_uwh=2000000" "$T/last-sleep"'
hook pre; echo 0 > "$P/BAT0/present"; hook post
check "dropping a whole battery is not counted as drain" 'grep -qx "battery=changed" "$T/last-sleep" && ! grep -q used_uwh "$T/last-sleep"'
hook pre; echo 1 > "$P/BAT0/present"; hook post
check "adding a battery makes the readings incomparable" 'grep -qx "battery=changed" "$T/last-sleep" && ! grep -q used_uwh "$T/last-sleep"'
echo original > "$P/BAT0/serial_number"; hook pre
echo other > "$P/BAT0/serial_number"; echo 5000000 > "$P/BAT0/energy_now"; hook post
check "a replacement in the same bay is detected without saving its serial in the report" 'grep -qx "battery=changed" "$T/last-sleep" && ! grep -Eq "other|original|used_uwh" "$T/last-sleep"'
hook pre; echo 6000000 > "$P/BAT0/energy_now"; echo 25000000 > "$P/BAT1/energy_now"; hook post
check "one battery gaining charge hides a misleading total even when the other loses more" 'grep -qx "battery=charging" "$T/last-sleep" && ! grep -q used_uwh "$T/last-sleep"'
echo Charging > "$P/BAT1/status"; hook pre; rm "$P/BAT1/status"; hook post
check "a battery charging at bedtime is not a drain sample" 'grep -qx "battery=charging" "$T/last-sleep" && ! grep -q used_uwh "$T/last-sleep"'
hook pre; rm "$P/BAT0/energy_now"; hook post
check "a missing reading does not use the remaining battery alone" 'grep -qx "battery=unavailable" "$T/last-sleep" && ! grep -q used_uwh "$T/last-sleep"'
rm -rf "$P/BAT0" "$P/BAT2"
# The deepest-state counter says nothing about the older kind of sleep (S3),
# hibernation, or a counter that started over.
R="$SS/devices/system/cpu/cpuidle/low_power_idle_system_residency_us"; mkdir -p "$SS/power"
echo "s2idle [deep]" > "$SS/power/mem_sleep"; echo 5000 > "$R"
hook pre; echo 9000 > "$R"; hook post
check "the older kind of sleep (S3) is not reported as 0% in the deepest state" 'grep -q "^seconds=" "$T/last-sleep" && ! grep -q deep_us "$T/last-sleep"'
echo "[s2idle] deep" > "$SS/power/mem_sleep"
hook pre hibernate; echo 10 > "$R"; hook post hibernate
check "nor is hibernation" '! grep -q deep_us "$T/last-sleep"'
echo 5000 > "$R"; hook pre; echo 10 > "$R"; hook post
check "a counter that went backwards is left out" '! grep -q deep_us "$T/last-sleep"'
echo 5000 > "$R"; hook pre; echo 9000 > "$R"; hook post
check "the modern kind of sleep still is" 'grep -qx "deep_us=4000" "$T/last-sleep"'
echo "$pass checks passed"
