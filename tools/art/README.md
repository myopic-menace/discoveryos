# Art made outside make-art.py

`koi-unlock.html` draws every layer of the Koi unlock screen (the
"Moonlit ink" Scaled koi with "Stars drift home"). `tools/make-koi-art.py`
opens it in a headless browser, saves each layer into
`iso/airootfs/usr/share/plymouth/themes/discovery-koi/` and writes their
positions and the star positions into `discovery-koi.script`:

    python3 tools/make-koi-art.py
    python3 tools/make-unlock-previews.py   # Ground Control's picture of it

The approved mock-ups (motion and colours) are kept with the owner's design files.

`sunrise.html` draws Sunrise, the planet's edge behind Ground Control's Home,
and the two pictures of the installer's Star Path.
`tools/make-sunrise.py` opens it in a headless browser and saves them
and the blurred copy into `assets/space/`:

    python3 tools/make-sunrise.py chromium
