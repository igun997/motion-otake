#!/usr/bin/env python3
"""Deterministic previews of an animated SVG (CSS + SMIL) with Playwright/Chromium.
preview.py file.svg [--times 0.5,1.5,3] [--sheet sheet.png] [--gif out.gif --seconds 8 --fps 20 --scale 0.6]
Install: pip install playwright pillow && playwright install chromium (or pass --chrome /path/to/chrome)."""
import argparse, asyncio, os, re
from PIL import Image
from playwright.async_api import async_playwright
ap=argparse.ArgumentParser(); ap.add_argument('svg')
ap.add_argument('--times',default='0.5,1.5,3,6'); ap.add_argument('--sheet',default='sheet.png')
ap.add_argument('--gif'); ap.add_argument('--seconds',type=float,default=8); ap.add_argument('--fps',type=int,default=20)
ap.add_argument('--scale',type=float,default=0.6); ap.add_argument('--chrome')
a=ap.parse_args()
vb=re.search(r'viewBox="[\d.\s-]*?([\d.]+)\s+([\d.]+)"',open(a.svg).read())
W,H=(int(float(vb.group(1))),int(float(vb.group(2)))) if vb else (512,512)
SEEK="t=>{const s=document.documentElement;if(s.pauseAnimations){s.pauseAnimations();s.setCurrentTime(t);}document.getAnimations().forEach(x=>{x.pause();x.currentTime=t*1000;});}"
async def shot(pg,t,path):
    await pg.evaluate(f"({SEEK})({t})"); await pg.screenshot(path=path)
    im=Image.open(path).convert('RGB'); return im.resize((int(W*a.scale),int(H*a.scale)),Image.LANCZOS)
async def main():
    async with async_playwright() as p:
        kw={'executable_path':a.chrome} if a.chrome else {}
        b=await p.chromium.launch(args=['--no-sandbox'],**kw); pg=await b.new_page(viewport={'width':W,'height':H})
        errs=[]; pg.on('pageerror',lambda e:errs.append(str(e))); pg.on('console',lambda m:m.type=='error' and errs.append(m.text))
        await pg.goto('file://'+os.path.abspath(a.svg))
        ims=[await shot(pg,float(t),'/tmp/_f.png') for t in a.times.split(',')]
        sheet=Image.new('RGB',(sum(i.width for i in ims),ims[0].height),'white'); x=0
        for i in ims: sheet.paste(i,(x,0)); x+=i.width
        sheet.save(a.sheet); print('sheet ->',a.sheet)
        if a.gif:
            fr=[(await shot(pg,i/a.fps,'/tmp/_g.png')).quantize(128) for i in range(int(a.seconds*a.fps))]
            fr[0].save(a.gif,save_all=True,append_images=fr[1:],duration=int(1000/a.fps),loop=0); print('gif ->',a.gif)
        print('errors:',errs or 'none'); await b.close()
asyncio.run(main())
