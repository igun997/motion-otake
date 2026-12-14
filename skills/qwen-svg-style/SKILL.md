---
name: qwen-svg-style
description: Build pictures, animations, text and sound as one hand-editable SVG file in the style of Qwen-SVG (CodeImage, CodeVideo, CodeLanguage, CodeAudio). Use for animated icons, mascots, logos, stickers and small scenes delivered as pure code.
---

# Qwen-SVG style: media as pure code

Qwen-SVG (Qwen team, Dec 2026, arXiv 2612.15631, github.com/QwenLM/Qwen-SVG) treats executable code as the
single representation for vision, language and audio. Every visible or audible thing is an element whose
attributes ARE the controls. This skill reproduces that way of working by hand (no model weights needed):
one self-contained `.svg` that renders, moves, carries its own text and plays its own sound in a browser.

## The four layers

| Layer | What it carries | Elements |
|---|---|---|
| CodeImage | shapes, light, material | `<path>`, basic shapes, `<linearGradient>`/`<radialGradient>`, opacity for glass, `<g data-role>` per object/part |
| CodeVideo | motion over time | CSS `@keyframes` or SMIL `<animate>`, `<animateTransform>`, `<animateMotion>` + `<mpath>` |
| CodeLanguage | words | `<text>`/`<tspan>` for typesetting (one line = one element); `<path>` outlines for calligraphy/logos, each glyph its own `<g>` with `ink` (outline) and `median` (stroke order) paths |
| CodeAudio | sound | quantized MDCT coefficients in `<cosine at gainOffsetDb bins>` windows (+ optional `<band>` noise envelope), decoded by an inline JS renderer |

Details, attribute vocabulary and animation recipes: `references/format.md`.

## Workflow

1. **Concept first.** Write 2–3 lines: subject, mood, palette (4–6 colors + one ink color), what moves, what
   sound (if any). Keep designs original — do not recreate existing characters, logos or someone else's artwork.
2. **Block out CodeImage coarse → fine.** Order layers back to front: background → large masses (body, hair
   back) → mid parts (face, clothing) → features (eyes, mouth) → front details (bangs, glasses, props) → FX
   (gloss, sparkles). Wrap every part in `<g data-role="...">` with a readable name. Put reusable geometry
   in `<defs>` (gradients, clipPaths, motion paths with `id`).
3. **Style rules that read well small:** consistent ink stroke (e.g. 6–9 px at 512–800 px canvas),
   `stroke-linejoin="round"`, an offset dark copy (translate 0,8–12) under key shapes for a sticker/depth look,
   one radial glow behind the subject, a top gloss gradient. Test at 48 px and 16 px for icons.
4. **Add CodeVideo, one rule per aspect.** Separate keyframes for intro (pop/draw/stamp), idle loops
   (breathe, sway, blink, float, twinkle) and travel (`animateMotion`). Stagger with `animation-delay`.
   Always set `transform-origin` + `transform-box:view-box` on SVG groups. Add
   `@media (prefers-reduced-motion:reduce){*{animation:none!important}}`.
   Line draw-in: put `pathLength="1"` on the **path itself** (it is not inherited through `<use>`), then
   `stroke-dasharray:1; stroke-dashoffset:1 → 0`.
5. **Add CodeLanguage** where text belongs: wordmarks, captions, name tags. For a final logo, convert text
   to outline paths (font availability is not guaranteed).
6. **Add CodeAudio** (optional): `python scripts/encode_audio.py --wav in.wav` or `--chime` prints a
   `<metadata>` block with `<cosine>` windows; paste it plus `scripts/decoder.js` (inside
   `<script><![CDATA[ ... ]]></script>`). Sound starts on click (browsers block autoplay). Encoder prints SNR;
   aim for ≥ 25 dB, raise `--topk` if lower.
7. **Verify visually.** `python scripts/preview.py file.svg --times 0.5,1.5,3,6` writes a contact sheet;
   `--gif out.gif --seconds 8` renders a GIF by stepping both CSS and SMIL clocks deterministically.
   Look at the frames, fix, repeat. Check the console error list it prints.
8. **Deliver** the animated master, a static variant (strip classes/animations), and a GIF preview.

## Gotchas

- Scripts and audio only run when the SVG is opened directly or inlined in HTML — not via `<img>` or CSS
  background. Animations (CSS/SMIL) do run in `<img>`.
- `animateMotion rotate="auto"` turns objects along the path; use `rotate="0"` for faces that must stay upright.
- Restart CSS intro animations on click by setting `el.style.animation='none'`, forcing reflow, then `''`.
- Keep the file self-contained: no external fonts/images unless the user asks.
- Epicycle/loop paths (x = R cos t + r cos nt, y = R sin t + r sin nt) give lively orbits; generate them
  with a short script rather than hand-typing points.
