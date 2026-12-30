# Loaded by dmgbuild. Coordinates are in Finder points.
import os

app = defines["app"]
format = "UDZO"
size = "180M"
files = [app]
symlinks = {"Applications": "/Applications"}
icon = os.path.join(app, "Contents/Resources/Installer.icns")
background = defines["background"]
window_rect = ((180, 120), (660, 440))
icon_size = 120
text_size = 14
icon_locations = {"interlupe.app": (151, 227), "Applications": (509, 227)}
