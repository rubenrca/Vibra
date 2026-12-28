#!/usr/bin/env python3
"""Build and read back the installer without launching Finder."""

import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile


def verify_volume(root, layout, background):
    from ds_store import DSStore
    from mac_alias import Alias

    if os.readlink(root / "Applications") != "/Applications":
        raise ValueError("The installer must link to /Applications.")
    image = root / ".background.tiff"
    if image.read_bytes() != background.read_bytes():
        raise ValueError("The installer background changed during packaging.")
    with DSStore.open(str(root / ".DS_Store"), "r") as db:
        window = db["."]["bwsp"]
        icons = db["."]["icvp"]
        bounds = [int(n) for n in re.findall(r"-?\d+", window["WindowBounds"])]
        if (
            bounds != [n for pair in layout["window_rect"] for n in pair]
            or any(window[key] for key in ("ShowToolbar", "ShowStatusBar", "ShowSidebar"))
            or db["."]["icvl"][1] != b"icnv"
            or icons["arrangeBy"] != "none"
            or icons["iconSize"] != layout["icon_size"]
            or icons["textSize"] != layout["text_size"]
            or not icons["labelOnBottom"]
            or icons["backgroundType"] != 2
        ):
            raise ValueError("Finder view settings do not match the installer layout.")
        target = Alias.from_bytes(icons["backgroundImageAlias"]).target
        if target.posix_path != "/.background.tiff" or target.cnid != image.stat().st_ino:
            raise ValueError("The Finder background alias points to the wrong file.")
        for name, point in layout["icon_locations"].items():
            if db[name]["Iloc"] != tuple(point):
                raise ValueError(f"Wrong installer position for {name}.")
    subprocess.run(
        ["codesign", "--verify", "--deep", "--strict", root / "Vibra.app"], check=True
    )


def build(stage, app, output):
    # Use only the hash-checked wheels in this private build directory.
    sys.path.insert(0, str(stage / "lib"))
    import dmgbuild

    background = stage / "Snake.tiff"
    layout = json.loads((stage / "layout.json").read_text())
    dmgbuild.build_dmg(
        str(output),
        "Vibra",
        settings={
            **layout,
            "format": "UDZO",
            "files": [str(app)],
            "symlinks": {"Applications": "/Applications"},
            "icon": str(app / "Contents/Resources/Vibra.icns"),
            "background": str(background),
        },
        lookForHiDPI=False,  # Both densities are already in the TIFF.
    )
    with tempfile.TemporaryDirectory(prefix="vibra-dmg-") as mount:
        subprocess.run(
            ["hdiutil", "attach", "-readonly", "-nobrowse", "-quiet", "-mountpoint", mount, output],
            check=True,
        )
        try:
            verify_volume(Path(mount), layout, background)
        finally:
            subprocess.run(["hdiutil", "detach", "-quiet", mount], check=True)
    print("Verified the Snake layout, background alias, app signature and Applications link.")


if __name__ == "__main__":
    if len(sys.argv) != 4:
        sys.exit("usage: create_dmg.py <staging-directory> <Vibra.app> <output.dmg>")
    build(*(Path(arg).absolute() for arg in sys.argv[1:]))
