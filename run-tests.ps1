# jixel-cli test matrix (cjxl-aligned interface). Validates output signatures
# and expected success/failure per case.
$ErrorActionPreference = "Continue"
Set-Location $PSScriptRoot
$onWindows = [System.Environment]::OSVersion.Platform -eq [System.PlatformID]::Win32NT
$exe = if ($onWindows) { ".\target\release\jixel-cli.exe" } else { "./target/release/jixel-cli" }
$nullInput = if ($onWindows) { "NUL" } else { "/dev/null" }
if (-not (Test-Path -LiteralPath $exe -PathType Leaf)) {
    Write-Error "Executable not found: $exe. Run cargo build --release first."
    exit 1
}
$dir = "test-output"
New-Item -ItemType Directory -Force -Path $dir | Out-Null
Remove-Item "$dir/*.jxl" -ErrorAction SilentlyContinue

$pass = 0; $fail = 0

function Run-Case {
    param($Name, [string[]]$Params, [switch]$Fail, [string]$Sig = "any")
    $prevPass = $script:pass; $prevFail = $script:fail
    Write-Host "--- $Name ---" -ForegroundColor Cyan
    & $exe @Params --quiet
    $code = $LASTEXITCODE
    if ($Fail) {
        if ($code -ne 0) { Write-Host "OK  rejected as expected (exit=$code)" -ForegroundColor Green; $script:pass++ }
        else { Write-Host "FAIL accepted invalid input" -ForegroundColor Red; $script:fail++ }
        return
    }
    if ($code -ne 0) { Write-Host "FAIL exit=$code" -ForegroundColor Red; $script:fail++; return }
    $out = $Params[1]
    if (-not (Test-Path $out)) { Write-Host "FAIL no output file" -ForegroundColor Red; $script:fail++; return }
    $b = [System.IO.File]::ReadAllBytes((Resolve-Path $out).Path)
    $actualSig = if ($b[0] -eq 0xFF -and $b[1] -eq 0x0A) { "bare" }
        elseif ($b.Length -ge 12 -and $b[0] -eq 0 -and $b[4] -eq 0x4A -and $b[5] -eq 0x58 -and $b[6] -eq 0x4C -and $b[7] -eq 0x20) { "container" }
        else { "BAD" }
    if ($Sig -ne "any" -and $actualSig -ne $Sig) {
        Write-Host "FAIL expected signature $Sig, got $actualSig" -ForegroundColor Red; $script:fail++; return
    }
    if ($actualSig -eq "BAD") { Write-Host "FAIL bad magic" -ForegroundColor Red; $script:fail++; return }
    Write-Host ("OK  {0} bytes ({1})" -f $b.Length, $actualSig) -ForegroundColor Green
    $script:pass++
}

$img = "test-images/rgb.png"
$rgba = "test-images/rgba.png"
$opq = "test-images/rgba_opaque.png"

# --- lossy modes ---
Run-Case "lossy-default"     @($img, "$dir/lossy-default.jxl")
Run-Case "lossy-d05"         @($img, "$dir/lossy-d05.jxl", "-d", "0.5")
Run-Case "lossy-q85"         @($img, "$dir/lossy-q85.jxl", "-q", "85")
Run-Case "lossy-e2"          @($img, "$dir/lossy-e2.jxl", "-e", "2")
Run-Case "slow-e9"           @($img, "$dir/slow-e9.jxl", "-e", "9")
# effort -> jixel tier boundaries: 1 UltraFast, 8 Medium, 10 ExtraSlow
# (2-3 Fastest and 9 Slow are covered by lossy-e2 / slow-e9 above)
Run-Case "effort-e1"         @($img, "$dir/effort-e1.jxl", "-e", "1")
Run-Case "effort-e8"         @($img, "$dir/effort-e8.jxl", "-e", "8")
Run-Case "effort-e10"        @($img, "$dir/effort-e10.jxl", "-e", "10")
Run-Case "splines-e9"        @($img, "$dir/splines-e9.jxl", "-e", "9", "--splines")
Run-Case "dots-e9"           @($img, "$dir/dots-e9.jxl", "-e", "9", "--dots", "1")
Run-Case "dots-off"          @($img, "$dir/dots-off.jxl", "-e", "9", "--dots", "0")
Run-Case "learned-rate-off"  @($img, "$dir/learned-rate-off.jxl", "-e", "9", "--learned-rate", "0")
Run-Case "arbiter-cvvdp"     @($img, "$dir/arbiter-cvvdp.jxl", "--arbiter", "cvvdp")
Run-Case "arbiter-ss2"       @($img, "$dir/arbiter-ss2.jxl", "--arbiter", "ssimulacra2")
Run-Case "cvvdp-xyb-e9"      @($img, "$dir/cvvdp-xyb-e9.jxl", "-e", "9", "--arbiter", "cvvdp")
Run-Case "ct-ycbcr"          @($img, "$dir/ct-ycbcr.jxl", "--coding-transform", "ycbcr")
Run-Case "ct-rgb"            @($img, "$dir/ct-rgb.jxl", "--coding-transform", "rgb")
Run-Case "ct-xyb"            @($img, "$dir/ct-xyb.jxl", "--coding-transform", "xyb")
Run-Case "pdc-on"            @($img, "$dir/pdc-on.jxl", "--progressive_dc", "1")
Run-Case "pdc-levels"        @($img, "$dir/pdc-levels.jxl", "--progressive_dc", "1", "--progressive_dc_levels", "2")
Run-Case "go-center"         @($img, "$dir/go-center.jxl", "--group_order", "center-first")
Run-Case "go-diag"           @($img, "$dir/go-diag.jxl", "--group_order", "diagonals")
Run-Case "modular-lossy"     @($img, "$dir/modular-lossy.jxl", "-e", "9", "-m", "1")
Run-Case "modular-auto"      @($img, "$dir/modular-auto.jxl", "-e", "9", "-m", "2")
Run-Case "progressive"       @($img, "$dir/progressive.jxl", "-p")
Run-Case "no-patches"        @($img, "$dir/no-patches.jxl", "--patches", "0")
Run-Case "orient-6"          @($img, "$dir/orient-6.jxl", "--orientation", "6")
Run-Case "p3-color"          @($img, "$dir/p3-color.jxl", "--color-space", "display-p3")

# --- lossless modes ---
Run-Case "lossless-q100"     @($img, "$dir/lossless-q100.jxl", "-q", "100")
Run-Case "lossless-d0"       @($img, "$dir/lossless-d0.jxl", "-d", "0")
Run-Case "fast-lossless"     @($img, "$dir/fast-lossless.jxl", "--fast-lossless")
Run-Case "fl-threads"        @($img, "$dir/fl-threads.jxl", "--fast-lossless", "--num_threads", "4")
Run-Case "threads-0"         @($img, "$dir/threads-0.jxl", "-q", "100", "--num_threads", "0")
Run-Case "threads-4"         @($img, "$dir/threads-4.jxl", "-q", "100", "--num_threads", "4")
Run-Case "fd3-lossless"      @($img, "$dir/fd3-lossless.jxl", "-q", "100", "--faster_decoding", "3")
# lossless must stay bit-exact at the newly reachable tiers
Run-Case "lossless-e1"       @($img, "$dir/lossless-e1.jxl", "-q", "100", "-e", "1")
Run-Case "lossless-e8"       @($img, "$dir/lossless-e8.jxl", "-q", "100", "-e", "8")
Run-Case "lossless-e10"      @($img, "$dir/lossless-e10.jxl", "-q", "100", "-e", "10")

# --- alpha / formats ---
Run-Case "rgba-default"      @($rgba, "$dir/rgba-default.jxl")
Run-Case "rgba-lossless"     @($rgba, "$dir/rgba-lossless.jxl", "-q", "100")
Run-Case "rgba-strip1"       @($opq, "$dir/rgba-strip1.jxl", "-q", "100", "--strip_alpha", "1")
Run-Case "rgbaop-lossy"      @($opq, "$dir/rgbaop-lossy.jxl")
Run-Case "gray-lossless"     @("test-images/gray.png", "$dir/gray-lossless.jxl", "-q", "100")
Run-Case "gray-lossy"        @("test-images/gray.png", "$dir/gray-lossy.jxl")
Run-Case "gray16-lossless"   @("test-images/gray16.png", "$dir/gray16-lossless.jxl", "-q", "100")
Run-Case "gray16-lossy"      @("test-images/gray16.png", "$dir/gray16-lossy.jxl")
Run-Case "gray16-fl"         @("test-images/gray16.png", "$dir/gray16-fl.jxl", "--fast-lossless")
Run-Case "graya16-lossless"  @("test-images/graya16.png", "$dir/graya16-lossless.jxl", "-q", "100")
Run-Case "rgb16-lossless"    @("test-images/rgb16.png", "$dir/rgb16-lossless.jxl", "-q", "100")
Run-Case "rgb16-fl"          @("test-images/rgb16.png", "$dir/rgb16-fl.jxl", "--fast-lossless")
Run-Case "rgb16-lossy"       @("test-images/rgb16.png", "$dir/rgb16-lossy.jxl")
Run-Case "rgb16-e2"          @("test-images/rgb16.png", "$dir/rgb16-e2.jxl", "-e", "2")
Run-Case "rgba16-lossless"   @("test-images/rgba16.png", "$dir/rgba16-lossless.jxl", "-q", "100")
Run-Case "rgba16-lossy"      @("test-images/rgba16.png", "$dir/rgba16-lossy.jxl")
Run-Case "rgbf-exr"          @("test-images/rgbf.exr", "$dir/rgbf-exr.jxl")

# --- float lossless (jixel encode_f32_lossless_rgba) ---
Run-Case "rgbf-lossless"     @("test-images/rgbf.exr", "$dir/rgbf-lossless.jxl", "-q", "100")
Run-Case "rgbaf-lossless"    @("test-images/rgbaf.exr", "$dir/rgbaf-lossless.jxl", "-d", "0")
Run-Case "rgbaf-lossy"       @("test-images/rgbaf.exr", "$dir/rgbaf-lossy.jxl")

# --- JXL input (pixel decode via jxl-oxide) ---
Run-Case "jxl-input-lossy"    @("test-images/rgb.jxl", "$dir/jxl-input-lossy.jxl")
Run-Case "jxl-input-lossless" @("test-images/rgb.jxl", "$dir/jxl-input-lossless.jxl", "-q", "100")
Run-Case "jxl-input-fl"       @("test-images/rgb.jxl", "$dir/jxl-input-fl.jxl", "--fast-lossless")

# --- JPEG behavior (cjxl semantics) ---
Run-Case "jpeg-implicit"     @("test-images/rgb.jpg", "$dir/jpeg-implicit.jxl") -Sig "container"
Run-Case "jpeg-pixels"       @("test-images/rgb.jpg", "$dir/jpeg-pixels.jxl", "-j", "0")
Run-Case "jpeg-pixels-lossless" @("test-images/rgb.jpg", "$dir/jpeg-pixels-lossless.jxl", "-j", "0", "-q", "100")
Run-Case "jpeg-no-jbrd"      @("test-images/rgb.jpg", "$dir/jpeg-no-jbrd.jxl", "--allow_jpeg_reconstruction", "0") -Sig "bare"

# --- stdin/stdout pipes (`-`, issue #2) ---
# Use the platform shell for byte-safe redirection (`<`, `>`). `$Cmd` is a
# single command string; `$OutFile` is checked for a valid JXL signature
# ("" = no output file expected).
function Run-PipeCase {
    param($Name, [string]$Cmd, [string]$OutFile, [switch]$Fail, [string]$ExpectedSig = "any")
    Write-Host "--- $Name ---" -ForegroundColor Cyan
    if ($onWindows) { cmd /c $Cmd } else { bash -c $Cmd }
    $code = $LASTEXITCODE
    if ($Fail) {
        if ($code -ne 0) { Write-Host "OK  rejected as expected (exit=$code)" -ForegroundColor Green; $script:pass++ }
        else { Write-Host "FAIL accepted invalid input" -ForegroundColor Red; $script:fail++ }
        return
    }
    if ($code -ne 0) { Write-Host "FAIL exit=$code" -ForegroundColor Red; $script:fail++; return }
    if (-not (Test-Path $OutFile)) { Write-Host "FAIL no output file" -ForegroundColor Red; $script:fail++; return }
    $b = [System.IO.File]::ReadAllBytes((Resolve-Path $OutFile).Path)
    $actualSig = if ($b[0] -eq 0xFF -and $b[1] -eq 0x0A) { "bare" }
        elseif ($b.Length -ge 12 -and $b[0] -eq 0 -and $b[4] -eq 0x4A -and $b[5] -eq 0x58 -and $b[6] -eq 0x4C -and $b[7] -eq 0x20) { "container" }
        else { "BAD" }
    if ($ExpectedSig -ne "any" -and $actualSig -ne $ExpectedSig) {
        Write-Host "FAIL expected signature $ExpectedSig, got $actualSig" -ForegroundColor Red; $script:fail++; return
    }
    if ($actualSig -eq "BAD") { Write-Host "FAIL bad magic" -ForegroundColor Red; $script:fail++; return }
    Write-Host ("OK  {0} bytes ({1})" -f $b.Length, $actualSig) -ForegroundColor Green
    $script:pass++
}

Run-PipeCase "pipe-stdin-file"   "$exe - $dir/pipe-stdin-file.jxl --quiet < $img" "$dir/pipe-stdin-file.jxl"
Run-PipeCase "pipe-file-stdout"  "$exe $img - --quiet > $dir/pipe-file-stdout.jxl" "$dir/pipe-file-stdout.jxl"
Run-PipeCase "pipe-stdin-stdout" "$exe - - --quiet < $img > $dir/pipe-stdin-stdout.jxl" "$dir/pipe-stdin-stdout.jxl"
Run-PipeCase "pipe-jpeg-stdin"   "$exe - $dir/pipe-jpeg-stdin.jxl --quiet < test-images/rgb.jpg" "$dir/pipe-jpeg-stdin.jxl" -ExpectedSig "container"
Run-PipeCase "pipe-jxl-stdin"    "$exe - $dir/pipe-jxl-stdin.jxl --quiet < test-images/rgb.jxl" "$dir/pipe-jxl-stdin.jxl"
# error cases: bare `-` needs an explicit OUTPUT; empty stdin has no image
Run-PipeCase "err-bare-dash"     "$exe - --quiet" "" -Fail
Run-PipeCase "err-empty-stdin"   "$exe - $dir/neg-pipe1.jxl --quiet < $nullInput" "" -Fail
# Rust process tests close pipe readers before feeding stdin to check write errors.
Run-PipeCase "stats-pipe" "$exe - - --stats < $img > $dir/stats.jxl" "$dir/stats.jxl"
Run-PipeCase "json-file" "$exe $img $dir/report.jxl --json > $dir/report.json" "$dir/report.jxl"
Run-PipeCase "err-json-stdout" "$exe - - --json < $nullInput" "" -Fail
Run-Case "new-output" @($img, "$dir/new.jxl", "--no_clobber", "--fast_lossless", "--num-threads", "-1")
Run-Case "err-existing-output" @($img, "$dir/new.jxl", "--no-clobber") -Fail
Set-Content -LiteralPath "$dir/packet.xmp" -Value '<x:xmpmeta xmlns:x="adobe:ns:meta/"/>' -Encoding ascii
Run-Case "fast-xmp" @($rgba, "$dir/fast-xmp.jxl", "--fast-lossless", "--xmp", "$dir/packet.xmp") -Sig "container"
Run-Case "err-fast-map" @($img, "$dir/fast-map.jxl", "--fast-lossless", "--gain_map", $img) -Fail

# --- error cases (must exit non-zero) ---
Run-Case "err-jpeg-dist"     @("test-images/rgb.jpg", "$dir/neg1.jxl", "-d", "1.0") -Fail
Run-Case "err-q-and-d"       @($img, "$dir/neg2.jxl", "-d", "1", "-q", "90") -Fail
Run-Case "err-container1"    @($img, "$dir/neg3.jxl", "--container", "1") -Fail
Run-Case "err-effort11"      @($img, "$dir/neg4.jxl", "-e", "11") -Fail
Run-Case "err-fl-on-jpeg"    @("test-images/rgb.jpg", "$dir/neg5.jxl", "--fast-lossless") -Fail
Run-Case "err-dist-range"    @($img, "$dir/neg6.jxl", "-d", "30") -Fail

# jixel rejects non-finite / negative samples in its f32 lossless path
Run-Case "err-float-negative" @("test-images/rgbf_neg.exr", "$dir/neg7.jxl", "-d", "0") -Fail

# fast-lossless has no such controls: reject instead of silently ignoring
Run-Case "err-fl-distance"   @($img, "$dir/neg8.jxl", "--fast-lossless", "-d", "3") -Fail
Run-Case "err-fl-quality"    @($img, "$dir/neg9.jxl", "--fast-lossless", "-q", "70") -Fail
Run-Case "err-fl-lossless"   @($img, "$dir/neg10.jxl", "--fast-lossless", "--lossless") -Fail
Run-Case "err-fl-progressive" @($img, "$dir/neg11.jxl", "--fast-lossless", "-p") -Fail
Run-Case "err-fl-patches"    @($img, "$dir/neg12.jxl", "--fast-lossless", "--patches", "1") -Fail
Run-Case "err-fl-fasterdec"  @($img, "$dir/neg13.jxl", "--fast-lossless", "--faster_decoding", "3") -Fail
Run-Case "err-fl-intensity"  @($img, "$dir/neg14.jxl", "--fast-lossless", "--intensity_target", "1000") -Fail
Run-Case "err-fl-effort"     @($img, "$dir/neg15.jxl", "--fast-lossless", "-e", "3") -Fail
Run-Case "err-fl-modular"    @($img, "$dir/neg16.jxl", "--fast-lossless", "-m", "1") -Fail
Run-Case "err-fl-splines"    @($img, "$dir/neg18.jxl", "--fast-lossless", "--splines") -Fail
Run-Case "err-fl-dots"       @($img, "$dir/neg19.jxl", "--fast-lossless", "--dots", "1") -Fail

# jixel 0.4.1 lossy-only controls (--arbiter, --coding-transform): reject where
# they cannot take effect instead of silently dropping them
Run-Case "err-arbiter-lossless" @($img, "$dir/neg20.jxl", "--arbiter", "cvvdp", "--lossless") -Fail
Run-Case "err-arbiter-d0"       @($img, "$dir/neg21.jxl", "--arbiter", "cvvdp", "-d", "0") -Fail
Run-Case "err-arbiter-q100"     @($img, "$dir/neg22.jxl", "--arbiter", "cvvdp", "-q", "100") -Fail
Run-Case "err-arbiter-fl"       @($img, "$dir/neg23.jxl", "--arbiter", "cvvdp", "--fast-lossless") -Fail
Run-Case "err-arbiter-jpeg"     @("test-images/rgb.jpg", "$dir/neg24.jxl", "--arbiter", "cvvdp") -Fail
Run-Case "err-ct-lossless"      @($img, "$dir/neg25.jxl", "--coding-transform", "rgb", "--lossless") -Fail
Run-Case "err-ct-fl"            @($img, "$dir/neg26.jxl", "--coding-transform", "rgb", "--fast-lossless") -Fail
Run-Case "err-ct-jpeg"          @("test-images/rgb.jpg", "$dir/neg27.jxl", "--coding-transform", "rgb") -Fail
Run-Case "err-arbiter-value"    @($img, "$dir/neg28.jxl", "--arbiter", "butteraugli") -Fail
Run-Case "err-ct-value"         @($img, "$dir/neg29.jxl", "--coding-transform", "lab") -Fail

# jixel 0.4.2 lossy-only controls (--progressive_dc, --progressive_dc_levels,
# --group_order): reject where they cannot take effect instead of silently dropping
Run-Case "err-pdc-lossless"   @($img, "$dir/neg30.jxl", "--progressive_dc", "1", "-d", "0") -Fail
Run-Case "err-pdc-fl"         @($img, "$dir/neg31.jxl", "--progressive_dc", "1", "--fast-lossless") -Fail
Run-Case "err-pdc-jpeg"       @("test-images/rgb.jpg", "$dir/neg32.jxl", "--progressive_dc", "1") -Fail
Run-Case "err-pdc-levels-noflag" @($img, "$dir/neg33.jxl", "--progressive_dc_levels", "2") -Fail
Run-Case "err-go-lossless"    @($img, "$dir/neg34.jxl", "--group_order", "diagonals", "--lossless") -Fail
Run-Case "err-go-fl"          @($img, "$dir/neg35.jxl", "--group_order", "center-first", "--fast-lossless") -Fail
Run-Case "err-go-value"       @($img, "$dir/neg36.jxl", "--group_order", "spiral") -Fail

Write-Host ""
Write-Host "Summary: $pass passed, $fail failed" -ForegroundColor $(if ($fail) { "Red" } else { "Green" })
if ($fail) { exit 1 }

