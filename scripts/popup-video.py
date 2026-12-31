#!/usr/bin/env python3
"""Turns a looping video of a pair and its case, on a magenta background, into
the views the case popup plays in place of its own model.

    scripts/popup-video.py VIDEO ~/.local/share/cymba/popup/2024

The directory is named after the model's product id, in hex: 2014 and 2024 are
the AirPods Pro 2, 2027 the AirPods Pro 3. Needs ffmpeg and numpy. The video is
not part of Cymba: use one you may use, and do not pass its views on.
"""

import pathlib
import subprocess
import sys

import numpy as np

WIDTH, HEIGHT = 896, 448
# The rows the popup shows.
TOP, ROWS = 56, 320


def blur(image, radius):
    """A box blur over the last two axes' neighbours, edges repeated."""
    for axis in (0, 1):
        pad = [(0, 0)] * image.ndim
        pad[axis] = (radius + 1, radius)
        total = np.cumsum(np.pad(image, pad, mode="edge"), axis=axis, dtype=np.float32)
        size = 2 * radius + 1
        after = np.take(total, range(size, total.shape[axis]), axis=axis)
        before = np.take(total, range(total.shape[axis] - size), axis=axis)
        image = (after - before) / size
    return image


def cut_out(frame):
    """The frame's picture without the background. What it shows is neutral but
    for the case's light, so a pixel's red and blue over its green are the
    background's share of it."""
    frame = frame.astype(np.float32)
    red, green, blue = frame[..., 0], frame[..., 1], frame[..., 2]
    alpha = 1 - ((red + blue) / 2 - green) / 253.5
    alpha = np.clip((alpha - 0.06) / 0.88, 0, 1)
    solid = (alpha >= 1).astype(np.float32)
    light = np.clip((green - np.maximum(red, blue) - 24) / 24, 0, 1)[..., None]
    grey = (0.3 * red + 0.59 * green + 0.11 * blue)[..., None]
    color = grey * (1 - light) + frame * light
    # An edge takes its color from the solid picture beside it.
    near = blur(solid, 3)[..., None]
    beside = blur(color * solid[..., None], 3) / np.maximum(near, 1e-3)
    color = np.where(solid[..., None] > 0, color, beside)
    alpha = np.where(near[..., 0] > 0.01, alpha, 0)
    return color, alpha


def main():
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    video, target = sys.argv[1], pathlib.Path(sys.argv[2])
    raw = subprocess.run(
        ["ffmpeg", "-v", "error", "-i", video, "-vf", f"scale={WIDTH}:{HEIGHT}"]
        + ["-r", "60", "-f", "rawvideo", "-pix_fmt", "rgb24", "-"],
        stdout=subprocess.PIPE,
        check=True,
    ).stdout
    frames = np.frombuffer(raw, np.uint8).reshape(-1, HEIGHT, WIDTH, 3)[:, TOP : TOP + ROWS]
    if not len(frames):
        sys.exit("the video has no pictures")
    cut = [cut_out(frame) for frame in frames[:: max(1, len(frames) // 12)]]
    level = max(np.percentile(color[alpha >= 1], 98) for color, alpha in cut)
    target.mkdir(parents=True, exist_ok=True)
    writer = subprocess.Popen(
        ["ffmpeg", "-v", "error", "-y", "-f", "rawvideo", "-pix_fmt", "rgba"]
        + ["-s", f"{WIDTH}x{ROWS}", "-i", "-", "-pred", "mixed", str(target / "%03d.png")],
        stdin=subprocess.PIPE,
    )
    for frame in frames:
        color, alpha = cut_out(frame)
        # The brightest plastic is white on the white card, as on the phone.
        color = np.clip(color * (244 / level), 0, 255)
        picture = np.concatenate([color, alpha[..., None] * 255], axis=-1)
        writer.stdin.write((picture + 0.5).astype(np.uint8).tobytes())
    writer.stdin.close()
    if writer.wait():
        sys.exit("ffmpeg could not write the views")
    print(f"{len(frames)} views in {target}")


if __name__ == "__main__":
    main()
