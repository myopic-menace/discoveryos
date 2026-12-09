"""Discovery icons in the 'Calculator language' (2026-12-06), round 2: polished glass.

The four rules:
  1. A quiet, pale glass body with a lit rim and a front edge (the "lip"). The body never carries the colour.
  2. Dark indigo working parts, each sitting in a soft pale socket.
  3. Exactly ONE mint part that is lit (it glows).
  4. ONE small violet accent.

The sizing grid (round 3): every body is one of four keyline shapes of equal visual weight
(about half the canvas), centred on the canvas; nothing leaves the 216 px keyline square (20..236).
  S square 184x184 | P portrait 172x196 | L landscape 196x172 | C circle 198 across   (round 6: closer together)
Sizes include the 12 px front edge. Free shapes (Store, USB stick) are scaled to the same weight.

Each icon is a 256x256 SVG string in I[name]; KEYLINE[name] says which shape it sits on.  python3 draw.py OUTDIR  writes NAME.svg.
"""
import sys, os

DEFS = '''<defs>
<linearGradient id="side" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#B4B1F4"/><stop offset="1" stop-color="#8C86E0"/></linearGradient>
<radialGradient id="dark" cx=".35" cy=".25" r=".9"><stop offset="0" stop-color="#7C82C6"/><stop offset=".6" stop-color="#575CA2"/><stop offset="1" stop-color="#444986"/></radialGradient>
<linearGradient id="darkl" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#7077BC"/><stop offset="1" stop-color="#474C8C"/></linearGradient>
<linearGradient id="mint" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#8CFADF"/><stop offset="1" stop-color="#43DAB8"/></linearGradient>
<linearGradient id="vio" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#CC7DFF"/><stop offset="1" stop-color="#8B42EC"/></linearGradient>
<linearGradient id="metal" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#FAFBFF"/><stop offset="1" stop-color="#C6CAF0"/></linearGradient>
<radialGradient id="sheen" cx=".22" cy=".1" r=".85"><stop offset="0" stop-color="#fff" stop-opacity=".55"/><stop offset=".6" stop-color="#fff" stop-opacity="0"/></radialGradient>
<radialGradient id="blush" cx=".88" cy=".92" r=".7"><stop offset="0" stop-color="#B07CF2" stop-opacity=".42"/><stop offset="1" stop-color="#B07CF2" stop-opacity="0"/></radialGradient>
<filter id="glow" x="-40%" y="-40%" width="180%" height="180%"><feGaussianBlur stdDeviation="6"/></filter>
<filter id="halo" x="-40%" y="-40%" width="180%" height="180%"><feGaussianBlur stdDeviation="2.2"/></filter>
<filter id="bevel" x="-15%" y="-15%" width="130%" height="130%">
  <feComponentTransfer in="SourceAlpha" result="inv"><feFuncA type="table" tableValues="1 0"/></feComponentTransfer>
  <feGaussianBlur in="inv" stdDeviation="3.2" result="b"/>
  <feOffset in="b" dx="-3" dy="-4" result="o1"/><feFlood flood-color="#5A48D2" flood-opacity=".5"/><feComposite in2="o1" operator="in"/><feComposite in2="SourceAlpha" operator="in" result="sh"/>
  <feGaussianBlur in="inv" stdDeviation="2" result="b2"/>
  <feOffset in="b2" dx="2.5" dy="3" result="o2"/><feFlood flood-color="#fff" flood-opacity="1"/><feComposite in2="o2" operator="in"/><feComposite in2="SourceAlpha" operator="in" result="hi"/>
  <feMerge><feMergeNode in="SourceGraphic"/><feMergeNode in="sh"/><feMergeNode in="hi"/></feMerge>
</filter>
<filter id="press" x="-15%" y="-15%" width="130%" height="130%">
  <feComponentTransfer in="SourceAlpha" result="inv"><feFuncA type="table" tableValues="1 0"/></feComponentTransfer>
  <feGaussianBlur in="inv" stdDeviation="2" result="b"/>
  <feOffset in="b" dx="0" dy="3" result="o1"/><feFlood flood-color="#14806C" flood-opacity=".55"/><feComposite in2="o1" operator="in"/><feComposite in2="SourceAlpha" operator="in" result="sh"/>
  <feOffset in="b" dx="0" dy="-2.5" result="o2"/><feFlood flood-color="#fff" flood-opacity=".65"/><feComposite in2="o2" operator="in"/><feComposite in2="SourceAlpha" operator="in" result="hi"/>
  <feMerge><feMergeNode in="SourceGraphic"/><feMergeNode in="sh"/><feMergeNode in="hi"/></feMerge>
</filter>
<filter id="frost" x="0" y="0" width="100%" height="100%"><feTurbulence type="fractalNoise" baseFrequency=".9" numOctaves="2" seed="7"/><feColorMatrix values="0 0 0 0 1  0 0 0 0 1  0 0 0 0 1  0 0 0 .55 -.2"/><feComposite in2="SourceAlpha" operator="in"/></filter>
<linearGradient id="rose" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#FF9FCB"/><stop offset="1" stop-color="#E4559C"/></linearGradient>
<linearGradient id="amber" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#FFE08F"/><stop offset="1" stop-color="#F3A53A"/></linearGradient>
<linearGradient id="sky" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#84CCFF"/><stop offset="1" stop-color="#3D84F0"/></linearGradient>
<linearGradient id="pinkw" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#EE9FCB"/><stop offset="1" stop-color="#F8C4E0"/></linearGradient>
<filter id="sinkp" x="-15%" y="-15%" width="130%" height="130%">
  <feComponentTransfer in="SourceAlpha" result="inv"><feFuncA type="table" tableValues="1 0"/></feComponentTransfer>
  <feGaussianBlur in="inv" stdDeviation="3" result="b"/>
  <feOffset in="b" dx="0" dy="4" result="o1"/><feFlood flood-color="#B04A8C" flood-opacity=".5"/><feComposite in2="o1" operator="in"/><feComposite in2="SourceAlpha" operator="in" result="sh"/>
  <feMerge><feMergeNode in="SourceGraphic"/><feMergeNode in="sh"/></feMerge>
</filter>
<linearGradient id="wellg" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#8990DC"/><stop offset="1" stop-color="#A3A9EC"/></linearGradient>
<filter id="sink" x="-15%" y="-15%" width="130%" height="130%">
  <feComponentTransfer in="SourceAlpha" result="inv"><feFuncA type="table" tableValues="1 0"/></feComponentTransfer>
  <feGaussianBlur in="inv" stdDeviation="3" result="b"/>
  <feOffset in="b" dx="0" dy="4" result="o1"/><feFlood flood-color="#3B3F8C" flood-opacity=".6"/><feComposite in2="o1" operator="in"/><feComposite in2="SourceAlpha" operator="in" result="sh"/>
  <feMerge><feMergeNode in="SourceGraphic"/><feMergeNode in="sh"/></feMerge>
</filter>
<linearGradient id="darkl-u" gradientUnits="userSpaceOnUse" x1="0" y1="40" x2="0" y2="216"><stop offset="0" stop-color="#7077BC"/><stop offset="1" stop-color="#474C8C"/></linearGradient>
<linearGradient id="metal-u" gradientUnits="userSpaceOnUse" x1="0" y1="20" x2="0" y2="236"><stop offset="0" stop-color="#FAFBFF"/><stop offset="1" stop-color="#C6CAF0"/></linearGradient>
<linearGradient id="mint-u" gradientUnits="userSpaceOnUse" x1="40" y1="40" x2="216" y2="216"><stop offset="0" stop-color="#8CFADF"/><stop offset="1" stop-color="#43DAB8"/></linearGradient>
<linearGradient id="vio-u" gradientUnits="userSpaceOnUse" x1="40" y1="40" x2="216" y2="216"><stop offset="0" stop-color="#CC7DFF"/><stop offset="1" stop-color="#8B42EC"/></linearGradient>
<linearGradient id="rose-u" gradientUnits="userSpaceOnUse" x1="40" y1="40" x2="216" y2="216"><stop offset="0" stop-color="#FF9FCB"/><stop offset="1" stop-color="#E4559C"/></linearGradient>
<linearGradient id="amber-u" gradientUnits="userSpaceOnUse" x1="40" y1="40" x2="216" y2="216"><stop offset="0" stop-color="#FFE08F"/><stop offset="1" stop-color="#F3A53A"/></linearGradient>
<linearGradient id="sky-u" gradientUnits="userSpaceOnUse" x1="40" y1="40" x2="216" y2="216"><stop offset="0" stop-color="#84CCFF"/><stop offset="1" stop-color="#3D84F0"/></linearGradient>
BODYTINTS</defs>'''

# Body tints: face gradient (top-left, middle, bottom-right) and front-edge gradient (top, middle, bottom).
TINTS = {
    "":      ("#E4E7FF", "#C5C9F8", "#A9A2EF", "#8E88E2", "#B9B5F6", "#9C96EA"),   # lavender white (Calculator)
    "peri":  ("#D9E8FF", "#B4C8F9", "#9FA4F0", "#7F8FE0", "#AEC0F6", "#909CE8"),   # periwinkle white
    "ice":   ("#DAF5FC", "#B6D9F8", "#A2ADF0", "#7EA6E0", "#B0D6F6", "#8FAAE8"),   # ice white
    "blush": ("#FDE8F6", "#EBCBF2", "#C3A4EE", "#B088DA", "#E4C0F2", "#BE9AE4"),   # blush white
    "mintw": ("#DFFBF3", "#BDE6F0", "#A3B2F0", "#7EB2D8", "#B2E0EE", "#8FB2E4"),   # mint white
    # stronger pastels, used only by the 'loose' level
    "p-sky":   ("#D2E8FF", "#A6C6FA", "#8D9FF0", "#6F8FE0", "#A4C0F6", "#7F98E6"),
    "p-rose":  ("#FFE1F0", "#F2BBDD", "#CF98E6", "#C07CCB", "#EDB6DC", "#C98FDA"),
    "p-lilac": ("#EDE0FF", "#CFB6F9", "#A98CEC", "#9274DC", "#C9B0F6", "#A286E6"),
    "p-peach": ("#FFECDD", "#F9CFBB", "#E3A4C6", "#D88FAE", "#F6C8B8", "#DFA0BE"),
    "p-aqua":  ("#DCF6FF", "#ABDDF6", "#8EB4F0", "#6FA6DC", "#A6D6F2", "#82AEE6"),
}
def _tint_defs():
    out = ""
    for k, (a, b, c, l0, l1, l2) in TINTS.items():
        sfx = "-" + k if k else ""
        out += (f'<linearGradient id="body{sfx}" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="{a}"/><stop offset=".5" stop-color="{b}"/><stop offset="1" stop-color="{c}"/></linearGradient>'
                f'<linearGradient id="lip{sfx}" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="{l0}"/><stop offset=".45" stop-color="{l1}"/><stop offset="1" stop-color="{l2}"/></linearGradient>')
    return out
DEFS = DEFS.replace("BODYTINTS", _tint_defs())


DK = "#4C5194"          # dark indigo for strokes
SOCK = "#FFFFFF"        # socket halo colour
_n = [0]

def rrect(x, y, w, h, r):
    r = min(r, w / 2, h / 2)
    return (f"M{x+r} {y} H{x+w-r} A{r} {r} 0 0 1 {x+w} {y+r} V{y+h-r} A{r} {r} 0 0 1 {x+w-r} {y+h} "
            f"H{x+r} A{r} {r} 0 0 1 {x} {y+h-r} V{y+r} A{r} {r} 0 0 1 {x+r} {y} Z")

def circ(cx, cy, r):
    return f"M{cx-r} {cy} A{r} {r} 0 1 0 {cx+r} {cy} A{r} {r} 0 1 0 {cx-r} {cy} Z"

def slab(d, lip=12, t="", fill=None, bevel=True, sheen=True):
    """A glass body from any path: front edge (lip), face, sheen, blush, frost, bevel, fine outline."""
    t = "-" + t if t else ""
    face = fill or f"url(#body{t})"
    out = ""
    if lip:
        out += f'<path d="{d}" transform="translate(0 {lip})" fill="url(#lip{t})"/>'
        out += f'<path d="{d}" transform="translate(0 {lip})" fill="none" stroke="#fff" stroke-opacity=".35" stroke-width="1.5"/>'
    g = f'<path d="{d}" fill="{face}"/>'
    if sheen:
        strong = t.startswith("-p-")      # stronger pastel bodies keep their own colour: less sheen, no violet blush
        g += f'<path d="{d}" fill="url(#sheen)" opacity="{.6 if strong else 1}"/>' + ("" if strong else f'<path d="{d}" fill="url(#blush)"/>')
        g += f'<path d="{d}" fill="#fff" filter="url(#frost)" opacity=".5"/>'
    _n[0] += 1
    cid = f"c{_n[0]}"
    out += f'<clipPath id="{cid}"><path d="{d}"/></clipPath>'
    out += f'<g clip-path="url(#{cid})">{g}</g>'
    if bevel:
        out += f'<path d="{d}" fill="#000" fill-opacity="0.001" filter="url(#bevel)"/>'
    out += f'<path d="{d}" fill="none" stroke="#6F6AE0" stroke-opacity=".35" stroke-width="1"/>'
    return out

def body(x, y, w, h, r, lip=12, t=""):
    return slab(rrect(x, y, w, h, r), lip, t)

def disc(cx, cy, R, lip=12, t=""):
    return slab(circ(cx, cy, R), lip, t)

def socket(d, grow=7):
    """Pale soft halo behind a dark part, like the wells around the calculator's keys."""
    return f'<path d="{d}" fill="none" stroke="{SOCK}" stroke-opacity=".55" stroke-width="{grow}" filter="url(#halo)"/>'

def part(d, fill="url(#dark)", sock=True):
    """A dark working part: socket, soft under-shadow, body. sock=False when it stands off the body."""
    return ((socket(d) if sock else '') + f'<path d="{d}" transform="translate(0 2)" fill="#3B3F7C" opacity=".35"/>'
            + f'<path d="{d}" fill="{fill}"/>')

def key(cx, cy, r, sock=True):
    d = circ(cx, cy, r)
    base = part(d) if sock else f'<path d="{d}" transform="translate(0 2)" fill="#3B3F7C" opacity=".35"/><path d="{d}" fill="url(#dark)"/>'
    return base + f'<ellipse cx="{cx-r*.2}" cy="{cy-r*.42}" rx="{r*.5}" ry="{r*.26}" fill="#fff" opacity=".16"/>'

def bar(x, y, w, h, r=None, fill="url(#darkl)", sock=True):
    return part(rrect(x, y, w, h, min(w, h) / 2 if r is None else r), fill, sock)

def stroke_part(d, width, color="url(#darkl)", sock=True):
    """A dark stroked part. sock=False for parts that stand off the body (no pale well against the wallpaper)."""
    a = 'fill="none" stroke-linecap="round" stroke-linejoin="round"'
    if color.startswith("url(#") and not color.endswith("-u)"): color = color[:-1] + "-u)"     # strokes use the user-space twin
    halo = f'<path d="{d}" {a} stroke="{SOCK}" stroke-opacity=".5" stroke-width="{width+6}" filter="url(#halo)"/>' if sock else ''
    return (halo + f'<path d="{d}" {a} stroke="#3B3F7C" stroke-opacity=".35" stroke-width="{width}" transform="translate(0 2)"/>'
            f'<path d="{d}" {a} stroke="{color}" stroke-width="{width}"/>')

def lit(d, stroke=None, glow=.6, sock=True):
    """The one mint part that is switched on: glow behind, mint fill, pressed-in edge."""
    if stroke:
        a = f'fill="none" stroke-width="{stroke}" stroke-linecap="round" stroke-linejoin="round"'
        return (f'<path d="{d}" {a} stroke="#6EF4D5" opacity="{glow}" filter="url(#glow)"/>'
                f'<path d="{d}" {a} stroke="#2FA890" stroke-opacity=".5" transform="translate(0 1.5)"/>'
                f'<path d="{d}" {a} stroke="url(#mint-u)"/>')
    return (f'<path d="{d}" fill="#6EF4D5" opacity="{glow}" filter="url(#glow)"/>' + (socket(d, 6) if sock else '')
            + f'<path d="{d}" fill="url(#mint)" filter="url(#press)"/>')

def accent(d, col="vio", sock=True):
    """The one small accent, glossy like the calculator's violet key. col: vio, rose, amber or sky."""
    under = {"vio": "#5A2CB0", "rose": "#A82C6C", "amber": "#B06A14", "sky": "#2450B0"}[col]
    return ((socket(d, 6) if sock else '') + f'<path d="{d}" transform="translate(0 2)" fill="{under}" opacity=".4"/>'
            + f'<path d="{d}" fill="url(#{col})"/>')

def well(d, fill="url(#wellg)", sink="sink"):
    """A sunk window (a screen that is off): quieter than a mint screen. Pass pinkw + sinkp for a pink one."""
    return socket(d, 6) + f'<path d="{d}" fill="{fill}" filter="url(#{sink})"/>'

def glowing(d, col="amber", glow=.7):
    """A lit part in a real-world colour (a yellow sun)."""
    g = {"amber": "#FFD070", "rose": "#FF8FC0", "vio": "#B070FF", "sky": "#70B0FF"}[col]
    return f'<path d="{d}" fill="{g}" opacity="{glow}" filter="url(#glow)"/><path d="{d}" fill="url(#{col})"/>'

def shine(x, y, w, h):
    return f'<rect x="{x}" y="{y}" width="{w}" height="{h}" rx="{min(w,h)/2}" fill="#fff" opacity=".35"/>'

def svg(inner):
    return f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 256 256">{DEFS}{inner}</svg>'

LIP = 12
import math

KEYLINE = {'terminal': 'L', 'media-player': 'L', 'settings': 'S', 'screenshot': 'L', 'network': 'C', 'store': 'free',
           'text-editor': 'P', 'protonup': 'P', 'usb-flasher': 'free', 'system-monitor': 'free',
           'calculator': 'P', 'files': 'L', 'viewer': 'L', 'scanner': 'P', 'disks': 'S', 'flatseal': 'C', 'handy': 'free',
           'keepassxc': 'C', 'solaar': 'free', 'keyboard': 'L', 'tweaks': 'S', 'printer': 'free', 'ground-control': 'free',
           'installer': 'free', 'app-library': 'S', 'syncthingy': 'C', 'waydroid': 'free'}

# The Family look (the owner's choice): the same white glass in a few faint tints; each app's accent has its own colour.
TINT = {'terminal': 'peri', 'screenshot': 'mintw', 'network': 'ice', 'protonup': 'blush', 'usb-flasher': 'peri',
        'system-monitor': 'ice', 'files': 'ice', 'scanner': 'mintw', 'disks': 'peri', 'handy': 'peri', 'keepassxc': 'mintw',
        'keyboard': 'ice', 'printer': 'peri', 'ground-control': 'ice', 'app-library': 'peri', 'syncthingy': 'ice',
        'waydroid': 'mintw'}                                   # everything else: '' (lavender white, like Calculator)
ACC = {'terminal': 'amber', 'media-player': 'vio', 'screenshot': 'amber', 'network': 'rose', 'protonup': 'sky',
       'system-monitor': 'rose', 'files': 'amber', 'viewer': 'amber', 'disks': 'rose', 'flatseal': 'amber', 'handy': 'rose',
       'keepassxc': 'amber', 'solaar': 'sky', 'printer': 'amber', 'ground-control': 'rose', 'installer': 'sky',
       'syncthingy': 'sky', 'waydroid': 'amber'}               # everything else: 'vio'
T = lambda n: TINT.get(n, '')
A = lambda n: ACC.get(n, 'vio')

# The four keyline bodies (sizes include the 12 px front edge), all centred on the canvas.
S = lambda n: body(36, 36, 184, 172, 36, LIP, T(n))      # square    184 x 184
P = lambda n: body(42, 30, 172, 184, 32, LIP, T(n))      # portrait  172 x 196
L = lambda n: body(30, 42, 196, 160, 32, LIP, T(n))      # landscape 196 x 172
C = lambda n: disc(128, 123, 99, 10, T(n))               # circle    198 across

def crisp(d, fill, hi=.55):
    """A small flat-glass card with sharp edges (no glow, no blur)."""
    _n[0] += 1; cid = f"k{_n[0]}"
    return (f'<clipPath id="{cid}"><path d="{d}"/></clipPath><path d="{d}" fill="{fill}"/>'
            f'<g clip-path="url(#{cid})"><path d="{d}" fill="url(#sheen)" opacity=".7"/>'
            f'<path d="{d}" fill="none" stroke="#fff" stroke-opacity="{hi}" stroke-width="4"/></g>'
            f'<path d="{d}" fill="none" stroke="#3B3F7C" stroke-opacity=".28" stroke-width="1"/>')

def knob(cx, cy, fill="url(#metal)", r=15.5):
    return (f'<circle cx="{cx}" cy="{cy+3.5}" r="{r}" fill="#3B3F7C" opacity=".45" filter="url(#halo)"/>'
            f'<circle cx="{cx}" cy="{cy}" r="{r}" fill="{fill}"/>'
            f'<circle cx="{cx}" cy="{cy}" r="{r-2}" fill="none" stroke="#fff" stroke-opacity=".7" stroke-width="2.5"/>'
            f'<ellipse cx="{cx-r*.2}" cy="{cy-r*.4}" rx="{r*.45}" ry="{r*.22}" fill="#fff" opacity=".5"/>')

def corner(x, y, sx, sy, color="url(#darkl)"):
    return stroke_part(f'M{x} {y+sy*28} V{y+sy*9} Q{x} {y} {x+sx*9} {y} H{x+sx*28}', 12, color)

def card(x, y, w, h, r, rot, fill):
    return f'<g transform="rotate({rot} {x+w/2} {y+h/2})">' + crisp(rrect(x, y, w, h, r), fill) + '</g>'

def paper(x, y, w, h, r=10):
    """A white sheet."""
    return slab(rrect(x, y, w, h, r), 0, fill="url(#metal)", sheen=False, bevel=False)

def hills(x, y, w, h, r, cid):
    return (f'<clipPath id="{cid}"><rect x="{x}" y="{y}" width="{w}" height="{h}" rx="{r}"/></clipPath><g clip-path="url(#{cid})">'
            f'<path d="M{x-6} {y+h+4} L{x+w*.32} {y+h*.5} L{x+w*.52} {y+h*.8} L{x+w*.67} {y+h*.61} L{x+w+6} {y+h+4} Z" fill="url(#darkl)" stroke="url(#darkl)" stroke-width="6" stroke-linejoin="round"/></g>')

def pen(acc):
    shaft = rrect(-12.5, 0, 25, 136, 12.5)
    tip = "M-11.5 132 L11.5 132 L1.5 166 Q0 170 -1.5 166 Z"
    return ('<g transform="translate(220 74) rotate(42)">'
        + f'<path d="{shaft}" transform="translate(-9 5)" fill="#3B3F7C" opacity=".3" filter="url(#halo)"/>'
        + f'<path d="{tip}" fill="url(#mint)" stroke="url(#mint)" stroke-width="3" stroke-linejoin="round"/>'
        + f'<path d="{shaft}" fill="#6EF4D5" opacity=".28" filter="url(#glow)"/>'
        + f'<path d="{shaft}" fill="url(#mint)" filter="url(#press)"/>'
        + f'<rect x="-12.5" y="25" width="25" height="12" fill="url(#{acc})"/>'
        + f'<rect x="-8" y="6" width="5" height="118" rx="2.5" fill="#fff" opacity=".45"/></g>')

def pol(cx, cy, r, a):
    return cx + r * math.cos(math.radians(a)), cy + r * math.sin(math.radians(a))

_front = "M40 122 Q40 114 48 113.5 L180 108 Q188 108 188.5 116 L198 226 Q199 238 187 238 L50 232 Q38 231 38 220 Z"
_side = "M188 108 L228 126 Q232 128 232 133 L226 218 Q226 224 221 227 L198 238 Z"
_flapL = "M40 114 L16 180 Q14 187 21 186 L40 183 Z"
_flapR = "M190 108 L230 126 L246 176 Q248 184 240 185 L212 190 Z"
_dome = "M28 186 V142 A100 100 0 0 1 228 142 V186 Q228 204 210 204 H46 Q28 204 28 186 Z"

def build(media='indigo-white'):
    """All icons in the Family look. Returns {name: svg string}."""
    I = {}

    # ---- round 1-5 icons, refitted to the round 6 keylines ----

    # Terminal (L): a console. Dark prompt, lit mint cursor, one accent window dot.
    n = 'terminal'
    # A dark screen fills the face, as a real terminal is dark: white prompt, lit mint cursor, three small window dots above.
    wp = 'fill="none" stroke-linecap="round" stroke-linejoin="round" stroke-width="15"'
    I[n] = svg(L(n) + key(56, 62, 6) + accent(circ(76, 62, 6), A(n)) + key(96, 62, 6)
        + part(rrect(44, 78, 168, 112, 18), "url(#darkl)")
        + f'<path d="M70 108 L100 132 L70 156" {wp} stroke="#2A2F66" stroke-opacity=".5" transform="translate(0 3)"/>'
        + f'<path d="M70 108 L100 132 L70 156" {wp} stroke="url(#metal-u)"/>'
        + lit(rrect(114, 148, 60, 15, 7.5), glow=.7, sock=False))

    # Media player (L): a film strip on the white body. Deep indigo screen, play triangle, one small lit mint hole.
    n = 'media-player'
    xs = [52 + i * 30.4 for i in range(6)]
    holes = ''.join(key(x, y, 7.5) for y in (64, 180) for x in xs if not (y == 64 and x == xs[5]))
    tri = "M114 104 L146 122 L114 140 Z"
    screen = part(rrect(48, 86, 160, 72, 13), "url(#darkl)")
    if media == 'indigo-white':     # white glass triangle, like the Settings knobs
        play = (f'<path d="{tri}" fill="#22264F" stroke="#22264F" stroke-width="9" stroke-linejoin="round" opacity=".45" transform="translate(0 3)"/>'
                f'<path d="{tri}" fill="url(#metal)" stroke="url(#metal)" stroke-width="9" stroke-linejoin="round"/>')
        extra = key(xs[5], 64, 7.5)
    elif media == 'indigo-violet':
        play = (f'<path d="{tri}" fill="#22264F" stroke="#22264F" stroke-width="9" stroke-linejoin="round" opacity=".45" transform="translate(0 3)"/>'
                f'<path d="{tri}" fill="url(#vio)" stroke="url(#vio)" stroke-width="9" stroke-linejoin="round"/>')
        extra = lit(circ(xs[5], 64, 7.5), glow=.8)
    else:                           # indigo-mint: the triangle itself is the lit part
        play = lit(tri + " " + tri, stroke=9, glow=.7) + f'<path d="{tri}" fill="url(#mint)"/>'
        extra = accent(circ(xs[5], 64, 7.5), A(n))
    I[n] = svg(L(n) + holes + extra + screen + play)

    # Settings (S): three sliders. One is on (mint), one knob is the accent.
    n = 'settings'
    I[n] = svg(S(n) + bar(60, 69, 136, 15) + lit(rrect(60, 69, 86, 15, 7.5), glow=.5) + knob(146, 76.5)
        + bar(60, 115, 136, 15) + knob(96, 122.5, f"url(#{A(n)})")
        + bar(60, 161, 136, 15) + knob(166, 168.5))

    # Screenshot (L): a picture with four matching dark crop corners. Quiet sunk picture, dark hills, a glowing yellow sun.
    n = 'screenshot'
    I[n] = svg(L(n) + well(rrect(64, 74, 128, 96, 13)) + hills(64, 74, 128, 96, 13, 'pc')
        + glowing(circ(158, 100, 12), "amber")
        + corner(49, 61, 1, 1) + corner(207, 61, -1, 1) + corner(49, 183, 1, -1) + corner(207, 183, -1, -1))

    # Network (C): a solid globe. Dark meridians, one lit mint node, one accent node.
    n = 'network'
    I[n] = svg(C(n) + '<clipPath id="gc"><circle cx="128" cy="123" r="83"/></clipPath>'
        + '<g clip-path="url(#gc)">' + stroke_part("M128 36 A38 87 0 0 0 128 210 A38 87 0 0 0 128 36 M42 123 H214 M50 77 Q128 103 206 77 M50 169 Q128 143 206 169", 10) + '</g>'
        + stroke_part(circ(128, 123, 81), 10) + lit(circ(166, 123, 17)))

    # Store (free shape, same weight): COSMIC Store's own open box with three apps and an arrow.
    n = 'store'
    I[n] = svg('<g transform="translate(128 128) scale(.88) translate(-131 -126)">'
        + card(88, 14, 108, 104, 22, 0, "url(#darkl)") + card(30, 44, 112, 84, 22, -5, "url(#mint)")
        + card(128, 72, 100, 70, 20, 6, f"url(#{A(n)})")
        + slab(_side, 0, fill="url(#side)", sheen=False, bevel=False)
        + slab(_flapL, 0, t='ice', bevel=False) + slab(_front, 0, T(n)) + slab(_flapR, 0, t='ice', bevel=False)
        + part("M100 138 Q100 132 106 132 L122 131.5 Q128 131.5 128 138 L128.5 176 L143 175.5 Q150 176 146 182 L119 220 Q115 225 111 220 L83 183 Q79 177 86 177 L100.5 176.5 Z", "url(#darkl)")
        + '</g>')

    # Text editor (P): the owner's own composition (page, six lines, pen across) on the calculator's glass.
    n = 'text-editor'
    I[n] = svg(P(n) + ''.join(bar(64, 58 + i * 24, w, 11) for i, w in enumerate([80, 128, 128, 128, 128, 48])) + pen(A(n)))

    # ProtonUp-Qt (P): a version list with a lit up arrow and one accent (chosen) version.
    n = 'protonup'
    I[n] = svg(P(n) + lit("M128 104 V60 M103 82 L128 57 L153 82", stroke=18)
        + bar(64, 126, 128, 16) + bar(64, 154, 128, 16) + bar(64, 182, 128, 16) + accent(rrect(64, 154, 46, 16, 8), A(n)))

    # USB flasher (free shape): metal plug with dark holes, lit mint light, dark bolt, accent dot.
    n = 'usb-flasher'
    I[n] = svg(slab(rrect(90, 26, 76, 72, 11), 0, fill="url(#metal)", sheen=False)
        + '<rect x="106" y="45" width="16" height="16" rx="4" fill="url(#darkl)"/><rect x="134" y="45" width="16" height="16" rx="4" fill="url(#darkl)"/>'
        + body(54, 82, 148, 136, 38, LIP, T(n)) + lit(rrect(90, 106, 76, 22, 11))
        + part("M134 142 L112 178 Q110 182 114 182 H127 L122 200 Q121 206 125 201 L147 168 Q149 164 145 164 H132 L137 145 Q138 138 134 142 Z", "url(#darkl)"))

    # System monitor (free shape: a dome, same weight): a gauge on a body. Dark dial and ticks, lit mint needle, accent hub.
    n = 'system-monitor'
    pt = lambda r, a: "%.1f %.1f" % pol(128, 158, r, -a)
    ticks = ''.join(f'<path d="M{pt(50, a)} L{pt(60, a)}" stroke="url(#darkl-u)" stroke-width="6" stroke-linecap="round"/>' for a in (30, 60, 90, 120, 150))
    I[n] = svg(slab(_dome, LIP, T(n)) + stroke_part(f"M{pt(77, 180)} A77 77 0 0 1 {pt(77, 0)}", 13) + ticks
        + lit(f"M128 158 L{pt(56, 45)}", stroke=10, glow=.8) + accent(circ(128, 158, 15), A(n)))

    # ---- round 6: the rest of the home screen and drawers ----

    # Calculator (P): a code-drawn twin of the owner's favourite, on the grid, keys centred. Lit mint screen, dark keys, one violet key.
    n = 'calculator'
    ks = ''.join(key(x, y, 15) for y in (113, 149, 185) for x in (88, 128)) + key(168, 113, 15)
    I[n] = svg(P(n) + lit(rrect(62, 50, 132, 34, 11), glow=.5) + ks + accent(rrect(153, 134, 30, 66, 15), A(n))
        + '<rect x="159" y="142" width="6" height="40" rx="3" fill="#fff" opacity=".3"/>')

    # Files (L): a folder. Darker back with a tab, a white sheet, white glass front with just two dark lines.
    n = 'files'
    # A folder that reads as a folder from across the room: tall tab, the back and a sheet show above a shorter front.
    back = "M30 118 V58 Q30 36 52 36 H96 Q108 36 115 46 L122 56 H204 Q226 56 226 78 V160 H30 Z"
    I[n] = svg(crisp(back, "url(#side)", .4) + paper(48, 70, 160, 70, 10)
        + slab("M30 112 Q30 96 46 96 H210 Q226 96 226 112 V182 Q226 202 206 202 H50 Q30 202 30 182 Z", LIP, T(n))
        + bar(54, 132, 104, 13) + bar(54, 158, 64, 13))

    # Viewer (L): a photo in front of another. Quiet picture, dark hills, glowing accent sun, three dots (one lit).
    n = 'viewer'
    I[n] = svg(card(50, 28, 168, 120, 24, -7, "url(#darkl)")
        + body(32, 62, 192, 138, 28, LIP, T(n)) + well(rrect(50, 80, 156, 90, 12)) + hills(50, 80, 156, 90, 12, 'vc')
        + glowing(circ(170, 106, 12), A(n)))

    # Document scanner (P): a page being scanned. Dark lines, a lit mint scan beam that overhangs the page, accent dot.
    n = 'scanner'
    I[n] = svg(P(n) + bar(64, 58, 88, 11) + bar(64, 82, 128, 11)
        + lit(rrect(26, 112, 204, 13, 6.5), glow=.8, sock=False)
        + bar(64, 144, 128, 11) + bar(64, 168, 128, 11) + bar(64, 192, 56, 11))

    # Disks (S): a drive. Dark platter, metal hub, accent read arm, lit mint light.
    n = 'disks'
    I[n] = svg(S(n) + part(circ(116, 116, 56)) + '<circle cx="116" cy="116" r="40" fill="none" stroke="#fff" stroke-opacity=".12" stroke-width="2"/>'
        + knob(116, 116, r=17)
        + f'<path d="M190 180 L146 138" stroke="#3B3F7C" stroke-opacity=".35" stroke-width="13" stroke-linecap="round" transform="translate(0 3)"/>'
        + f'<path d="M190 180 L146 138" stroke="url(#{A(n)}-u)" stroke-width="13" stroke-linecap="round"/>' + knob(190, 180, r=13))

    # Flatseal (C + tail): Flatseal's own roll of tape: a circle with a dark core and a little tape hanging off.
    n = 'flatseal'
    roll = "M186.4 184 H225 Q233 184 233 192 V202 Q233 210 225 210 H120 A93 93 0 1 1 186.4 184 Z"
    tab = "M211 184 H225 Q233 184 233 192 V202 Q233 210 225 210 H211 Z"
    I[n] = svg(slab(roll, 10, T(n))
        + f'<path d="{tab}" transform="translate(0 10)" fill="#2FA890" opacity=".75"/>' + lit(tab, glow=.6, sock=False)
        + part(circ(120, 117, 36)) + '<ellipse cx="110" cy="102" rx="16" ry="8" fill="#fff" opacity=".14"/>'
        + '<circle cx="120" cy="117" r="64" fill="none" stroke="#fff" stroke-opacity=".35" stroke-width="2"/>')

    # Handy (free shape): a microphone for dictation. White capsule, dark grille and stand, lit mint light, accent base.
    n = 'handy'
    I[n] = svg(stroke_part("M64 112 V120 A64 64 0 0 0 192 120 V112", 13, sock=False) + stroke_part("M128 186 V212", 13, sock=False)
        + accent(rrect(90, 212, 76, 15, 7.5), A(n), sock=False)
        + body(86, 24, 84, 130, 42, 10, T(n))
        + bar(106, 52, 44, 10) + bar(106, 73, 44, 10) + bar(106, 94, 44, 10) + lit(circ(128, 126, 8.5), glow=.8))

    # KeePassXC (C): a key on a round body. Dark key, lit mint eye, accent dot.
    n = 'keepassxc'
    I[n] = svg(C(n) + stroke_part(circ(128, 88, 24), 15) + bar(120.5, 108, 15, 84, 7.5)
        + bar(134, 150, 28, 13) + bar(134, 173, 20, 13)
        + lit(circ(128, 88, 9), glow=.8))

    # Solaar (free shape): a mouse. Lit mint wheel, dark seams, accent thumb button.
    n = 'solaar'
    I[n] = svg(body(60, 24, 136, 198, 66, LIP, T(n))
        + stroke_part("M128 100 V126", 9) + stroke_part("M66 122 Q128 142 190 122", 9)
        + lit(rrect(118, 52, 20, 44, 10), glow=.7) + accent(rrect(60, 146, 11, 36, 5.5), A(n)))

    # Keyboard configurator (L): a keyboard. Dark keys, one lit mint key, one accent key.
    n = 'keyboard'
    kx = [46 + i * 29 for i in range(6)]
    def kc(x, y, w=21): return part(rrect(x, y, w, 21, 6))
    rows = ''.join(kc(x, y) for y in (64, 94, 124) for x in kx if (x, y) not in ((kx[0], 64), (kx[4], 94)))
    I[n] = svg(L(n) + rows + accent(rrect(kx[0], 64, 21, 21, 6), A(n)) + lit(rrect(kx[4], 94, 21, 21, 6), glow=.7)
        + kc(kx[0], 154) + kc(kx[1], 154, 108) + kc(kx[5], 154))

    # Tweaks (S): the owner's favourite composition: one panel behind another, with a slider. Lit slider, accent window dot.
    n = 'tweaks'
    I[n] = svg(slab(rrect(36, 36, 150, 118, 28), 0, t='ice') + body(66, 78, 154, 130, 28, LIP, T(n))
        + accent(circ(90, 102, 7.5), A(n)) + key(111, 102, 7.5) + key(132, 102, 7.5)
        + bar(88, 156, 110, 15) + lit(rrect(88, 156, 60, 15, 7.5), glow=.5) + knob(148, 163.5))

    # Print settings (free shape): a printer. White paper in and out, dark slot, lit mint light, accent button.
    n = 'printer'
    I[n] = svg(paper(74, 24, 108, 76, 10) + bar(92, 44, 72, 9) + bar(92, 62, 48, 9)
        + body(30, 80, 196, 96, 28, LIP, T(n))
        + lit(rrect(174, 104, 30, 12, 6), glow=.8) + bar(64, 138, 128, 13)
        + paper(72, 150, 112, 74, 10) + bar(90, 172, 76, 9) + bar(90, 192, 50, 9))

    # Ground Control (free shape): a satellite dish seen from the side, pointing up and right, sending a signal.
    # White bowl, darker inside, dark feed arm and legs, lit mint signal waves, accent base light.
    n = 'ground-control'
    c = (112, 114); a_, bk, fr = 78, 50, 33             # rim half-length, depth of the back, how open the bowl looks
    ul, lr = (c[0] - a_ * .7071, c[1] - a_ * .7071), (c[0] + a_ * .7071, c[1] + a_ * .7071)
    bowl = f"M{xy(ul)} A{bk} {a_} -45 0 0 {xy(lr)} A{fr} {a_} -45 0 0 {xy(ul)} Z"
    loc = lambda x, y: (c[0] + (x + y) * .7071, c[1] + (y - x) * .7071)      # dish-local point (x along the beam) to canvas
    feed = loc(72, 0); r1, r2 = loc(6, -60), loc(6, 60); piv = loc(-40, 26)
    rot = f'transform="rotate(-45 {c[0]} {c[1]})"'
    I[n] = svg(stroke_part(f"M{xy(piv)} L80 216 M{xy(piv)} L132 216", 13, sock=False)
        + body(58, 208, 96, 18, 9, 8, T(n))
        + key(piv[0], piv[1], 13, sock=False)
        + slab(bowl, 0, T(n))
        + f'<ellipse {rot} cx="{c[0]}" cy="{c[1]}" rx="{fr}" ry="{a_}" fill="url(#side)"/>'
        + f'<ellipse {rot} cx="{c[0]-5}" cy="{c[1]}" rx="{fr-11}" ry="{a_-16}" fill="#5F5BCB" opacity=".22"/>'
        + f'<ellipse {rot} cx="{c[0]}" cy="{c[1]}" rx="{fr}" ry="{a_}" fill="none" stroke="#fff" stroke-opacity=".75" stroke-width="2.5"/>'
        + stroke_part(f"M{xy(r1)} L{xy(feed)} L{xy(r2)}", 7, sock=False) + key(feed[0], feed[1], 11, sock=False)
        + lit(arc_d(feed[0], feed[1], 24, -86, -4), stroke=9, glow=.7, sock=False)
        + lit(arc_d(feed[0], feed[1], 43, -86, -4), stroke=9, glow=.7, sock=False))

    # Install DiscoveryOS (free shape): an arrow into a drive. Dark arrow and slot, lit mint light, accent dot.
    n = 'installer'
    I[n] = svg(stroke_part("M128 28 V96 M98 70 L128 100 L158 70", 19, sock=False)
        + body(30, 122, 196, 84, 26, LIP, T(n))
        + bar(54, 157, 104, 14) + lit(circ(192, 164, 8.5), glow=.8))

    # App library (S): nine apps. Dark keys like the calculator's, one lit, one accent.
    n = 'app-library'
    def btn(cx, cy, r, fill, edge, hi=.2):
        d = circ(cx, cy, r)
        return (f'<path d="{d}" transform="translate(0 6)" fill="{edge}"/><path d="{d}" fill="{fill}"/>'
                f'<ellipse cx="{cx-r*.2}" cy="{cy-r*.42}" rx="{r*.5}" ry="{r*.26}" fill="#fff" opacity="{hi}"/>')
    g = [(x, y) for y in (62, 125, 188) for x in (65, 128, 191)]
    def keys(style):
        out = ''
        for (x, y) in g:
            if (x, y) == (191, 62): out += f'<path d="{circ(x, y, 27)}" fill="#6EF4D5" opacity=".5" filter="url(#glow)"/>' + btn(x, y, 27, "url(#mint)", "#2FA890", .3)
            elif (x, y) == (65, 188): out += btn(x, y, 27, f"url(#{A(n)})", "#6A35C4", .3)
            elif style == 'dark': out += btn(x, y, 27, "url(#dark)", "#3A3E78", .18)
            else: out += slab(circ(x, y, 27), 6, T(n))
        return out
    I[n] = svg(keys('dark'))
    I['app-library--glass'] = svg(keys('glass'))

    # SyncThingy (C): two arrows going round. Dark arrows, lit mint centre, accent dot.
    n = 'syncthingy'
    def arc(a0, a1, r=56):
        x0, y0 = pol(128, 123, r, a0); x1, y1 = pol(128, 123, r, a1)
        hx, hy = pol(128, 123, r, a1 + 4)
        t = math.radians(a1 + 90)   # travel direction at the end (clockwise on screen)
        nx, ny = math.cos(t), math.sin(t); px, py = -ny, nx
        head = f"M{hx+nx*17:.1f} {hy+ny*17:.1f} L{hx+px*15:.1f} {hy+py*15:.1f} L{hx-px*15:.1f} {hy-py*15:.1f} Z"
        return stroke_part(f"M{x0:.1f} {y0:.1f} A{r} {r} 0 0 1 {x1:.1f} {y1:.1f}", 13) + part(head, "url(#darkl)")
    I[n] = svg(C(n) + arc(205, 320) + arc(25, 140) + lit(circ(128, 123, 17), glow=.7))

    # Waydroid (free shape): an Android head. Dark eyes and antennae, lit mint wave, accent antenna tip.
    n = 'waydroid'
    head = "M36 190 V150 A92 92 0 0 1 220 150 V190 Q220 208 202 208 H54 Q36 208 36 190 Z"
    I[n] = svg(stroke_part("M88 78 L72 48", 10, sock=False) + stroke_part("M168 78 L184 48", 10, sock=False) + key(184, 46, 8, sock=False) + key(72, 46, 8, sock=False)
        + slab(head, LIP, T(n)) + key(94, 128, 12) + key(162, 128, 12)
        + lit("M66 176 Q81.5 158 97 176 T128 176 T159 176 T190 176", stroke=11, glow=.6))
    return I

# ---------------------------------------------------------------------------------------------
# Round 7: the rest of the set.
# ---------------------------------------------------------------------------------------------
KEYLINE.update({'notes': 'P', 'zen': 'C', 'teams': 'S', 'protontricks': 'S', 'easyeffects': 'C', 'obs': 'C', 'protonvpn': 'free',
    'spotify': 'C', 'stremio': 'free', 'workspaces': 'L', 'vscode': 'S', 'cameractrls': 'L', 'messages': 'free', 'music': 'S',
    'obsidian': 'free', 'audacity': 'C', 'apk-install': 'S', 'dev-boxes': 'S', 'doctor': 'S', 'fix-boot': 'S', 'go-back': 'C',
    'local-ai': 'free', 'undo': 'C', 'filezilla': 'S', 'boxes': 'S', 'calendar': 'S', 'characters': 'S', 'connections': 'L',
    'archives': 'P', 'firmware': 'S', 'logs': 'P', 'maps': 'free', 'papers': 'P', 'camera': 'free', 'sound-recorder': 'C',
    'weather': 'free', 'backup': 'C', 'clocks': 'C', 'fonts': 'S', 'passwords': 'L', 'kdenlive': 'L', 'lo-writer': 'P',
    'lo-calc': 'P', 'lo-impress': 'L', 'lo-draw': 'P', 'lo-math': 'P', 'lo-base': 'P', 'localsend': 'C', 'qbittorrent': 'C',
    'remmina': 'C', 'shotcut': 'S', 'signal': 'C', 'vlc': 'free', 'steam': 'C', 'lock-screen': 'free', 'power': 'C', 'foliate': 'free'})
TINT.update({'notes': 'mintw', 'zen': 'peri', 'teams': 'peri', 'easyeffects': 'ice', 'obs': 'peri', 'spotify': 'mintw',
    'workspaces': 'ice', 'vscode': 'ice', 'cameractrls': 'peri', 'messages': 'ice', 'obsidian': 'peri', 'audacity': 'ice',
    'apk-install': 'mintw', 'doctor': 'ice', 'go-back': 'peri', 'local-ai': 'peri', 'filezilla': 'ice', 'boxes': 'peri',
    'characters': 'ice', 'connections': 'peri', 'firmware': 'mintw', 'maps': 'mintw', 'camera': 'ice', 'weather': 'ice',
    'backup': 'mintw', 'clocks': 'peri', 'passwords': 'ice', 'kdenlive': 'peri', 'lo-calc': 'mintw', 'lo-impress': 'ice',
    'lo-base': 'peri', 'localsend': 'ice', 'remmina': 'peri', 'signal': 'ice', 'steam': 'peri', 'power': 'ice'})
ACC.update({'notes': 'amber', 'zen': 'rose', 'protontricks': 'rose', 'obs': 'rose', 'spotify': 'amber', 'stremio': 'sky',
    'workspaces': 'rose', 'vscode': 'sky', 'cameractrls': 'rose', 'messages': 'rose', 'music': 'rose', 'audacity': 'amber',
    'apk-install': 'amber', 'dev-boxes': 'sky', 'doctor': 'rose', 'fix-boot': 'amber', 'go-back': 'amber', 'filezilla': 'rose',
    'boxes': 'sky', 'calendar': 'rose', 'connections': 'sky', 'archives': 'amber', 'firmware': 'sky', 'logs': 'amber',
    'maps': 'rose', 'papers': 'rose', 'camera': 'rose', 'sound-recorder': 'rose', 'weather': 'amber', 'backup': 'amber',
    'clocks': 'rose', 'passwords': 'amber', 'kdenlive': 'rose', 'lo-writer': 'sky', 'lo-calc': 'amber', 'lo-impress': 'rose',
    'lo-math': 'sky', 'lo-base': 'amber', 'localsend': 'sky', 'qbittorrent': 'sky', 'remmina': 'amber', 'shotcut': 'rose',
    'signal': 'sky', 'vlc': 'amber', 'steam': 'sky', 'power': 'rose', 'foliate': 'rose'})

def xy(p): return f"{p[0]:.1f} {p[1]:.1f}"

def arc_d(cx, cy, r, a0, a1, cw=True):
    """SVG arc from screen angle a0 to a1 (degrees, 0 = right, 90 = down)."""
    sweep = 1 if cw else 0
    delta = (a1 - a0) % 360 if cw else (a0 - a1) % 360
    return f"M{xy(pol(cx, cy, r, a0))} A{r} {r} 0 {1 if delta > 180 else 0} {sweep} {xy(pol(cx, cy, r, a1))}"

def arrow_arc(cx, cy, r, a0, a1, w=13, cw=True, head=15, sock=True):
    """A dark arc with an arrowhead at its a1 end."""
    hx, hy = pol(cx, cy, r, a1)
    t = math.radians(a1 + (90 if cw else -90)); nx, ny = math.cos(t), math.sin(t); px, py = -ny, nx
    hd = f"M{hx+nx*head*1.15:.1f} {hy+ny*head*1.15:.1f} L{hx+px*head:.1f} {hy+py*head:.1f} L{hx-px*head:.1f} {hy-py*head:.1f} Z"
    return stroke_part(arc_d(cx, cy, r, a0, a1, cw), w, sock=sock) + part(hd, "url(#darkl)", sock)

def dot(cx, cy, r=7):
    """A small white glass dot."""
    return f'<circle cx="{cx}" cy="{cy}" r="{r}" fill="url(#metal)"/>'

def rpoly(pts, r):
    """A closed polygon with rounded corners."""
    n = len(pts); d = ''
    for i, p in enumerate(pts):
        def toward(q):
            Ln = math.hypot(q[0] - p[0], q[1] - p[1]); k = min(r, Ln / 2) / Ln
            return (p[0] + (q[0] - p[0]) * k, p[1] + (q[1] - p[1]) * k)
        s0, s1 = toward(pts[i - 1]), toward(pts[(i + 1) % n])
        d += f"{'M' if i == 0 else 'L'}{s0[0]:.1f} {s0[1]:.1f} Q{p[0]} {p[1]} {s1[0]:.1f} {s1[1]:.1f} "
    return d + 'Z'

def maps_icon(road='dark'):
    n = 'maps'
    sheet = rpoly([(34, 62), (95, 44), (161, 62), (222, 44), (222, 190), (161, 208), (95, 190), (34, 208)], 13)
    rd = "M60 230 Q76 150 128 132 T176 96"
    a = 'fill="none" stroke-width="11" stroke-linecap="round" stroke-linejoin="round"'
    if road == 'white':
        way = f'<path d="{rd}" {a} stroke="#2A2F66" stroke-opacity=".35" transform="translate(0 3)"/><path d="{rd}" {a} stroke="url(#metal-u)"/>'
        fold = "#1E6A54"
    else:
        way = stroke_part(rd, 11)
        fold = "#5F5BCB"
    pin = "M176 20 a31 31 0 0 1 31 31 q0 22 -31 47 q-31 -25 -31 -47 a31 31 0 0 1 31 -31 z"
    return svg(slab(sheet, 11, T(n))
        + '<clipPath id="mpc"><path d="' + sheet + '"/></clipPath><g clip-path="url(#mpc)">'
        + f'<path d="M95 44 L161 62 V208 L95 190 Z" fill="{fold}" opacity=".16"/>'
        + '<path d="M20 150 Q70 120 100 150 T170 170 T240 130" fill="none" stroke="url(#sky-u)" stroke-width="15" stroke-linecap="round" opacity=".9"/>'
        + way + '<path d="M95 44 V190 M161 62 V208" stroke="#fff" stroke-opacity=".55" stroke-width="2.5"/></g>'
        + '<ellipse cx="176" cy="98" rx="13" ry="5" fill="#2A2F66" opacity=".35"/>'
        + f'<path d="{pin}" transform="translate(0 2.5)" fill="#A82C6C" opacity=".45"/><path d="{pin}" fill="url(#rose)"/>'
        + f'<path d="{pin}" fill="url(#sheen)" opacity=".6"/>' + dot(176, 51, 11))

FOLIATE_COVER = "M22 70 Q76 46 128 64 Q180 46 234 70 V192 Q180 172 128 194 Q76 172 22 192 Z"
FOLIATE_PAGES = "M32 68 Q80 50 128 70 Q176 50 224 68 V182 Q176 166 128 186 Q80 166 32 182 Z"

def foliate_icon(cover, acc, cover_t=""):
    """Foliate: an open book on its cover, two pages of text and a ribbon bookmark (used by the default set and Nebula)."""
    lines = ''
    for i, y in enumerate((94, 116, 138, 160)):
        wl = 66 if i < 3 else 38                     # the last line of each page is short, ending on the left
        lines += stroke_part(f"M50 {y + 1} Q{50 + wl / 2:.0f} {y - 5} {50 + wl} {y + 1}", 9)
        lines += stroke_part(f"M144 {y + 1} Q{144 + wl / 2:.0f} {y - 5} {144 + wl} {y + 1}", 9)
    ribbon = "M118 176 V226 L127 216 L136 226 V176 Z"
    return (slab(FOLIATE_COVER, LIP, cover_t, fill=None if cover_t else cover, sheen=False, bevel=False)
        + accent(ribbon, acc, sock=False)
        + slab(FOLIATE_PAGES, 0, T('foliate'))
        + '<path d="M128 72 V184" stroke="#6F6AE0" stroke-opacity=".35" stroke-width="2" fill="none"/>'
        + lines)

def build2(I):
    # Notes (P): a spiral notepad. Dark rings and lines, a lit mint tick, accent dot.
    n = 'notes'
    # A spiral notepad: the rings stand up over the top edge, so its outline is different from the other pages.
    rings = ''.join(stroke_part(f"M{x} 52 V30 A8 8 0 0 1 {x+16} 30 V40", 7, sock=False) for x in (64, 96, 128, 160))
    I[n] = svg(P(n) + ''.join(key(x, 52, 6.5) for x in (64, 96, 128, 160)) + rings
        + bar(64, 86, 128, 11) + bar(64, 110, 128, 11) + bar(64, 134, 88, 11)
        + lit("M67 171 L77 181 L94 161", stroke=9, glow=.6) + bar(110, 166, 82, 11))

    # Zen (C): Zen's two rings. Dark rings, lit mint centre, accent satellite.
    n = 'zen'
    def worb(r, m, mr, w=11):
        g = math.degrees((mr + 9 + w / 2) / r)          # gap in the line round the moon
        d = arc_d(128, 128, r, m + g, m - g)
        a = f'fill="none" stroke-width="{w}" stroke-linecap="round"'
        return (f'<path d="{d}" {a} stroke="#2A2F66" stroke-opacity=".35" transform="translate(0 4)"/>'
                f'<path d="{d}" {a} stroke="url(#metal-u)"/>' + key(*pol(128, 128, r, m), mr, sock=False))
    I[n] = svg(worb(96, -42, 15) + worb(58, 152, 13)
        + f'<circle cx="128" cy="128" r="30" fill="#6EF4D5" opacity=".55" filter="url(#glow)"/>'
        + f'<circle cx="128" cy="132" r="27" fill="#2FA890" opacity=".6"/>' + f'<circle cx="128" cy="128" r="27" fill="url(#mint)"/>'
        + '<ellipse cx="119" cy="117" rx="11" ry="6" fill="#fff" opacity=".35"/>')

    # Teams (S): two people. Dark person, accent person, lit mint status dot.
    n = 'teams'
    I[n] = svg(S(n) + key(106, 96, 23) + part("M62 182 Q62 136 106 136 Q150 136 150 182 Z")
        + accent(circ(172, 120, 15), A(n)) + accent("M148 182 Q148 148 172 148 Q196 148 196 182 Z", A(n)))

    # Protontricks (S): a wine glass. Dark glass, accent wine, lit mint sparkle.
    n = 'protontricks'
    I[n] = svg(S(n) + part("M88 62 H168 Q168 124 128 128 Q88 124 88 62 Z") + stroke_part("M128 128 V172", 11) + bar(98, 172, 60, 13)
        + f'<path d="M97 92 H159 Q154 117 128 119 Q102 117 97 92 Z" fill="url(#{A(n)})"/>')

    # EasyEffects (C): three faders. Dark tracks, one lit, one accent knob.
    n = 'easyeffects'
    I[n] = svg(C(n) + bar(86, 70, 13, 106) + bar(121.5, 70, 13, 106) + bar(157, 70, 13, 106)
        + lit(rrect(86, 118, 13, 58, 6.5), glow=.5) + knob(92.5, 118, r=13) + knob(128, 150, f"url(#{A(n)})", 13) + knob(163.5, 96, r=13))

    # OBS (C): OBS's three blades in a ring. Dark ring and blades, one accent blade, lit mint centre.
    n = 'obs'
    b = [pol(128, 123, 34, a) for a in (-90, 30, 150)]
    I[n] = svg(C(n) + stroke_part(circ(128, 123, 70), 11) + key(b[1][0], b[1][1], 20) + key(b[2][0], b[2][1], 20)
        + accent(circ(b[0][0], b[0][1], 20), A(n)))

    # Proton VPN (free shape): Proton's rounded triangle. Dark inner triangle, lit mint dot, accent tip.
    n = 'protonvpn'
    tri = "M56 40 H200 Q232 40 216 68 L148 190 Q128 224 108 190 L40 68 Q24 40 56 40 Z"
    pv = "M117 97 H139 L128 116 Z"
    I[n] = svg(slab(tri, LIP, T(n)) + stroke_part("M84 78 H172 L128 156 Z", 14)
        + lit(pv + " " + pv, stroke=7, glow=.7) + f'<path d="{pv}" fill="url(#mint)"/>')

    # Spotify (C): three sound waves. Dark waves, the smallest lit, accent dot.
    n = 'spotify'
    I[n] = svg(C(n) + stroke_part("M72 98 Q128 74 184 102", 16) + stroke_part("M82 132 Q128 112 174 136", 14)
        + lit("M94 164 Q128 150 162 168", stroke=12, glow=.6))

    # Stremio (free shape): a rounded diamond with a play triangle. Lit mint triangle, accent dot.
    n = 'stremio'
    dia = "M128 26 Q140 26 150 36 L214 100 Q236 122 214 144 L150 208 Q128 230 106 208 L42 144 Q20 122 42 100 L106 36 Q116 26 128 26 Z"
    tri = "M114 100 L152 122 L114 144 Z"
    I[n] = svg('<g transform="translate(128 124) scale(.92) translate(-128 -128)">' + slab(dia, LIP, T(n))
        + stroke_part(tri, 10) + f'<path d="{tri}" fill="url(#darkl-u)"/>' + '</g>')

    # Workspaces (L): three windows. Dark windows, three dots (one lit), accent window dot.
    n = 'workspaces'
    I[n] = svg(L(n) + part(rrect(50, 64, 74, 96, 13), "url(#darkl)") + part(rrect(134, 64, 72, 43, 12), "url(#darkl)")
        + part(rrect(134, 117, 72, 43, 12), "url(#darkl)")
        + key(108, 181, 5.5) + lit(circ(128, 181, 7), glow=.9) + key(148, 181, 5.5))

    # VS Code (S): code brackets. Dark brackets, a lit mint slash, accent dot.
    n = 'vscode'
    I[n] = svg(S(n) + stroke_part("M100 88 L66 122 L100 156", 15) + stroke_part("M156 88 L190 122 L156 156", 15)
        + lit("M140 84 L116 160", stroke=13, glow=.6))

    # Camera controls (L): a lens beside two sliders. Dark lens with a lit mint centre, accent knob.
    n = 'cameractrls'
    I[n] = svg(L(n) + part(circ(88, 122, 36)) + '<circle cx="88" cy="122" r="24" fill="none" stroke="#fff" stroke-opacity=".2" stroke-width="3"/>'
        + lit(circ(88, 122, 10), glow=.8)
        + bar(140, 94, 66, 13) + knob(176, 100.5, r=12) + bar(140, 138, 66, 13) + knob(156, 144.5, f"url(#{A(n)})", 12))

    # Messages (free shape): a speech bubble. Three dots, one lit, with an accent notification dot.
    n = 'messages'
    bub = "M56 38 H200 Q226 38 226 64 V148 Q226 174 200 174 H122 L88 206 Q78 214 78 202 V174 H56 Q30 174 30 148 V64 Q30 38 56 38 Z"
    I[n] = svg(slab(bub, LIP, T(n)) + key(90, 106, 12.5) + key(128, 106, 12.5) + key(166, 106, 12.5))

    # Music (S): two notes. Dark stems and one dark head, one lit mint head, accent dot.
    n = 'music'
    def head(cx, cy): return f"M{cx-19.7:.1f} {cy+7.2:.1f} A21 16 -20 1 1 {cx+19.7:.1f} {cy-7.2:.1f} A21 16 -20 1 1 {cx-19.7:.1f} {cy+7.2:.1f} Z"
    note = (head(94, 166) + " " + head(162, 152) + " M103 86 H115 V166 H103 Z M171 72 H183 V152 H171 Z"
            + " M103 74 L183 60 V84 L103 98 Z")
    I[n] = svg(S(n) + part(note, "url(#darkl)")
        + f'<path d="{note}" fill="none" stroke="url(#darkl-u)" stroke-width="4" stroke-linejoin="round"/>'
        + '<ellipse cx="88" cy="160" rx="9" ry="5" fill="#fff" opacity=".14" transform="rotate(-20 88 160)"/>'
        + '<ellipse cx="156" cy="146" rx="9" ry="5" fill="#fff" opacity=".14" transform="rotate(-20 156 146)"/>')

    # Obsidian (free shape): a crystal. Dark facet lines, lit mint heart, accent dot.
    n = 'obsidian'
    gem = "M134 24 Q142 22 150 30 L198 76 Q206 84 208 94 L216 152 Q218 164 210 172 L158 224 Q150 230 140 228 L96 222 Q86 220 80 210 L44 152 Q38 142 42 132 L66 62 Q70 52 80 48 Z"
    I[n] = svg(slab(gem, 10, T(n)) + stroke_part("M136 30 L122 112 L46 146 M122 112 L150 224 M122 112 L212 158", 8)
        + lit(circ(122, 112, 11), glow=.8))

    # Audacity (C): headphones round a waveform. Dark headphones, lit mint wave, accent dot.
    n = 'audacity'
    I[n] = svg(C(n) + stroke_part("M72 134 V126 A56 56 0 0 1 184 126 V134", 12) + bar(60, 128, 24, 46, 10) + bar(172, 128, 24, 46, 10)
        + lit("M100 150 L111 132 L122 162 L134 124 L146 154 L156 140", stroke=8, glow=.6))

    # Install an Android app (S): an arrow into an Android head. Lit mint arrow, dark head, accent dot.
    n = 'apk-install'
    I[n] = svg(S(n) + lit("M128 58 V104 M108 86 L128 106 L148 86", stroke=14, glow=.6)
        + part("M78 186 V166 A50 50 0 0 1 178 166 V186 Q178 190 174 190 H82 Q78 190 78 186 Z") + dot(108, 160, 6.5) + dot(148, 160, 6.5))

    # Dev boxes (S): a terminal inside a box. Dark box and prompt, lit mint cursor, accent corner.
    n = 'dev-boxes'
    I[n] = svg(S(n) + stroke_part(rrect(62, 68, 132, 108, 20), 12) + stroke_part("M90 100 L114 121 L90 142", 12)
        + lit(rrect(124, 134, 40, 12, 6)))

    # Doctor (S): a health check. Quiet screen with a lit mint pulse, dark bar, accent plus.
    n = 'doctor'
    I[n] = svg(S(n) + well(rrect(56, 62, 144, 86, 14)) + lit("M68 106 H98 L110 82 L128 130 L142 98 L152 106 H188", stroke=8, glow=.7)
        + bar(56, 168, 84, 14) + accent("M170 158 h12 v9 h9 v12 h-9 v9 h-12 v-9 h-9 v-12 h9 z", A(n)))

    # Fix startup (S): a spanner. Dark spanner, lit mint nut, accent dot.
    n = 'fix-boot'
    I[n] = svg(S(n) + stroke_part("M94 156 L146 104", 19) + stroke_part(arc_d(164, 86, 24, -5, 275), 15)
        + lit(circ(164, 86, 10), glow=.8))

    # Go back (C): a clock running backwards. Dark arrow and hand, lit mint hand, accent hub.
    n = 'go-back'
    I[n] = svg(C(n) + arrow_arc(128, 123, 66, 300, 200, 13, cw=False) + stroke_part("M128 123 V88", 10)
        + stroke_part("M128 123 L152 138", 10) + accent(circ(128, 123, 10), A(n)))

    # Local AI (free shape): a chip with pins. Dark pins, lit mint core, accent dot.
    n = 'local-ai'
    pins = ''.join(bar(x, y, 13, 26, sock=False) for x in (89, 121.5, 154) for y in (30, 190)) \
         + ''.join(bar(x, y, 26, 13, sock=False) for y in (83, 115.5, 148) for x in (30, 200))
    I[n] = svg(pins + body(50, 50, 156, 144, 28, LIP, T(n)) + stroke_part(rrect(92, 86, 72, 72, 16), 10)
        + lit(rrect(110, 104, 36, 36, 10), glow=.8))

    # Undo (C): a turn-back arrow. Dark arrow, lit mint end, accent dot.
    n = 'undo'
    I[n] = svg(C(n) + stroke_part("M100 100 H148 A36 36 0 0 1 148 172 H110", 15) + part("M72 100 L104 76 V124 Z", "url(#darkl)")
)

    # FileZilla (S): files going up and down. Dark up arrow, lit mint down arrow, accent dot.
    n = 'filezilla'
    I[n] = svg(S(n) + stroke_part("M98 166 V86 M75 109 L98 86 L121 109", 15)
        + lit("M158 78 V158 M135 135 L158 158 L181 135", stroke=15, glow=.5))

    # Boxes (S): a computer inside a screen. Quiet screen, lit mint box, dark stand, accent dot.
    n = 'boxes'
    # A computer inside a screen: the screen is dark and the computer in it is lit.
    I[n] = svg(S(n) + part(rrect(54, 58, 148, 100, 15), "url(#darkl)") + lit(rrect(106, 84, 44, 44, 10), glow=.7, sock=False)
        + bar(100, 174, 56, 13))

    # Calendar (S): a dark header with rings, a grid of days, one lit, one accent.
    n = 'calendar'
    days = [(x, y) for y in (110, 142, 174) for x in (70, 108.7, 147.3, 186)]
    I[n] = svg(S(n) + part(rrect(54, 54, 148, 28, 12), "url(#darkl)") + dot(86, 68, 6) + dot(170, 68, 6)
        + ''.join(key(x, y, 9.5) for (x, y) in days if (x, y) not in ((147.3, 142), (70, 174)))
        + lit(circ(147.3, 142, 10), glow=.7) + accent(circ(70, 174, 10), A(n)))

    # Characters (S): symbols. A dark star, a lit mint diamond, an accent heart.
    n = 'characters'
    star = "M" + " L".join(xy(pol(110, 112, 46 if i % 2 == 0 else 20, -90 + i * 36)) for i in range(10)) + " Z"
    heart = "M176 100 C164 88 150 96 154 110 C156 120 168 128 176 134 C184 128 196 120 198 110 C202 96 188 88 176 100 Z"
    I[n] = svg(S(n) + f'<g stroke-linejoin="round">' + part(star) + f'<path d="{star}" fill="none" stroke="url(#darkl-u)" stroke-width="8" stroke-linejoin="round"/></g>'
        + accent(heart, A(n)) + lit("M176 152 L192 170 L176 188 L160 170 Z", glow=.7))

    # Connections (L): two screens joined. Dark screens, lit mint link, accent dot.
    n = 'connections'
    I[n] = svg(L(n) + part(rrect(46, 82, 66, 52, 11), "url(#darkl)") + part(rrect(144, 82, 66, 52, 11), "url(#darkl)")
        + bar(66, 144, 26, 10) + bar(164, 144, 26, 10) + lit("M112 108 H144", stroke=10, glow=.8))

    # Archives (P): a zip. Dark teeth, accent pull, lit mint dot.
    n = 'archives'
    teeth = ''.join(bar(112 if i % 2 == 0 else 126, 46 + i * 15, 18, 10) for i in range(7))
    I[n] = svg(P(n) + teeth + accent(rrect(116, 156, 24, 40, 9), A(n)) + dot(128, 182, 5.5))

    # Firmware (S): a chip being updated. Dark chip and pins, lit mint arrow, accent dot.
    n = 'firmware'
    pins = ''.join(bar(x, y, 18, 10) for y in (90, 117, 144) for x in (62, 176))
    I[n] = svg(S(n) + pins + part(rrect(86, 80, 84, 84, 16), "url(#darkl)")
        + lit("M128 144 V104 M110 120 L128 102 L146 120", stroke=11, glow=.7))

    # Logs (P): a page under a magnifier. Dark lines and magnifier, lit mint lens, accent bullet.
    n = 'logs'
    # A page under a big magnifier that hangs over its edge, so the lens is what you see first.
    I[n] = svg(P(n) + bar(64, 58, 128, 11) + bar(64, 82, 128, 11) + bar(64, 106, 96, 11) + bar(64, 130, 52, 11)
        + stroke_part("M174 186 L210 222", 18, sock=False)
        + lit(circ(146, 158, 26), glow=.45) + stroke_part(circ(146, 158, 34), 15))

    # Maps (free shape): a folded map you can read from far away (2026-12-07): three folded panels, a blue river,
    # a road and a big rose pin. The road is a dark working part here; Opal passes road='white'.
    I['maps'] = maps_icon()

    # Papers (P): a document in front of another. Quiet picture, dark lines, lit mint bookmark, accent dot.
    n = 'papers'
    I[n] = svg(card(62, 26, 150, 170, 26, 5, "url(#side)") + body(42, 44, 160, 170, 28, LIP, T(n))
        + well(rrect(62, 64, 120, 54, 10)) + bar(62, 134, 120, 11) + bar(62, 157, 120, 11) + bar(62, 180, 64, 11)
        + lit(rrect(154, 44, 18, 38, 5), glow=.6) + accent(circ(172, 185, 7.5), A(n)))

    # Camera (free shape): a camera. Dark lens with a lit mint centre, accent shutter light.
    n = 'camera'
    I[n] = svg(bar(84, 42, 64, 30, 10, sock=False) + body(30, 60, 196, 142, 30, LIP, T(n))
        + part(circ(128, 132, 46)) + '<circle cx="128" cy="132" r="31" fill="none" stroke="#fff" stroke-opacity=".2" stroke-width="3"/>'
        + lit(circ(128, 132, 13), glow=.8) + accent(rrect(176, 80, 30, 15, 7.5), 'amber'))

    # Sound recorder (C): a waveform. Dark bars, the middle one lit, accent record dot.
    n = 'sound-recorder'
    # A big rose record button between two short waveforms: the record button is the real colour of recording.
    hs = [30, 58, 30]
    I[n] = svg(C(n) + ''.join(bar(44 + i * 19, 123 - h / 2, 12, h) for i, h in enumerate(hs))
        + ''.join(bar(164 + i * 19, 123 - h / 2, 12, h) for i, h in enumerate(hs[::-1]))
        + '<circle cx="128" cy="123" r="33" fill="#FF8FC0" opacity=".45" filter="url(#glow)"/>'
        + accent(circ(128, 123, 29), A(n)) + '<ellipse cx="119" cy="111" rx="12" ry="6" fill="#fff" opacity=".35"/>')

    # Weather (free shape): a cloud in front of a yellow sun. Dark rain, one lit mint drop.
    n = 'weather'
    cloud = "M72 206 Q30 206 30 166 Q30 132 64 126 Q74 90 112 90 Q148 90 160 122 Q200 120 204 162 Q206 206 164 206 Z"
    I[n] = svg('<g transform="translate(10 -8)">' + glowing(circ(156, 108, 46), "amber", .6) + slab(cloud, 10, T(n)) + '</g>')

    # Backup (C): a circling arrow round a drive light. Dark arrow, lit mint centre, accent dot.
    n = 'backup'
    I[n] = svg(C(n) + arrow_arc(128, 123, 62, 140, 60, 14, cw=True) + lit(circ(128, 123, 16), glow=.7))

    # Clocks (C): a clock face. Dark ticks and hand, lit mint hand, accent hub.
    n = 'clocks'
    # An alarm clock, so its outline differs from the other round apps: two bells and two feet round the face.
    I[n] = svg(stroke_part("M76 198 L64 218 M180 198 L192 218", 12, sock=False)
        + ''.join(f'<g transform="rotate({a + 90} {pol(128, 134, 84, a)[0]:.1f} {pol(128, 134, 84, a)[1]:.1f})">'
                  + slab(f"M{pol(128, 134, 84, a)[0] - 34:.1f} {pol(128, 134, 84, a)[1]:.1f} a34 30 0 0 1 68 0 Z", 0, T(n)) + '</g>'
                  for a in (-128, -52))
        + stroke_part("M128 48 V38", 10, sock=False) + stroke_part("M112 34 H144", 10, sock=False)
        + disc(128, 134, 86, 10, T(n))
        + ''.join(key(*pol(128, 134, 64, a), 6) for a in (0, 90, 180, 270))
        + stroke_part("M128 134 V90", 11) + stroke_part("M128 134 L160 152", 11) + accent(circ(128, 134, 11), A(n)))

    # Fonts (S): a letterform. Dark A, lit mint baseline, accent dot.
    n = 'fonts'
    I[n] = svg(S(n) + stroke_part("M76 172 L112 74 L148 172 M90 138 H134", 15) + lit(rrect(166, 78, 12, 94, 6), glow=.7))

    # Passwords (L): a password box. Dark box with white dots, one lit, and an accent key dot.
    n = 'passwords'
    I[n] = svg(L(n) + part(rrect(50, 84, 156, 48, 16), "url(#darkl)") + dot(80, 108, 7.5) + dot(108, 108, 7.5) + dot(136, 108, 7.5)
        + lit(circ(170, 108, 9), glow=.9) + bar(50, 158, 96, 13))

    # Kdenlive (L): a video timeline. Dark clips, one accent clip, lit mint playhead.
    n = 'kdenlive'
    I[n] = svg(L(n) + part(rrect(50, 70, 60, 24, 9), "url(#darkl)") + accent(rrect(118, 70, 50, 24, 9), A(n))
        + part(rrect(50, 104, 38, 24, 9), "url(#darkl)") + part(rrect(96, 104, 100, 24, 9), "url(#darkl)")
        + part(rrect(70, 138, 76, 24, 9), "url(#darkl)") + part(rrect(154, 138, 52, 24, 9), "url(#darkl)")
        + lit("M140 58 V178", stroke=7, glow=.8) + lit(circ(140, 58, 8), glow=.6))

    # LibreOffice Writer (P): text with a drop block. Dark lines, accent block, lit mint cursor.
    n = 'lo-writer'
    I[n] = svg(P(n) + bar(64, 58, 128, 11) + bar(64, 82, 128, 11) + bar(64, 106, 76, 11) + lit(rrect(148, 102, 9, 19, 4.5), glow=.8)
        + accent(rrect(64, 140, 44, 44, 11), A(n)) + bar(120, 144, 72, 11) + bar(120, 168, 48, 11))

    # LibreOffice Calc (P): a sheet of cells. Dark cells, one lit, one accent.
    n = 'lo-calc'
    cells_ = [(x, y) for y in (58, 92, 126, 160) for x in (62, 107, 152)]
    I[n] = svg(P(n) + ''.join(part(rrect(x, y, 38, 24, 8), "url(#darkl)") for (x, y) in cells_ if (x, y) not in ((107, 92), (152, 160)))
        + lit(rrect(107, 92, 38, 24, 8), glow=.6) + accent(rrect(152, 160, 38, 24, 8), A(n)))

    # LibreOffice Impress (L): a slide with a chart. Quiet slide, dark bars, one lit bar, accent dot.
    n = 'lo-impress'
    I[n] = svg(L(n) + well(rrect(52, 62, 152, 92, 13)) + bar(74, 112, 18, 32, 6) + bar(102, 92, 18, 52, 6) + lit(rrect(130, 76, 18, 68, 6), glow=.6)
        + bar(92, 170, 72, 13))

    # LibreOffice Draw (P): shapes. Dark circle, lit mint square, accent triangle.
    n = 'lo-draw'
    I[n] = svg(P(n) + key(100, 92, 34) + lit(rrect(140, 112, 38, 38, 10), glow=.6)
        + accent("M96 190 L74 152 Q70 144 80 144 L112 144 Q122 144 118 152 Z", A(n)) + bar(138, 176, 48, 12))

    # LibreOffice Math (P): plus, minus, times, equals. The equals is lit; accent dot.
    n = 'lo-math'
    I[n] = svg(P(n) + stroke_part("M68 88 H112 M90 66 V110", 12) + stroke_part("M146 88 H190", 12)
        + stroke_part("M74 142 L106 174 M106 142 L74 174", 12) + lit("M148 148 H188 M148 168 H188", stroke=11, glow=.6))

    # LibreOffice Base (P): a stack of data. Dark discs, lit mint light, accent light.
    n = 'lo-base'
    I[n] = svg(P(n) + ''.join(part(rrect(70, y, 116, 36, 18), "url(#darkl)") for y in (58, 104, 150))
        + lit(circ(164, 76, 7), glow=.9) + dot(164, 122, 5.5) + dot(164, 168, 5.5))

    # LocalSend (C): a signal ring. Dark ring pieces, lit mint centre, accent satellite.
    n = 'localsend'
    pl = "M172 82 L84 113 L118 131 L131 166 Z"
    I[n] = svg(C(n) + ''.join(stroke_part(arc_d(128, 123, 70, a + 16, a + 74), 11) for a in (0, 90, 180, 270))
        + lit(pl + " " + pl, stroke=7, glow=.6) + f'<path d="{pl}" fill="url(#mint)"/>'
        + '<path d="M118 131 L172 82 L131 166 Z" fill="#1F9C84" opacity=".45"/>')

    # qBittorrent (C): a download. Dark arrow and tray, lit mint progress, accent dot.
    n = 'qbittorrent'
    I[n] = svg(C(n) + stroke_part("M128 62 V126 M103 102 L128 127 L153 102", 15) + stroke_part("M84 142 V160 H172 V142", 13)
        + lit(rrect(98, 178, 60, 11, 5.5), glow=.7))

    # Remmina (C): two arrows meeting. One dark, one lit, accent dot.
    n = 'remmina'
    I[n] = svg(C(n) + stroke_part("M80 90 L113 123 L80 156", 16) + lit("M176 90 L143 123 L176 156", stroke=15, glow=.5))

    # Shotcut (S): a clip being cut. Dark clips, lit mint cut line, accent marker.
    n = 'shotcut'
    I[n] = svg(S(n) + part(rrect(54, 94, 62, 56, 12), "url(#darkl)") + part(rrect(140, 94, 62, 56, 12), "url(#darkl)")
        + dot(70, 108, 4.5) + dot(100, 108, 4.5) + dot(156, 136, 4.5) + dot(186, 136, 4.5)
        + lit("M128 78 V176", stroke=8, glow=.8) + accent(circ(128, 66, 10), A(n)))

    # Signal (C): Signal's speech bubble. Dark bubble, three dots (one lit), accent dot.
    n = 'signal'
    # Signal's speech bubble, now solid dark with three white dots, so it reads as a bubble from far away.
    bub = "M128 62 A54 54 0 1 1 96 159 L74 168 Q66 171 68 162 L76 141 A54 54 0 0 1 128 62 Z"
    I[n] = svg(C(n) + part(bub, "url(#darkl)") + dot(104, 116, 8.5) + dot(128, 116, 8.5) + dot(152, 116, 8.5))

    # VLC (free shape): the cone. One accent stripe, one dark stripe, lit mint light on the base.
    n = 'vlc'
    cone = "M110 40 Q128 24 146 40 L200 172 Q206 190 190 190 H66 Q50 190 56 172 Z"
    I[n] = svg(body(36, 184, 184, 30, 15, 10, T(n)) + slab(cone, 0, T(n))
        + accent("M100 82 H156 L166 106 H90 Z", A(n)) + accent("M80 130 H176 L186 154 H70 Z", A(n)))

    # Steam (C): Steam's mark. Dark ring, arm and piston, lit mint centre, accent dot.
    n = 'steam'
    k = 8.0; sx = lambda x: 128 + (x - 11.979) * k; sy = lambda y: 123 + (y - 12) * k
    P_ = lambda x, y: f"{sx(x):.1f} {sy(y):.1f}"
    big, small = (sx(15.94), sy(8.91)), (sx(8.37), sy(16.51)); rb, rs = 4.524 * k, 3.39 * k
    mech = (f"M{P_(.022, 11.037)} L{P_(6.454, 13.695)} A{rs:.1f} {rs:.1f} 0 0 1 {P_(8.554, 13.11)} L{P_(11.415, 8.969)} "
            f"A{rb:.1f} {rb:.1f} 0 1 1 {P_(15.834, 13.437)} L{P_(11.758, 16.348)} A{rs:.1f} {rs:.1f} 0 0 1 {P_(5.041, 17.176)} "
            f"L{P_(.436, 15.27)} A{12 * k:.0f} {12 * k:.0f} 0 0 1 {P_(.022, 11.037)} Z")
    gap = 'fill="none" stroke="#E4E6FF" stroke-opacity=".92"'
    I[n] = svg(C(n) + part(mech, "url(#darkl)")
        + f'<circle cx="{big[0]:.1f}" cy="{big[1]:.1f}" r="{2.64 * k:.1f}" {gap} stroke-width="{.75 * k:.1f}"/>'
        + f'<path d="{arc_d(small[0], small[1], 2.145 * k, -111, 155)}" {gap} stroke-width="{.77 * k:.1f}"/>'
        + lit(circ(round(big[0], 1), round(big[1], 1), 12), glow=.8, sock=False))

    # Lock screen (free shape): a padlock. Dark shackle and slot, lit mint keyhole, accent dot.
    n = 'lock-screen'
    I[n] = svg(stroke_part("M86 112 V84 A42 42 0 0 1 170 84 V112", 17, sock=False) + body(44, 100, 168, 114, 30, LIP, T(n))
        + bar(121, 150, 14, 36) + lit(circ(128, 146, 14), glow=.7))

    # Power (C): the power symbol. Dark ring, lit mint stem, accent dot.
    n = 'power'
    I[n] = svg(C(n) + stroke_part(arc_d(128, 128, 54, -55, 235), 16) + lit("M128 64 V122", stroke=15, glow=.6))

    # Foliate (free shape, round 15): an open book. White pages on a cover that shows at the edges,
    # dark lines of text that follow the page curve, a ribbon bookmark hanging from the spine. No mint: nothing lights up.
    n = 'foliate'
    I[n] = svg(foliate_icon("url(#side)", A(n)))
    return I

def build_all(media='indigo-white'):
    return build2(build(media))

I = build_all()


if __name__ == '__main__':
    out = sys.argv[1]; os.makedirs(out, exist_ok=True)
    for k, v in I.items():
        open(f'{out}/{k}.svg', 'w').write(v)
    print(len(I), 'icons')
