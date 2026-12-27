"""Build the Windows icon atlas from the repository's original app artwork."""

from pathlib import Path
from PIL import Image

ROOT = Path(__file__).resolve().parents[1]
source = Image.open(ROOT / "Resources/AppIcon-v1.png").convert("RGBA")
side = min(source.size)
left = (source.width - side) // 2
top = (source.height - side) // 2
source = source.crop((left, top, left + side, top + side))
sizes = [16, 20, 24, 32, 40, 48, 64, 128, 256]
images = [source.resize((size, size), Image.Resampling.LANCZOS) for size in sizes]
images[-1].save(
    ROOT / "Resources/AppIcon-v1.ico",
    format="ICO",
    sizes=[(size, size) for size in sizes],
    append_images=images[:-1],
)
