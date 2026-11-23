#!/usr/bin/env python3
"""Generates the placeholder sounds in `assets/audio/` (task 20, audio).

    python3 tools/audio/make_placeholder_sounds.py

Why generate instead of downloading packs: the files are tiny, need no license tracking (they
are ours, CC0), and every one can be rebuilt or tweaked from this one script. Real recordings
and music replace them later without code changes: only the paths in `src/content/sounds.rs`
change (Bevy plays `.ogg` itself; the `audio` module loads these `.wav` files).

Only the Python standard library is used. The random generator has a fixed seed, so running the
script twice writes the same files.

Formats (mono, 16-bit PCM WAV):
- effects and UI sounds: 22050 Hz (short, so size doesn't matter),
- music and ambience loops: 11025 Hz (muffled but small; they loop seamlessly).

Every sound is a small "recipe" built from a few helpers: noise, oscillators, one-pole filters,
envelopes and a plucked string (Karplus-Strong). The recipes are named after the sound IDs in
`src/content/sounds.rs`.
"""

import math
import os
import random
import struct
import wave

FX_RATE = 22050
LOOP_RATE = 11025
ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "assets", "audio")

rng = random.Random(20)
TAU = 2.0 * math.pi


# ------------------------------------------------------------------ helpers


def silence(seconds, rate=FX_RATE):
    return [0.0] * int(seconds * rate)


def noise(n):
    return [rng.uniform(-1.0, 1.0) for _ in range(n)]


def lowpass(x, cutoff, rate=FX_RATE, state=0.0):
    """One-pole low-pass. `cutoff` may be a number or a function of the sample index."""
    out = []
    y = state
    for i, v in enumerate(x):
        c = cutoff(i) if callable(cutoff) else cutoff
        a = 1.0 - math.exp(-TAU * max(c, 1.0) / rate)
        y += a * (v - y)
        out.append(y)
    return out


def highpass(x, cutoff, rate=FX_RATE):
    low = lowpass(x, cutoff, rate)
    return [v - l for v, l in zip(x, low)]


def bandpass(x, low_cut, high_cut, rate=FX_RATE):
    return highpass(lowpass(x, high_cut, rate), low_cut, rate)


def circular(filter_fn, x, *args):
    """Runs a filter over a looping buffer twice and keeps the second pass, so the filter's
    state at the end matches the start: the loop has no click where it wraps."""
    doubled = filter_fn(x + x, *args)
    return doubled[len(x):]


def osc(freq, seconds, rate=FX_RATE, shape="sine", phase=0.0):
    """An oscillator. `freq` may be a number or a function of time in seconds (sweeps)."""
    n = int(seconds * rate)
    out = []
    p = phase
    for i in range(n):
        t = i / rate
        f = freq(t) if callable(freq) else freq
        p = (p + f / rate) % 1.0
        if shape == "sine":
            v = math.sin(TAU * p)
        elif shape == "tri":
            v = 4.0 * abs(p - 0.5) - 1.0
        elif shape == "saw":
            v = 2.0 * p - 1.0
        else:  # square
            v = 1.0 if p < 0.5 else -1.0
        out.append(v)
    return out


def env_decay(n, seconds, rate=FX_RATE, attack=0.002):
    """Fast attack, exponential decay (`seconds` = time to fall to ~1/e)."""
    out = []
    for i in range(n):
        t = i / rate
        a = min(1.0, t / attack) if attack > 0 else 1.0
        out.append(a * math.exp(-t / seconds))
    return out


def env_adsr(n, attack, release, rate=FX_RATE):
    """Linear attack, hold, linear release over the last `release` seconds."""
    out = []
    total = n / rate
    for i in range(n):
        t = i / rate
        a = min(1.0, t / attack) if attack > 0 else 1.0
        r = min(1.0, (total - t) / release) if release > 0 else 1.0
        out.append(max(0.0, a * r))
    return out


def mul(x, y):
    return [a * b for a, b in zip(x, y)]


def gain(x, g):
    return [v * g for v in x]


def mix_into(buffer, x, start=0, g=1.0, wrap=False):
    """Adds `x` into `buffer` from sample `start`. With `wrap`, what runs past the end continues
    at the beginning (used for loops)."""
    n = len(buffer)
    for i, v in enumerate(x):
        j = start + i
        if wrap:
            j %= n
        elif j >= n:
            break
        buffer[j] += v * g


def normalize(x, peak=0.9):
    top = max((abs(v) for v in x), default=0.0)
    if top < 1e-9:
        return x
    return [v * peak / top for v in x]


def fade_out_tail(x, seconds=0.01, rate=FX_RATE):
    """Tiny fade at the end of one-shots so they never end on a click."""
    n = min(len(x), int(seconds * rate))
    for i in range(n):
        x[len(x) - n + i] *= 1.0 - i / n
    return x


def pluck(freq, seconds, rate, brightness=0.5, decay=0.996):
    """Karplus-Strong plucked string: a burst of noise in a delay line that keeps averaging
    itself, which sounds like a string or a harp."""
    period = max(2, int(rate / freq))
    line = [rng.uniform(-1, 1) for _ in range(period)]
    line = lowpass(line, 800 + 6000 * brightness, rate)
    out = []
    idx = 0
    for _ in range(int(seconds * rate)):
        v = line[idx]
        nxt = line[(idx + 1) % period]
        line[idx] = decay * 0.5 * (v + nxt)
        out.append(v)
        idx = (idx + 1) % period
    return out


def bell(freq, seconds, rate=FX_RATE, decay=0.4):
    """A bell: a few inharmonic sine partials, the higher ones dying faster."""
    n = int(seconds * rate)
    out = [0.0] * n
    for ratio, amp, d in ((1.0, 1.0, 1.0), (2.76, 0.5, 0.6), (5.4, 0.25, 0.35), (8.9, 0.12, 0.2)):
        tone = mul(osc(freq * ratio, seconds, rate), env_decay(n, decay * d, rate))
        mix_into(out, tone, g=amp)
    return out


def note(semitones_from_a4):
    return 440.0 * 2.0 ** (semitones_from_a4 / 12.0)


def write_wav(rel_path, samples, rate):
    path = os.path.join(ROOT, rel_path)
    os.makedirs(os.path.dirname(path), exist_ok=True)
    frames = bytearray()
    for v in samples:
        frames += struct.pack("<h", int(max(-1.0, min(1.0, v)) * 32767))
    with wave.open(path, "wb") as f:
        f.setnchannels(1)
        f.setsampwidth(2)
        f.setframerate(rate)
        f.writeframes(bytes(frames))
    return path


def fx(name, samples, peak=0.9):
    write_wav(f"sfx/{name}.wav", fade_out_tail(normalize(samples, peak)), FX_RATE)


def ui(name, samples, peak=0.9):
    write_wav(f"ui/{name}.wav", fade_out_tail(normalize(samples, peak)), FX_RATE)


# ------------------------------------------------------------------ footsteps


def footstep_ground():
    n = int(0.12 * FX_RATE)
    thump = mul(osc(lambda t: 90 - 200 * t, 0.12), env_decay(n, 0.03))
    scuff = mul(lowpass(noise(n), 700 + rng.uniform(-150, 150)), env_decay(n, 0.025))
    return [a * 0.8 + b * 1.4 for a, b in zip(thump, scuff)]


def footstep_grass():
    n = int(0.16 * FX_RATE)
    rustle = mul(highpass(noise(n), 2500), env_adsr(n, 0.02, 0.12))
    out = gain(rustle, 0.5)
    for _ in range(rng.randint(6, 10)):  # little twig crackles
        click = mul(highpass(noise(60), 3000), env_decay(60, 0.001))
        mix_into(out, click, rng.randint(0, n - 60), 0.8)
    mix_into(out, mul(lowpass(noise(n), 300), env_decay(n, 0.02)), g=1.5)
    return out


def footstep_snow():
    n = int(0.2 * FX_RATE)
    out = [0.0] * n
    for _ in range(rng.randint(25, 40)):  # crunch = many tiny grains
        grain = mul(bandpass(noise(120), 800, 3500), env_decay(120, 0.002))
        mix_into(out, grain, int(rng.betavariate(1.5, 3) * (n - 120)), rng.uniform(0.3, 1.0))
    return out


def footstep_wood():
    n = int(0.14 * FX_RATE)
    pitch = rng.uniform(0.9, 1.1)
    knock = [0.0] * n
    for f, a, d in ((170, 1.0, 0.05), (410, 0.6, 0.03), (980, 0.3, 0.012)):
        mix_into(knock, mul(osc(f * pitch, 0.14), env_decay(n, d)), g=a)
    mix_into(knock, mul(noise(200), env_decay(200, 0.002)), g=0.6)
    return knock


def footstep_splash():
    n = int(0.3 * FX_RATE)
    splash = mul(bandpass(noise(n), 900, 5000), env_decay(n, 0.07, attack=0.01))
    for _ in range(3):  # bubbles
        start = rng.randint(0, n // 2)
        f0 = rng.uniform(500, 900)
        bub = mul(osc(lambda t, f0=f0: f0 + 3000 * t, 0.05), env_decay(int(0.05 * FX_RATE), 0.015))
        mix_into(splash, bub, start, 0.5)
    return splash


# ------------------------------------------------------------------ combat


def swing():
    n = int(0.28 * FX_RATE)
    center = rng.uniform(0.4, 0.6)
    cutoff = lambda i: 300 + 3500 * math.sin(math.pi * min(1.0, i / (n * center * 1.6))) ** 2
    whoosh = lowpass(highpass(noise(n), 250), cutoff)
    shape = [math.sin(math.pi * i / n) ** 2 for i in range(n)]
    return mul(whoosh, shape)


def staff_attack():
    n = int(0.25 * FX_RATE)
    rise = mul(osc(lambda t: 300 + 2400 * t, 0.25, shape="tri"), env_adsr(n, 0.01, 0.15))
    shimmer = mul(osc(lambda t: 1200 + 3000 * t, 0.25), env_decay(n, 0.08))
    return [a + 0.4 * b for a, b in zip(rise, shimmer)]


def hit_melee():
    n = int(0.22 * FX_RATE)
    out = mul(osc(lambda t: 110 - 250 * t, 0.22), env_decay(n, 0.04))
    mix_into(out, mul(lowpass(noise(n), 2500), env_decay(n, 0.012)), g=1.2)
    ring = rng.uniform(800, 1000)
    for ratio, a in ((1.0, 0.25), (1.53, 0.15), (2.31, 0.1)):
        mix_into(out, mul(osc(ring * ratio, 0.22), env_decay(n, 0.05)), g=a)
    return out


def hit_spell():
    n = int(0.2 * FX_RATE)
    zap = mul(osc(lambda t: 1400 * math.exp(-t * 12) + 150, 0.2, shape="square"), env_decay(n, 0.05))
    zap = lowpass(zap, 3000)
    mix_into(zap, mul(highpass(noise(n), 1500), env_decay(n, 0.02)), g=0.5)
    return zap


def damage_tick():
    n = int(0.08 * FX_RATE)
    return mul(bandpass(noise(n), 1500, 6000), env_decay(n, 0.02))


def player_hurt():
    n = int(0.22 * FX_RATE)
    voice = osc(lambda t: 150 - 90 * t, 0.22, shape="saw")
    voice = lowpass(lowpass(voice, 900), 1200)
    return mul(voice, env_adsr(n, 0.015, 0.12))


def monster_attack():
    n = int(0.4 * FX_RATE)
    growl = osc(lambda t: 75 + 20 * math.sin(TAU * 7 * t), 0.4, shape="saw")
    tremolo = [0.6 + 0.4 * math.sin(TAU * 23 * i / FX_RATE) for i in range(n)]
    growl = lowpass(mul(growl, tremolo), 700)
    mix_into(growl, lowpass(noise(n), 500), g=0.3)
    return mul(growl, env_adsr(n, 0.05, 0.15))


def monster_hurt():
    n = int(0.2 * FX_RATE)
    squeal = lowpass(osc(lambda t: 340 - 400 * t, 0.2, shape="saw"), 1500)
    return mul(squeal, env_adsr(n, 0.01, 0.12))


def monster_death():
    n = int(0.7 * FX_RATE)
    groan = lowpass(osc(lambda t: 130 * math.exp(-t * 1.8), 0.7, shape="saw"), 800)
    mix_into(groan, lowpass(noise(n), 400), g=0.4)
    return mul(groan, env_adsr(n, 0.03, 0.4))


def player_death():
    seconds = 1.6
    out = silence(seconds)
    for k, semis in enumerate((3, 0, -4, -9)):  # a falling minor line
        tone = bell(note(semis - 12), seconds - k * 0.3, decay=0.6)
        mix_into(out, tone, int(k * 0.3 * FX_RATE), 0.7)
    return out


def spell_cast():
    seconds = 0.5
    out = silence(seconds)
    for k, semis in enumerate((0, 4, 7, 12, 16)):
        tone = mul(osc(note(semis + 12), seconds - k * 0.05), env_decay(int((seconds - k * 0.05) * FX_RATE), 0.12))
        mix_into(out, tone, int(k * 0.05 * FX_RATE), 0.4)
    n = len(out)
    mix_into(out, mul(highpass(noise(n), 4000), env_adsr(n, 0.05, 0.3)), g=0.2)
    return out


# ------------------------------------------------------------------ items


def bubble(f0, seconds=0.06):
    n = int(seconds * FX_RATE)
    return mul(osc(lambda t: f0 * (1 + 8 * t), seconds), env_decay(n, seconds / 3))


def potion_drink():
    out = silence(0.45)
    for k in range(3):
        mix_into(out, bubble(rng.uniform(250, 380), 0.09), int((0.05 + k * 0.13) * FX_RATE))
    return lowpass(out, 2500)


def potion_throw():
    n = int(0.2 * FX_RATE)
    whoosh = lowpass(highpass(noise(n), 400), lambda i: 600 + 3000 * i / n)
    return mul(whoosh, [math.sin(math.pi * i / n) for i in range(n)])


def potion_shatter():
    n = int(0.5 * FX_RATE)
    out = mul(highpass(noise(n), 2000), env_decay(n, 0.03))
    for _ in range(14):  # glass shards: short high pings
        f = rng.uniform(2500, 7000)
        start = int(rng.uniform(0.0, 0.15) * FX_RATE)
        ping = mul(osc(f, 0.3), env_decay(int(0.3 * FX_RATE), rng.uniform(0.02, 0.08)))
        mix_into(out, ping, start, rng.uniform(0.1, 0.3))
    mix_into(out, potion_drink()[: n // 2], int(0.05 * FX_RATE), 0.3)  # the liquid
    return out


def food_eat():
    out = silence(0.4)
    for k in range(3):
        n = int(0.07 * FX_RATE)
        crunch = mul(bandpass(noise(n), 700, 2600), env_decay(n, 0.02))
        mix_into(out, crunch, int((0.02 + k * 0.12 + rng.uniform(0, 0.02)) * FX_RATE))
    return out


def tool_use():
    seconds = 0.6
    n = int(seconds * FX_RATE)
    out = mul(osc(lambda t: 1300 + 40 * math.sin(TAU * 6 * t), seconds), env_adsr(n, 0.08, 0.4))
    mix_into(out, mul(osc(lambda t: 1950 + 60 * math.sin(TAU * 6 * t), seconds), env_adsr(n, 0.12, 0.4)), g=0.5)
    mix_into(out, mul(highpass(noise(n), 5000), env_adsr(n, 0.1, 0.4)), g=0.15)
    return out


def pickup():
    out = silence(0.16)
    a = mul(osc(note(7 + 12), 0.06, shape="tri"), env_decay(int(0.06 * FX_RATE), 0.03))
    b = mul(osc(note(14 + 12), 0.1, shape="tri"), env_decay(int(0.1 * FX_RATE), 0.04))
    mix_into(out, a)
    mix_into(out, b, int(0.05 * FX_RATE))
    return out


def coins():
    out = silence(0.35)
    for k in range(3):
        f = rng.uniform(2200, 3200)
        n = int(0.2 * FX_RATE)
        ping = [0.0] * n
        for ratio, a in ((1.0, 1.0), (1.41, 0.5), (2.2, 0.3)):
            mix_into(ping, mul(osc(f * ratio, 0.2), env_decay(n, 0.04)), g=a)
        mix_into(out, ping, int((k * 0.06 + rng.uniform(0, 0.02)) * FX_RATE), 0.6)
    return out


def chest_open():
    seconds = 0.55
    n = int(seconds * FX_RATE)
    creak = osc(lambda t: 95 + 30 * t + 8 * math.sin(TAU * 31 * t), seconds, shape="saw")
    creak = mul(bandpass(creak, 300, 2000), env_adsr(n, 0.05, 0.2))
    thunk = mul(osc(lambda t: 120 - 100 * t, 0.15), env_decay(int(0.15 * FX_RATE), 0.04))
    mix_into(creak, thunk, int(0.38 * FX_RATE), 1.5)
    return creak


# ------------------------------------------------------------------ notifications and stings


def arpeggio(semis_list, step, seconds, decay=0.25, shape="tri", octave=12):
    out = silence(seconds)
    for k, semis in enumerate(semis_list):
        length = seconds - k * step
        tone = mul(osc(note(semis + octave), length, shape=shape), env_decay(int(length * FX_RATE), decay))
        mix_into(out, tone, int(k * step * FX_RATE), 0.5)
    return out


def level_up():
    out = arpeggio((3, 7, 10, 15), 0.09, 1.0)  # C major-ish over A4 = 0
    n = len(out)
    sparkle = [0.0] * n
    for _ in range(10):
        f = rng.uniform(3000, 6000)
        mix_into(sparkle, mul(osc(f, 0.15), env_decay(int(0.15 * FX_RATE), 0.03)), int(rng.uniform(0.25, 0.8) * FX_RATE), 0.15)
    return [a + b for a, b in zip(out, sparkle)]


def potion_identified():
    out = silence(0.8)
    mix_into(out, bell(note(10), 0.8))
    mix_into(out, bell(note(15), 0.6), int(0.15 * FX_RATE))
    return out


def ability_learned():
    out = silence(1.1)
    for k, semis in enumerate((3, 10, 15, 22)):
        mix_into(out, bell(note(semis), 1.1 - k * 0.12, decay=0.35), int(k * 0.12 * FX_RATE), 0.6)
    return out


def sting_victory():
    seconds = 2.4
    out = silence(seconds)
    for start, chord in ((0.0, (3, 7, 10)), (0.3, (5, 8, 12)), (0.6, (3, 7, 10, 15))):
        length = seconds - start
        for semis in chord:
            n = int(length * FX_RATE)
            tone = lowpass(osc(note(semis), length, shape="saw"), 2000)
            mix_into(out, mul(tone, env_decay(n, 0.5 if start > 0.5 else 0.12, attack=0.01)), int(start * FX_RATE), 0.3)
    return out


def sting_defeat():
    seconds = 2.8
    out = silence(seconds)
    for start, chord in ((0.0, (0, 3, 7)), (0.6, (-2, 2, 5)), (1.2, (-5, -2, 3))):
        length = seconds - start
        for semis in chord:
            n = int(length * FX_RATE)
            tone = lowpass(osc(note(semis - 12), length, shape="saw"), 900)
            mix_into(out, mul(tone, env_decay(n, 0.9 if start > 1.0 else 0.4, attack=0.05)), int(start * FX_RATE), 0.3)
    return out


# ------------------------------------------------------------------ UI


def ui_click():
    n = int(0.04 * FX_RATE)
    out = mul(osc(2200, 0.04, shape="tri"), env_decay(n, 0.008))
    mix_into(out, mul(noise(40), env_decay(40, 0.0008)), g=0.5)
    return out


def ui_hover():
    n = int(0.03 * FX_RATE)
    return mul(osc(3200, 0.03), env_decay(n, 0.006))


def ui_swish(rising):
    n = int(0.18 * FX_RATE)
    sweep = (lambda i: 500 + 4000 * i / n) if rising else (lambda i: 4500 - 4000 * i / n)
    swish = lowpass(highpass(noise(n), 300), sweep)
    swish = mul(swish, [math.sin(math.pi * i / n) for i in range(n)])
    tone_freq = (lambda t: 500 + 600 * t / 0.18) if rising else (lambda t: 1100 - 600 * t / 0.18)
    mix_into(swish, mul(osc(tone_freq, 0.18), env_adsr(n, 0.02, 0.1)), g=0.25)
    return swish


def ui_error():
    out = silence(0.28)
    for k in range(2):
        n = int(0.09 * FX_RATE)
        buzz = lowpass(osc(140, 0.09, shape="square"), 1200)
        mix_into(out, mul(buzz, env_adsr(n, 0.005, 0.03)), int(k * 0.13 * FX_RATE))
    return out


def ui_notification():
    out = silence(0.45)
    mix_into(out, bell(note(15), 0.45, decay=0.25), g=0.7)
    mix_into(out, bell(note(22), 0.35, decay=0.25), int(0.1 * FX_RATE), 0.6)
    return out


# ------------------------------------------------------------------ music


def render_music(chords, bpm, bars_per_chord=1, arp="pluck", arp_pattern=(0, 1, 2, 1, 0, 1, 2, 3),
                 bass="sine", drums=False, pad_cutoff=1100, brightness=0.4, rate=LOOP_RATE):
    """A looping track: a soft pad holding each chord, a bass note per chord, an arpeggio of
    eighth notes over the chord and optional drums. `chords` are semitone lists relative to A4.
    Notes that ring past the end wrap around to the start, so the loop is seamless."""
    beat = 60.0 / bpm
    chord_secs = 4 * beat * bars_per_chord
    total = int(len(chords) * chord_secs * rate)
    out = [0.0] * total

    for c, chord in enumerate(chords):
        start = int(c * chord_secs * rate)
        n = int(chord_secs * rate)
        # Pad: two slightly detuned saws per chord note, softened by a low-pass.
        pad = [0.0] * (n + int(0.6 * rate))
        for semis in chord:
            for detune in (-0.12, 0.12):
                mix_into(pad, osc(note(semis - 12 + detune), len(pad) / rate, rate, "saw", rng.random()), g=0.12)
        pad = lowpass(lowpass(pad, pad_cutoff, rate), pad_cutoff, rate)
        pad = mul(pad, env_adsr(len(pad), 0.4, 0.6, rate))
        mix_into(out, pad, start, wrap=True)

        # Bass on the chord's root, two octaves down, re-struck every bar.
        for bar in range(bars_per_chord):
            for hit in ((0, 1.0), (2.5, 0.6)) if drums else ((0, 1.0),):
                length = 4 * beat - hit[0] * beat if not drums else beat * 1.2
                bn = int(length * rate)
                b = osc(note(chord[0] - 24), length, rate, "tri" if bass == "tri" else "sine")
                if bass == "square":
                    b = lowpass(osc(note(chord[0] - 24), length, rate, "square"), 500, rate)
                mix_into(out, mul(b, env_adsr(bn, 0.01, min(0.3, length / 2), rate)),
                         start + int((bar * 4 + hit[0]) * beat * rate), 0.35 * hit[1], wrap=True)

        # Arpeggio: eighth notes over the chord tones (one octave up for the 4th step).
        steps = 8 * bars_per_chord
        tones = list(chord) + [chord[0] + 12]
        for s in range(steps):
            idx = arp_pattern[s % len(arp_pattern)]
            semis = tones[idx % len(tones)]
            at = start + int(s * beat / 2 * rate)
            if arp == "pluck":
                tone = pluck(note(semis), beat * 1.5, rate, brightness)
            elif arp == "bell":
                tone = bell(note(semis + 12), beat * 2.5, rate, decay=0.5)
            else:  # soft flute-like triangle
                ln = beat * 0.9
                tone = mul(osc(note(semis), ln, rate, "tri"), env_adsr(int(ln * rate), 0.03, 0.2, rate))
            mix_into(out, tone, at, 0.22, wrap=True)

    if drums:
        beats = int(round(total / (beat * rate)))
        for k in range(beats):
            at = int(k * beat * rate)
            kick_n = int(0.18 * rate)
            kick = mul(osc(lambda t: 120 * math.exp(-t * 18) + 40, 0.18, rate), env_decay(kick_n, 0.06, rate))
            mix_into(out, kick, at, 0.6, wrap=True)
            if k % 2 == 1:  # a soft snare on 2 and 4
                sn = int(0.15 * rate)
                snare = mul(highpass(noise(sn), 1200, rate), env_decay(sn, 0.04, rate))
                mix_into(out, snare, at, 0.25, wrap=True)
            hat_n = int(0.04 * rate)
            hat = mul(highpass(noise(hat_n), 3000, rate), env_decay(hat_n, 0.01, rate))
            mix_into(out, hat, at + int(beat / 2 * rate), 0.12, wrap=True)
    return out


def music(name, samples):
    write_wav(f"music/{name}.wav", normalize(samples, 0.8), LOOP_RATE)


# ------------------------------------------------------------------ ambience loops


def slow_wobble(n, cycles, depth, rate=LOOP_RATE, phase=0.0):
    """Amplitude modulation with a whole number of `cycles` per loop (so it loops)."""
    return [1.0 - depth + depth * 0.5 * (1 + math.sin(TAU * (cycles * i / n + phase))) for i in range(n)]


def ambience_verdant(seconds=8.0, rate=LOOP_RATE):
    n = int(seconds * rate)
    breeze = circular(lowpass, noise(n), 500, rate)
    out = mul(breeze, slow_wobble(n, 2, 0.6, rate))
    out = gain(normalize(out, 0.4), 1.0)
    for _ in range(4):  # birds: quick chirps in short trills
        at = rng.randint(0, n - 1)
        base = rng.uniform(2000, 3200)
        for k in range(rng.randint(2, 4)):
            ln = 0.07
            chirp = osc(lambda t, b=base: b + 1800 * math.sin(math.pi * t / ln), ln, rate)
            chirp = mul(chirp, env_adsr(int(ln * rate), 0.01, 0.03, rate))
            mix_into(out, chirp, at + int(k * 0.11 * rate), 0.18, wrap=True)
    return out


def ambience_frost(seconds=8.0, rate=LOOP_RATE):
    n = int(seconds * rate)
    howl = circular(lambda x, r: lowpass(highpass(x, 250, r), lambda i: 600 + 500 * math.sin(TAU * 2 * i / n), r), noise(n), rate)
    out = mul(howl, slow_wobble(n, 3, 0.7, rate, 0.25))
    out = normalize(out, 0.45)
    for _ in range(6):  # drips in the caves
        at = rng.randint(0, n - 1)
        f = rng.uniform(900, 1600)
        ln = 0.25
        drip = mul(osc(lambda t, f=f: f * (1 + 2 * t), ln, rate), env_decay(int(ln * rate), 0.04, rate))
        mix_into(out, drip, at, 0.25, wrap=True)
    return out


def ambience_tower(seconds=8.0, rate=LOOP_RATE):
    n = int(seconds * rate)
    rumble = circular(lowpass, noise(n), 180, rate)
    rumble = circular(lowpass, rumble, 180, rate)
    out = normalize(mul(rumble, slow_wobble(n, 1, 0.5, rate)), 0.5)
    whistle = circular(lambda x, r: bandpass(x, 700, 1100, r), noise(n), rate)
    mix_into(out, mul(normalize(whistle, 0.15), slow_wobble(n, 2, 1.0, rate, 0.5)))
    return out


def ambience_cauldron(seconds=4.0, rate=LOOP_RATE):
    n = int(seconds * rate)
    out = gain(normalize(circular(lowpass, noise(n), 250, rate), 1.0), 0.25)
    for _ in range(18):
        f0 = rng.uniform(180, 420)
        ln = rng.uniform(0.05, 0.12)
        pop = mul(osc(lambda t, f0=f0: f0 * (1 + 10 * t), ln, rate), env_decay(int(ln * rate), ln / 3, rate))
        mix_into(out, pop, rng.randint(0, n - 1), rng.uniform(0.3, 0.7), wrap=True)
    return out


def ambience_campfire(seconds=4.0, rate=LOOP_RATE):
    n = int(seconds * rate)
    roar = circular(lowpass, noise(n), 350, rate)
    out = gain(normalize(mul(roar, slow_wobble(n, 3, 0.4, rate)), 1.0), 0.35)
    for _ in range(45):  # crackles
        ln = rng.randint(10, 40)
        crack = mul(highpass(noise(ln), 1500, rate), env_decay(ln, 0.002, rate))
        mix_into(out, crack, rng.randint(0, n - 1), rng.uniform(0.2, 1.0), wrap=True)
    return out


def ambience_water(seconds=4.0, rate=LOOP_RATE):
    n = int(seconds * rate)
    flow = circular(lambda x, r: bandpass(x, 400, 2200, r), noise(n), rate)
    out = mul(normalize(flow, 0.5), slow_wobble(n, 4, 0.3, rate))
    for _ in range(14):  # gurgles
        f0 = rng.uniform(300, 700)
        ln = rng.uniform(0.04, 0.1)
        g = mul(osc(lambda t, f0=f0: f0 * (1 + 6 * t), ln, rate), env_decay(int(ln * rate), ln / 3, rate))
        mix_into(out, g, rng.randint(0, n - 1), 0.3, wrap=True)
    return out


def ambience_rune_hum(seconds=4.0, rate=LOOP_RATE):
    n = int(seconds * rate)
    # 110 Hz and 165.5 Hz: whole numbers of cycles in 4 s, so the loop is seamless; the slow
    # beating between 165 and 165.5 Hz makes it shimmer.
    out = [0.0] * n
    for f, a in ((110.0, 0.5), (165.0, 0.25), (165.5, 0.25), (220.0, 0.1)):
        mix_into(out, osc(f, seconds, rate), g=a)
    return mul(out, slow_wobble(n, 1, 0.3, rate))


def ambience(name, samples):
    write_wav(f"ambience/{name}.wav", normalize(samples, 0.8), LOOP_RATE)


# ------------------------------------------------------------------ main


def variations(name, recipe, count, writer=fx):
    for k in range(1, count + 1):
        writer(f"{name}_{k}", recipe())


def main():
    # Footsteps (several variations each: one is picked at random every step).
    variations("footstep_ground", footstep_ground, 4)
    variations("footstep_grass", footstep_grass, 4)
    variations("footstep_snow", footstep_snow, 4)
    variations("footstep_wood", footstep_wood, 3)
    variations("footstep_splash", footstep_splash, 3)

    # Combat.
    variations("swing", swing, 3)
    variations("staff_attack", staff_attack, 2)
    variations("hit_melee", hit_melee, 3)
    variations("hit_spell", hit_spell, 2)
    fx("damage_tick", damage_tick())
    variations("player_hurt", player_hurt, 2)
    variations("monster_attack", monster_attack, 2)
    variations("monster_hurt", monster_hurt, 2)
    variations("monster_death", monster_death, 2)
    fx("player_death", player_death())
    variations("spell_cast", spell_cast, 2)

    # Items.
    variations("potion_drink", potion_drink, 2)
    fx("potion_throw", potion_throw())
    variations("potion_shatter", potion_shatter, 2)
    variations("food_eat", food_eat, 2)
    fx("tool_use", tool_use())
    variations("pickup", pickup, 2)
    variations("coins", coins, 2)
    fx("chest_open", chest_open())

    # Notifications and stings.
    fx("level_up", level_up())
    fx("potion_identified", potion_identified())
    fx("ability_learned", ability_learned())
    fx("sting_victory", sting_victory())
    fx("sting_defeat", sting_defeat())

    # UI.
    ui("click", ui_click())
    ui("hover", ui_hover(), 0.6)
    ui("window_open", ui_swish(True))
    ui("window_close", ui_swish(False))
    ui("error", ui_error())
    ui("notification", ui_notification())

    # Music (A4 = 0; chords as semitone lists).
    music("hub", render_music([(3, 7, 10), (-2, 2, 5), (0, 3, 7), (-4, 0, 3)], 76, arp="flute",
                              arp_pattern=(0, 2, 1, 3, 2, 1, 0, 1)))
    music("city", render_music([(-2, 2, 5), (3, 7, 10), (0, 3, 7), (5, 8, 12)], 96, arp="pluck",
                               bass="tri", brightness=0.6))
    music("verdant_ruins", render_music([(-7, -3, 0), (-2, 2, 5), (-5, -1, 2), (-7, -3, 0)], 84,
                                        arp="flute", arp_pattern=(0, 1, 2, 3, 2, 1, 2, 1)))
    music("frost_caverns", render_music([(0, 3, 7), (-4, 0, 3), (-7, -4, 0), (-5, -2, 2)], 66,
                                        arp="bell", arp_pattern=(0, 2, 3, 1), pad_cutoff=900))
    music("tower_arena", render_music([(0, 3, 7), (0, 3, 7), (-4, 0, 3), (-2, 2, 5)], 118,
                                      arp="pluck", bass="square", drums=True, brightness=0.3,
                                      arp_pattern=(0, 0, 1, 0, 2, 0, 1, 3)))
    music("boss_fury", render_music([(0, 3, 6), (1, 4, 8), (0, 3, 6), (-2, 1, 5)], 140,
                                    arp="pluck", bass="square", drums=True, brightness=0.7,
                                    arp_pattern=(0, 1, 2, 3, 2, 1, 0, 3), pad_cutoff=1500))

    # Ambience loops: biome beds and placed sources.
    ambience("verdant_ruins", ambience_verdant())
    ambience("frost_caverns", ambience_frost())
    ambience("tower_wind", ambience_tower())
    ambience("cauldron", ambience_cauldron())
    ambience("campfire", ambience_campfire())
    ambience("water", ambience_water())
    ambience("rune_hum", ambience_rune_hum())

    total = 0
    for folder, _, files in os.walk(ROOT):
        for f in files:
            if f.endswith(".wav"):
                total += os.path.getsize(os.path.join(folder, f))
    print(f"wrote placeholder sounds to {os.path.normpath(ROOT)} ({total / 1024 / 1024:.2f} MB)")


if __name__ == "__main__":
    main()
