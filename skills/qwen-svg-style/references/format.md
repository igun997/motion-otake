# Format reference

## File skeleton
```xml
<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 W H" width="W" height="H">
  <title/> <desc/>
  <defs> gradients · clipPaths · motion paths (id) · patterns </defs>
  <style> CodeVideo keyframes </style>
  <!-- CodeImage -->   <g data-role="background">…</g> <g data-role="character">…</g> …
  <!-- CodeLanguage --> <text data-role="wordmark">…</text>
  <!-- CodeAudio -->   <metadata data-role="audio"><q:audio …><q:cosine …/>…</q:audio></metadata>
  <script><![CDATA[ decoder + interaction ]]></script>
</svg>
```

## data-role vocabulary (suggested)
background, sky, tile, glow, gloss · character, body, head, neck, face, hair-back, bangs, ears, eyes, brows,
nose, mouth, cheeks, accessories (glasses, hat, pencil…) · mark, orbit, live, burst · wordmark, caption ·
audio. Names should let a human (or model) find and edit a part in one search.

## CodeAudio element
```xml
<q:audio xmlns:q="urn:example:codeaudio" sampleRate="16000" hop="512" baseDb="-30">
  <q:cosine at="0.032s" gainOffsetDb="12" bins="65:127 66:-48 98:40"/>
</q:audio>
```
- Window = 2·hop samples (64 ms at 16 kHz), hop = 32 ms, sine window, MDCT (TDAC → perfect overlap-add).
- step = 10^((baseDb + gainOffsetDb)/20); coefficient X[k] = q · step.
- bins = "k:q" pairs, only the top-K non-zero coefficients per window (sparse).
- Decoder: y[n] = Σ_k X[k]·cos(π/N·(n+0.5+N/2)·(k+0.5)), out[at+n] += y[n]·w[n]·2/N.
- The Qwen-SVG paper also uses `<band>` noise envelopes for low-level background energy; add only if needed
  (e.g. breathy speech, wind).

## Animation recipes (CSS)
| Effect | Keyframes |
|---|---|
| jelly pop | `0%{scale(.4)} 60%{scale(1.07,.94)} 80%{scale(.97,1.03)} 100%{scale(1)}` with `cubic-bezier(.3,1.6,.5,1)` |
| stamp | `0%{opacity:0;scale(2.2) rotate(-14deg)} 100%{opacity:1;scale(1)}` |
| draw-in | `stroke-dasharray:1; stroke-dashoffset:1 → 0` (pathLength=1 on path) |
| breathe | `scaleY(1) ↔ scaleY(1.018)`, origin at bottom |
| sway / tilt | `rotate(-2deg) ↔ rotate(2deg)`, origin at neck/root |
| blink (SMIL) | `<animate attributeName="ry" values="14;14;1.5;14" keyTimes="0;.92;.96;1" dur="3.8s">` |
| float | `translateY(6px) ↔ translateY(-10px)`, `alternate` |
| twinkle | `scale(.55) ↔ scale(1.15) rotate(45deg)`, `transform-box:fill-box` |
| rise & fade | `translateY(40px) opacity 0 → translateY(-170px) opacity 0`, opacity 1 at 20% |
| glint | white bar inside lens `clipPath`, `translateX(-90px → 90px)` |
