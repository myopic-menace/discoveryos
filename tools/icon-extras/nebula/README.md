# Opal icons and two Moonstone updates (icon thread, 2026-12-07)

The owner approved Opal for packaging on 2026-12-07. Moonstone (the set already built in as the Discovery theme) stays the default.

- `opal-apps/` : 93 app pictures, 512 px transparent PNG, named by their picture name in tools/icon-map.txt
  (Handy is org.discoveryos.Handy, ProtonUp-Qt is net.davidotek.pupgui2). `printer.png` is also Opal's devices/printer picture.
  Opal only differs from Moonstone in these app pictures. File types, folders, trash and devices are shared, so the Opal theme
  can inherit the default theme and carry only these.
- `moonstone-updates/` : `maps.png` and `lutris.png` replace the same pictures in the default set.
- Treat them like the other coded pictures: use as is, no rescale, no drift, lift or grade, shared shadow only.
- The names "Moonstone" and "Opal" are not final. Keep the display names in one place so they can change.
- Sources: ../opal/svg, ../opal.py, ../opalbrand.py, ../draw.py, ../brandsrc/.
