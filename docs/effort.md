# Effort / speed tiers

cjxl's `--effort` uses a 1–10 scale. jixel 0.6.0 has **six** speed/density tiers,
each a strict superset of the tools of every faster one. `--effort` resolves
onto all six:

| Effort | jixel `Speed` | Character |
|--------|---------------|-----------|
| 1 | `UltraFast` | no transform search at all; plain 8×8 DCT, cheapest entropy coding |
| 2–3 | `Fastest` | 16×16 merges on quiet blocks, prefix-clustered contexts, DC predictor choice |
| 4–7 | `Fast` | square transforms, quantizer refinement, learned DC tree (jixel's default; effort 7 is the CLI default) |
| 8 | `Medium` | full transform and color search of `Slow` without its costliest refinements |
| 9 | `Slow` | every standard coding tool (`--splines`, `--dots`, `--learned-rate`, `--arbiter` engage here) |
| 10 | `ExtraSlow` | all `Slow` tools plus exhaustive final ANS entropy search and wider quantization search |

Higher effort never selects a faster tier. File size can rise or fall as the
encoder changes its search. Effort 7 remains the default.

## Effort by encode mode

These are output sizes in bytes for the repository fixtures with jixel 0.6.0
on Windows x86-64. Each row uses `-e` with the indicated effort. The two
lossless PNG columns add `-d 0`. The JPEG column uses the default transcode
with reconstruction enabled.

| Effort | Lossy `rgb.png` | Lossless `rgb.png` | Lossless `rgb16.png` | Transcode `rgb.jpg` |
|---|---:|---:|---:|---:|
| 1 | 726 | 2,527 | 848 | 1,130 |
| 2–3 | 458 | 214 | 355 | 1,122 |
| 4–7 | 380 | 266 | 732 | 1,049 |
| 8 | 385 | 92 | 146 | 1,049 |
| 9 | 362 | 92 | 150 | 949 |
| 10 | 377 | 92 | 150 | 938 |

### Pixel encoding

The lossy encoder searches for coding choices at the requested distance.
For example, `-e 10` produced a larger file than `-e 9` on `rgb.png`.
Lossless effort changes the Modular search while preserving decoded pixels.
Different tiers can converge on the same output.

### JPEG lossless transcode (default for JPEG input, `--lossless_jpeg=1`)

The same effort mapping controls JPEG entropy coding. Efforts 9 and 10 try
additional context models. Effort preserves the JPEG coefficients and does
not change whether reconstruction data is requested.

Use `-j 0` to encode decoded JPEG pixels without original JPEG reconstruction.
This defaults to lossless pixel encoding. For lossy tuning, also set a positive
distance or a quality below 100, as in `-j 0 -d 1 -e 9 --arbiter cvvdp`.

### `--fast-lossless`

This encoder rejects `-e`. Use `--num_threads` to limit its workers.

## Features: auto-enabled at high effort vs. respected only via arguments

Raising `--effort` does **not** silently switch on any user-facing feature. The
Slow+ tier (effort 9–10) changes *when already-configured tools run*, not whether
they run. Concretely:

| Feature | Default | Effort gating |
|---|---|---|
| `--patches` | on (unless `--progressive`) | jixel's library auto-enables patches at `Slow`+ inside `with_speed`. jixel-cli always re-sets patches after `with_speed` (cjxl rule: on unless `--progressive`, or the explicit `--patches=0/1`), so through this CLI patch behaviour is uniform across efforts; `--patches=0` is honoured at any effort. |
| `--splines` | off | Requires the flag *and* effort 9–10 *and* the default decoding speed. `--splines` alone at `-e 7` warns and has no effect. |
| `--dots=1` | off | Same gating as splines (effort 9–10, default decoding speed). |
| `--learned-rate` | on | Always accepted; it only changes output at effort 9–10 (it prices transform candidates against the image's own statistics). `--learned-rate=0` disables it at any effort. |
| `--arbiter` | `ssimulacra2` | Always selects the metric, but the choice only changes output at effort 9–10: below that the faster tiers never run the decisions that consult the metric (verified: CVVDP vs SSIMULACRA2 are byte-identical at effort 1–8, different at 9). |
| `-m 2` (`auto`) | n/a | The both-arms heuristic only runs at effort 9–10; below, Auto falls back to VarDCT. `-m 1` (Force) runs at any effort. |
| Lossy-only parametric knobs (`--progressive_dc`, `--group_order`, `--coding-transform`) | — | Not effort-gated: they are honoured at any effort (still lossy-only). |

Features that are implied by effort alone are **internal** search tools, not CLI
switches, e.g. `full_threads` (full thread budget on small images, `Fast`+ —
parallelisation only, never output bytes), `quant_refine`, `rectangles`,
`aq_closed_loop` / `dct128_loop` / `layout_loop` (`ExtraSlow`), and the modular
search tools used for lossless images.
