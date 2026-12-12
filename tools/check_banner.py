"""Render an AstralWallet check as a JPEG on stdout."""
from pathlib import Path
import re
import sys

from PIL import Image, ImageDraw, ImageFont


ROOT = Path(__file__).resolve().parent.parent
FONT_DIR = Path("/usr/share/fonts/truetype/dejavu")
WIDTH, HEIGHT = 1100, 540


def font(size, bold=False):
    name = "DejaVuSans-Bold.ttf" if bold else "DejaVuSans.ttf"
    return ImageFont.truetype(str(FONT_DIR / name), size)


def render(amount):
    if not re.fullmatch(r"[0-9]{1,13}(?:\.[0-9]{1,6})?", amount):
        raise ValueError("Invalid USDT amount")

    card = Image.new("RGB", (WIDTH, HEIGHT), "#0e0e13")
    draw = ImageDraw.Draw(card)
    draw.rounded_rectangle((22, 22, WIDTH - 22, HEIGHT - 22), radius=38,
                           fill="#14141c", outline="#2a2a37", width=2)
    orbit = Image.new("RGBA", card.size)
    orbit_draw = ImageDraw.Draw(orbit)
    for radius, color in ((259, "#23243a"), (218, "#292946"), (177, "#303050")):
        orbit_draw.ellipse((1016 - radius, 275 - radius, 1016 + radius, 275 + radius), outline=color, width=2)
    card.paste(orbit, mask=orbit.getchannel("A"))

    with Image.open(ROOT / "assets/avatar.png") as avatar:
        logo = avatar.convert("RGB").crop((135, 316, 892, 708))
    logo.thumbnail((62, 33), Image.Resampling.LANCZOS)
    logo_mask = logo.convert("L").point(lambda shade: max(0, min(255, (shade - 20) * 255 // 220)))
    card.paste("#fbfbff", (75, 66), logo_mask)

    draw = ImageDraw.Draw(card)
    draw.text((153, 65), "AstralWallet", font=font(29, True), fill="#f3f3fb")
    draw.rounded_rectangle((830, 58, 1025, 105), radius=23, fill="#242436")
    draw.text((927, 82), "ЧЕК TON", anchor="mm", font=font(18, True), fill="#c5c3e7")
    draw.text((77, 163), "КРИПТОЧЕК", font=font(24, True), fill="#a9a6dc")

    amount_font = font(116, True)
    for size in range(116, 38, -3):
        amount_font = font(size, True)
        if draw.textlength(amount, font=amount_font) <= 870:
            break
    draw.text((72, 218), amount, font=amount_font, fill="#f7f6ff")
    draw.text((79, 375), "USDT", font=font(46, True), fill="#74e3be")
    draw.line((78, 455, 1022, 455), fill="#37374c", width=2)
    draw.text((79, 475), "СЕТЬ TON", font=font(21, True), fill="#c5c3d4")
    return card


if __name__ == "__main__":
    render(sys.argv[1]).save(sys.stdout.buffer, format="JPEG", quality=94, optimize=True)
