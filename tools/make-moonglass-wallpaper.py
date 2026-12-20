#!/usr/bin/env python3
"""Draws the Moonglass night sky wallpaper (3840 x 2160, Selenite): the
standard's backdrop with its glows, orbit rings from the top-right corner,
quiet stars and the two moons. aurora.jpg stays the default wallpaper.

    python3 tools/make-moonglass-wallpaper.py   (writes moonglass.jpg here)

Needs: numpy, Pillow. The result is checked in under
iso/airootfs/usr/share/backgrounds/discovery/.
"""
import numpy as np
from PIL import Image
W,H=3840,2160
s=2.0  # the standard's px at 1920 wide, doubled
top=np.array([0x0A,0x0D,0x16],float); bot=np.array([0x06,0x07,0x0D],float)
y=(np.arange(H)+.5)[:,None]; x=(np.arange(W)+.5)[None,:]
img=np.empty((H,W,3)); v=(y/H)[...,None]
img[:]=top+(bot-top)*v
def blend(c,a):
    global img
    img+= (np.array(c,float)-img)*a[...,None]
t1=np.sqrt((x/(.9*W))**2+(y/(.55*H))**2); blend((140,230,235),.12*np.clip(1-t1/.7,0,None))
t2=np.sqrt(((W-x)/(.8*W))**2+((H-y)/(.5*H))**2); blend((220,180,255),.10*np.clip(1-t2/.7,0,None))
d=np.sqrt((W-x)**2+y**2); far=np.sqrt(W*W+H*H)
mask=np.clip((.8*far-d)/(.45*far),0,1)
step=120*s; m=d%step; off=np.minimum(np.abs(m-(step-.5*s)),m+.5*s)
cov=np.clip(1-(off-.5*s)/1.0,0,1)*(d>100*s)
blend((255,255,255),.1*cov*mask)
def dot(cx,cy,r,col,a):
    global img
    x0,x1=int(cx-r-3),int(cx+r+3); y0,y1=int(cy-r-3),int(cy+r+3)
    if x1<0 or y1<0 or x0>=W or y0>=H: return
    x0,y0=max(x0,0),max(y0,0); x1,y1=min(x1,W),min(y1,H)
    yy,xx=np.mgrid[y0:y1,x0:x1]+.5
    k=np.clip(1-np.sqrt((xx-cx)**2+(yy-cy)**2)/(r+.6),0,1)*a
    img[y0:y1,x0:x1]+=(np.array(col,float)-img[y0:y1,x0:x1])*k[...,None]
star=(232,238,255)
for ty in np.arange(0,H,210*s):
    for tx in np.arange(0,W,200*s):
        for sx,sy,r,a in [(20,30,.6,.9),(120,80,.5,.6),(60,150,.7,.8),(170,20,.5,.5),(90,190,.5,.7),(185,120,.5,.4)]:
            dot(tx+sx*s,ty+sy*s,r*s,star,a)
for ty in np.arange(0,H,293*s):
    for tx in np.arange(0,W,317*s):
        for sx,sy,r,a in [(50,60,.9,1),(240,210,.75,.9),(160,260,1,.8),(290,40,.7,.9)]:
            dot(tx+sx*s,ty+sy*s,r*s,star,a)
# The two moons, resting on their orbits.
import math
for R,ang,col,sz in [(240,128,(0xBD,0xF5,0xEE),5),(480,152,(0xE3,0xC2,0xF2),4)]:
    a=math.radians(ang); cx=W+R*s*math.cos(a); cy=R*s*math.sin(a)
    dot(cx,cy,(sz+6)*s,col,.10); dot(cx,cy,(sz+2.5)*s,col,.30); dot(cx,cy,sz*.75*s,col,1)
img+=np.random.default_rng(7).uniform(-.5,.5,img.shape)  # dither against banding
Image.fromarray(np.clip(img.round(),0,255).astype(np.uint8)).save('moonglass.jpg',quality=93,subsampling=0)
