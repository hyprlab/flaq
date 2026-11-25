"""Image uploads: their size, and a small WebP preview stored next to them,
encrypted like the original. Animated images keep no preview, so they still
move in the message list."""

import io

from . import storage
from .models import File

THUMB_EDGE = 720
MAX_DECODE_BYTES = 60 * 1024 * 1024
# Decoding is width x height x 4 bytes whatever the file's size: past this an
# image is described but shown from the original rather than decoded here.
MAX_PIXELS = 50_000_000
ROTATED = {5, 6, 7, 8}  # EXIF orientations that swap width and height


def thumb_size(f: File) -> int:
    """The stored preview's plaintext length, worked out from the length of
    its encrypted file: each chunk adds a 16-byte tag."""
    stored = storage._path(f.storage_key, ".thumb").stat().st_size - storage.HEADER
    chunks = max(1, -(-stored // (storage.CHUNK + storage.TAG)))
    return stored - chunks * storage.TAG


def _upright_size(img) -> tuple[int, int]:
    w, h = img.size
    return (h, w) if img.getexif().get(0x0112) in ROTATED else (w, h)


def _preview(img) -> bytes:
    from PIL import Image, ImageOps

    img.draft("RGB", (THUMB_EDGE, THUMB_EDGE))  # JPEG decodes at a fraction of full size
    img = ImageOps.exif_transpose(img)
    img.thumbnail((THUMB_EDGE, THUMB_EDGE), Image.LANCZOS)
    alpha = img.mode in ("RGBA", "LA", "PA") or "transparency" in img.info
    out = io.BytesIO()
    img.convert("RGBA" if alpha else "RGB").save(out, "WEBP", quality=82)
    return out.getvalue()


def describe(f: File) -> None:
    """Read the stored image back, note its size, and store a preview."""
    from PIL import Image

    if f.size > MAX_DECODE_BYTES:
        return
    try:
        img = Image.open(io.BytesIO(storage.read_all(f.storage_key, f.size)))
        f.width, f.height = _upright_size(img)
        if getattr(img, "is_animated", False) or f.width * f.height > MAX_PIXELS:
            return
        storage.write_bytes(_preview(img), f.storage_key, ".thumb")
        f.has_thumb = True
    except Exception:
        f.kind = "file"  # not an image Pillow can read: offered as a download
