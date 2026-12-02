# Third-Party Notices

Hex's own source is covered by the root `LICENSE`. The following notices cover
vendored assets. Dependencies retain their respective upstream licenses.

## Fluid Speech Pro

Fluid Speech Pro by FluidVoice, based on NVIDIA Parakeet TDT 0.6B v3 and
Moondream Parakeet Ultra. GGUF conversion and quantization by TalkMate.
Creative Commons Attribution 4.0 International (CC BY 4.0). Hex downloads
`fluid-speech-pro-Q8_0.gguf` from
https://huggingface.co/TalkMate/fluid-speech-pro-gguf/tree/d59dc79f7e04715c5b0ba07f01106f71ebea97dc
and does not ship the weights.

Copyright (c) 2026 FluidVoice. Licensed under CC BY 4.0 (see LICENSE).

Attribution for use: "Fluid Speech Pro by FluidVoice. Built on NVIDIA Parakeet TDT 0.6B v3 and Moondream Parakeet Ultra."

License: https://creativecommons.org/licenses/by/4.0/legalcode.en

Notice supplied with the files:

> Fluid Speech Pro by FluidVoice
> (https://huggingface.co/FluidVoice-Labs/fluid-speech-pro), CC BY 4.0.
> Built on NVIDIA Parakeet TDT 0.6B v3 and Moondream Parakeet Ultra, both CC
> BY 4.0. Converted to a transcribe.cpp GGUF (Q8_0) by TalkMate, in the layout
> of Handy's Parakeet Ultra GGUF
> (https://huggingface.co/handy-computer/parakeet-ultra-gguf, CC BY 4.0).

The weights are provided as-is, without warranties, as the licence states.

## Cleanup Tagger

Hex's cleanup tagger is Hex's own model, fine-tuned from Google's
`bert_uncased_L-4_H-512_A-8` (https://github.com/google-research/bert), which
is licensed under the Apache License 2.0. On macOS, Hex downloads
`HexCleanupTagger-1.mlpackage.zip` from
https://github.com/anomalyco/hex/releases/tag/ios-model-cleanup-tagger-1 only
while Labs › Clean up what I say is on; it does not ship the weights. The
model's word list, BERT's uncased vocabulary
(`ios/HEXKeyboard/CleanupTagger/HexCleanupTaggerVocab.txt`), is part of the
macOS app.

License: https://www.apache.org/licenses/LICENSE-2.0

## 3D-Speaker CAM++

3D-Speaker `CAM++` (`speech_campplus_sv_zh_en_16k-common_advanced`) by Alibaba
DAMO Academy / ModelScope (`https://github.com/modelscope/3D-Speaker`), with
ONNX packaging from `k2-fsa/sherpa-onnx`
(`https://github.com/k2-fsa/sherpa-onnx`), both licensed under the Apache
License 2.0. Hex downloads
`3dspeaker_speech_campplus_sv_zh_en_16k-common_advanced.onnx` only while Labs ›
Speaker names is on; it does not ship the weights, and speaker embeddings live
only in memory for a single meeting.

License: https://www.apache.org/licenses/LICENSE-2.0

## Wayland Input Method Protocol

`src/linux/protocols/input-method-unstable-v2.xml` is the upstream
`input-method-unstable-v2` protocol description, copied unchanged from
wayland-protocols-misc 0.3.12. It is MIT licensed; the copyright header is
kept in the file.

Upstream: https://gitlab.freedesktop.org/wayland/wayland-protocols

## Lucide And Feather

The settings sidebar icons in `assets/icons/` (`settings`, `modes`,
`meetings`, `history`, `voice-filter`, `scrawl`, `hud-lab`, `activity`) are
Lucide 1.62.0's `sliders-horizontal`, `layers`, `users`, `history`,
`audio-waveform`, `scan-line`, `flask-conical`, and `activity`, with stroke
attributes moved onto each element and a 1.75 stroke.
The `assets/icons/lucide/*.svg` assets in the Windows development branch are
also from Lucide: https://github.com/lucide-icons/lucide

Upstream license: https://github.com/lucide-icons/lucide/blob/23f9abc4ed0146cffededd3d7f94c1018bfdf693/LICENSE

`search.svg` has a modified handle endpoint and reordered SVG elements. The
complete upstream license below covers both original and derived assets.

ISC License

Copyright (c) 2026 Lucide Icons and Contributors

Permission to use, copy, modify, and/or distribute this software for any
purpose with or without fee is hereby granted, provided that the above
copyright notice and this permission notice appear in all copies.

THE SOFTWARE IS PROVIDED "AS IS" AND THE AUTHOR DISCLAIMS ALL WARRANTIES
WITH REGARD TO THIS SOFTWARE INCLUDING ALL IMPLIED WARRANTIES OF
MERCHANTABILITY AND FITNESS. IN NO EVENT SHALL THE AUTHOR BE LIABLE FOR
ANY SPECIAL, DIRECT, INDIRECT, OR CONSEQUENTIAL DAMAGES OR ANY DAMAGES
WHATSOEVER RESULTING FROM LOSS OF USE, DATA OR PROFITS, WHETHER IN AN
ACTION OF CONTRACT, NEGLIGENCE OR OTHER TORTIOUS ACTION, ARISING OUT OF
OR IN CONNECTION WITH THE USE OR PERFORMANCE OF THIS SOFTWARE.

---

The following Lucide icons are derived from the Feather project:

airplay, alert-circle, alert-octagon, alert-triangle, aperture, arrow-down-circle, arrow-down-left, arrow-down-right, arrow-down, arrow-left-circle, arrow-left, arrow-right-circle, arrow-right, arrow-up-circle, arrow-up-left, arrow-up-right, arrow-up, at-sign, calendar, cast, check, chevron-down, chevron-left, chevron-right, chevron-up, chevrons-down, chevrons-left, chevrons-right, chevrons-up, circle, clipboard, clock, code, columns, command, compass, corner-down-left, corner-down-right, corner-left-down, corner-left-up, corner-right-down, corner-right-up, corner-up-left, corner-up-right, crosshair, database, divide-circle, divide-square, dollar-sign, download, external-link, feather, frown, hash, headphones, help-circle, info, italic, key, layout, life-buoy, link-2, link, loader, lock, log-in, log-out, maximize, meh, minimize, minimize-2, minus-circle, minus-square, minus, monitor, moon, more-horizontal, more-vertical, move, music, navigation-2, navigation, octagon, pause-circle, percent, plus-circle, plus-square, plus, power, radio, rss, search, server, share, shopping-bag, sidebar, smartphone, smile, square, table-2, tablet, target, terminal, trash-2, trash, triangle, tv, type, upload, x-circle, x-octagon, x-square, x, zoom-in, zoom-out

The MIT License (MIT) (for the icons listed above)

Copyright (c) 2013-present Cole Bemis

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
