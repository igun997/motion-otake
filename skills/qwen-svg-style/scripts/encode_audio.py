#!/usr/bin/env python3
"""Encode audio into Qwen-SVG-style <cosine> windows (MDCT, sparse, quantized).
Usage: encode_audio.py --wav in.wav | --chime   [--sr 16000 --hop 512 --topk 20 --base -30]
Prints the <metadata> block to stdout and SNR to stderr."""
import argparse, math, sys, wave
import numpy as np
ap=argparse.ArgumentParser()
ap.add_argument('--wav'); ap.add_argument('--chime',action='store_true')
ap.add_argument('--sr',type=int,default=16000); ap.add_argument('--hop',type=int,default=512)
ap.add_argument('--topk',type=int,default=20); ap.add_argument('--base',type=float,default=-30.0)
ap.add_argument('--ns',default='urn:example:codeaudio')
a=ap.parse_args(); SR,N=a.sr,a.hop
if a.wav:
    w=wave.open(a.wav); ch,sw,fr=w.getnchannels(),w.getsampwidth(),w.getframerate()
    raw=np.frombuffer(w.readframes(w.getnframes()),dtype={1:np.uint8,2:np.int16,4:np.int32}[sw]).astype(float)
    if sw==1: raw-=128
    x=raw.reshape(-1,ch).mean(1)/float(2**(8*sw-1))
    if fr!=SR: x=np.interp(np.arange(0,len(x)*SR/fr)*fr/SR,np.arange(len(x)),x)
else:
    t=np.arange(int(SR*1.1))/SR
    x=(0.55*np.sin(2*np.pi*1046.5*t)*np.exp(-t*4.5)+0.35*np.sin(2*np.pi*1568*t)*np.exp(-t*6)
       +0.12*np.sin(2*np.pi*2093*t)*np.exp(-t*9))*np.minimum(1,t/0.004)
L=len(x); x=np.concatenate([np.zeros(N),x,np.zeros(2*N)])
win=np.sin(np.pi*(np.arange(2*N)+0.5)/(2*N))
C=np.cos(np.pi/N*(np.arange(2*N)[:,None]+0.5+N/2)*(np.arange(N)[None,:]+0.5))
rec=np.zeros(len(x)); lines=[]
for f in range((len(x)-2*N)//N+1):
    X=(x[f*N:f*N+2*N]*win)@C; pk=np.abs(X).max()
    if pk<1e-3: continue
    off=round(20*math.log10(pk/127)-a.base); step=10**((a.base+off)/20)
    q=np.round(X/step).astype(int); idx=[i for i in sorted(np.argsort(-np.abs(q))[:a.topk]) if q[i]]
    Xq=np.zeros(N); Xq[idx]=q[idx]*step; rec[f*N:f*N+2*N]+=(C@Xq)*win*(2/N)
    lines.append(f'    <q:cosine at="{f*N/SR:.3f}s" gainOffsetDb="{off}" bins="'+' '.join(f'{i}:{q[i]}' for i in idx)+'"/>')
xa,ra=x[N:N+L],rec[N:N+L]
print(f'SNR {10*np.log10((xa**2).sum()/max(((xa-ra)**2).sum(),1e-12)):.1f} dB, {len(lines)} windows',file=sys.stderr)
print(f'<metadata data-role="audio">\n  <q:audio xmlns:q="{a.ns}" sampleRate="{SR}" hop="{N}" baseDb="{a.base}">')
print('\n'.join(lines)); print('  </q:audio>\n</metadata>')
