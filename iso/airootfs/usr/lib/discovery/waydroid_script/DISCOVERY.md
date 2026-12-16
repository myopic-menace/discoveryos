# waydroid_script in DiscoveryOS

Copied from https://github.com/casualsnek/waydroid_script (GPL-3.0, see
LICENSE) on 2026-12-06 for build 5.14, so microG goes into Android with a
known version of the script. It checks each download against the checksums
written in stuff/*.py. The InquirerPy folder is Discovery's stand-in: only
the script's interactive menu used it, and Discovery runs commands only.

Used by the Android use case's setup ("waydroid-init" when microG is picked):

    env XDG_CACHE_HOME=/var/cache/discovery USER=root python3 main.py -a 11|13 install microg

Needs python-requests and python-tqdm (in the Android use case's packages).
To take microG out again: sudo python3 main.py -a 11 remove microg

bin/x86_64/resetprop was left out of the first copy, which made every
install that sets Android properties (libndk, libhoudini, widevine) stop
halfway. It was added from upstream's main branch in the build after 5.27
(sha256 a9db92fcef72e6b6ecc43fa3df51463de0c92e880f4f237dec91ce4254d9f27b).
Only x86_64 is shipped, since Discovery runs only there.

Also used since then: "-a 11|13 install libhoudini|libndk" for apps made
only for phone chips (setup::android_arm).

Changed in 5.54: tools/helper.py download_file passes timeout=(30, 120) to
requests.get, so a download on a connection that went silent ends with
"timed out" instead of waiting for ever.

Changed in 5.62: stuff/general.py download() stops after three downloads
whose checksum is wrong ("could not be downloaded") instead of looping for
ever, so set-up tries again later.

Also used by 'discovery fix android-store' (setup::microg_to_minimal), which
fetches the small bundle before it takes the old one out, with the script's
own address and checksum and without main.py:

    python3 -I -c "... from stuff.microg import MicroG; MicroG('11', 'Minimal').download()" FOLDER Minimal

So stuff/microg.py must keep a MicroG(android_version, variant) with the
download() it gets from stuff/general.py. A unit test in setup.rs runs exactly
this against the copy here and fails if a newer copy changes it.

Every microG bundle unpacks into /tmp/microg/extract and copy() takes
whatever is there, so Discovery empties /tmp/microg before each install in
that swap (a second bundle would otherwise bring the first one's apps along).
