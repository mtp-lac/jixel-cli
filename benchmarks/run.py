"""Windows benchmark. See README.md for setup and methodology."""
import argparse
import csv
import hashlib
import os
from pathlib import Path
import statistics
import subprocess
import tempfile
import time

import numpy as np
from PIL import Image
import psutil

ROOT = Path(__file__).resolve().parents[1]
# input, expected native format, verification, arguments
SMOKE = {
    'tiny': ('tiny.png', 'Rgb8', 'exact', '--fast-lossless'),
    'jpeg': ('rgb.jpg', 'Rgb8', 'jpeg', ''),
    'float': ('rgbaf.exr', 'Rgba32F', 'exact', '-d 0'),
    'gray-alpha': ('graya16.png', 'La16', 'exact', '--fast-lossless'),
    'texture': ('texture.png', 'Rgb8', 'exact', '-d 0 -e 1'),
}
CASES = {**SMOKE,
    'opaque': ('opaque.png', 'Rgba8', 'rgb', '--fast-lossless --strip_alpha 2'),
    'forced': ('partial.png', 'Rgba8', 'rgb', '--fast-lossless --strip_alpha 1'),
    'retain': ('partial.png', 'Rgba8', 'exact', '--fast-lossless --strip_alpha 2'),
    'standard': ('opaque.png', 'Rgba8', 'rgb', '-d 0 -e 1 --strip_alpha 1'),
    'gain': ('rgb.png', 'Rgb8', 'exact', '-d 0 -e 1 --gain-map map.png --gain-map-lossless'),
    '4k': ('4k.png', 'Rgb8', 'lossy', '-d 1 -e 1'),
    '8k': ('8k.png', 'Rgb8', 'exact', '--fast-lossless'),
}


def digest(path):
    with path.open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def generate(path, seed):
    name = path.stem
    if name in ('rgb', 'rgbaf', 'graya16'):
        path.write_bytes((ROOT / 'test-images' / path.name).read_bytes())
        return
    width, height = {'tiny': (8, 8), 'texture': (1920, 1080),
                     '4k': (3840, 2160), '8k': (7680, 4320)}.get(name, (4000, 3000))
    y, x = np.ogrid[:height, :width]
    pixels = np.empty((height, width, 3), dtype=np.uint8)
    pixels[:, :, 0] = x + seed
    pixels[:, :, 1] = y
    pixels[:, :, 2] = x + y
    if name == 'texture':
        pixels += np.random.default_rng(seed).integers(16, size=pixels.shape, dtype=np.uint8)
    image = Image.fromarray(pixels)
    if name in ('opaque', 'partial'):
        image.putalpha(255)
        if name == 'partial':
            image.putpixel((width - 1, height - 1), (*image.getpixel((width - 1, height - 1))[:3], 128))
    image.save(path, compress_level=0)


def measure(command, cwd, output):
    if os.path.lexists(output):
        raise FileExistsError(output)
    peak = 0
    with tempfile.TemporaryFile() as errors:
        start = time.perf_counter()
        proc = psutil.Popen(command, cwd=cwd, stderr=errors)
        while proc.poll() is None:
            try:
                peak = max(peak, proc.memory_info().peak_wset)
            except psutil.NoSuchProcess:
                break
            time.sleep(.001)
        code = proc.wait()
        ms = (time.perf_counter() - start) * 1000
        errors.seek(0)
        error = errors.read().decode(errors='replace').strip()
    size = output.stat().st_size if output.is_file() else 0
    return dict(exit_code=code, wall_ms=round(ms, 3), peak_bytes=peak, output_bytes=size,
                output_sha256=digest(output) if size else '', stderr=error)


def summarize(rows):
    for name, label in dict.fromkeys((r['case'], r['binary']) for r in rows):
        samples = [r for r in rows if (r['case'], r['binary']) == (name, label)]
        print(f'{name:12} {label:10}', end='')
        for field, unit, scale in [('wall_ms', 'ms', 1), ('peak_bytes', 'MiB', 2**20)]:
            values = [r[field] / scale for r in samples]
            print(f'  {statistics.median(values):.2f} {unit} [{min(values):.2f}, {max(values):.2f}]', end='')
        print()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--baseline', type=Path, required=True)
    parser.add_argument('--candidate', type=Path)
    parser.add_argument('--checker', type=Path, default=ROOT / 'target/release/examples/bench_check.exe')
    parser.add_argument('--out', type=Path, required=True)
    parser.add_argument('--cases', nargs='+', default=['smoke'], choices=['smoke', 'large', *CASES])
    parser.add_argument('--seed', type=int, default=42)
    parser.add_argument('--threads', type=int, default=4)
    parser.add_argument('--repetitions', type=int, default=5)
    args = parser.parse_args()
    if os.name != 'nt' or args.seed < 0 or args.threads < 1 or args.repetitions < 1:
        parser.error('requires Windows, nonnegative seed, positive threads and repetitions')
    cases = dict.fromkeys(name for group in args.cases for name in
                          (SMOKE if group == 'smoke' else CASES if group == 'large' else [group]))
    bins = {'baseline': args.baseline.resolve(strict=True)}
    if args.candidate:
        bins['candidate'] = args.candidate.resolve(strict=True)
    hashes = {key: digest(path) for key, path in bins.items()}
    folder = args.out.resolve()
    folder.mkdir(parents=True, exist_ok=False)
    sources = {CASES[name][0]: CASES[name][1] for name in cases}
    if 'gain' in cases:
        sources['map.png'] = 'Rgb8'
    inputs = {}
    for file, expected in sources.items():
        path = folder / file
        generate(path, args.seed)
        width, height, color = subprocess.check_output([args.checker, path], text=True).split()
        if color != expected:
            raise ValueError(f'{file}: expected {expected}, got {color}')
        inputs[file] = dict(width=width, height=height, color=color, input_sha256=digest(path),
                            input_bytes=path.stat().st_size)

    timed, verified = [], {}
    with (folder / 'raw.csv').open('x', newline='', encoding='utf-8') as log:
        writer = None
        for iteration in range(-1, args.repetitions + 1):
            phase = 'cold' if iteration < 0 else 'warmup' if not iteration else 'timed'
            for name in cases:
                file, _, check, flags = CASES[name]
                options = [*flags.split(), '--num_threads', str(args.threads), '--quiet']
                for label in (reversed(bins) if iteration > 0 and iteration % 2 == 0 else bins):
                    output = folder / f'{name}-{label}-{iteration}.jxl'
                    metrics = measure([bins[label], file, output.name, *options], folder, output)
                    gain_map = inputs['map.png'] if name == 'gain' else {}
                    row = dict(case=name, phase=phase, iteration=iteration, binary=label,
                               exe_sha256=hashes[label], seed=args.seed, input=file, **inputs[file],
                               map_sha256=gain_map.get('input_sha256'), map_bytes=gain_map.get('input_bytes'),
                               map_width=gain_map.get('width'), map_height=gain_map.get('height'),
                               map_color=gain_map.get('color'),
                               options=' '.join(options), **metrics)
                    if writer is None:
                        writer = csv.DictWriter(log, fieldnames=row)
                        writer.writeheader()
                    writer.writerow(row)
                    log.flush()
                    if row['exit_code'] or not row['peak_bytes'] or not row['output_bytes']:
                        raise RuntimeError(row)
                    key = (name, row['output_sha256'])
                    if key not in verified:
                        subprocess.run([args.checker, folder / file, output, check], check=True)
                        verified[key] = output
                    else:
                        output.unlink()  # keep one copy per distinct verified stream
                    if phase == 'timed':
                        timed.append(row)
    summarize(timed)
    for name in cases:
        if sum(case == name for case, _ in verified) != 1:
            raise RuntimeError(f'{name}: different output hashes, inspect raw.csv')


if __name__ == '__main__':
    main()
