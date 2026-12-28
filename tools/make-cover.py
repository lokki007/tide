"""The picture that stands for Tide where only one is shown: the link on a chat, the head of the page for tips.
Usage: python tools/make-cover.py <the folder of make-world.py> <a picture of take-pictures.py> <out.png> <width> <height> "Title" "Line one|Line two" """
import os, sys
from PIL import Image, ImageDraw, ImageFilter, ImageFont
world, shot, out, W, H, title, lines = sys.argv[1:8]; W, H = int(W), int(H); K = 2; w, h = W * K, H * K
face = lambda s, b=False: ImageFont.truetype("seguisb.ttf" if b else "segoeui.ttf", int(s * K))
def cover(im, w, h): k = max(w / im.width, h / im.height); im = im.resize((round(im.width * k), round(im.height * k)), Image.LANCZOS); x, y = (im.width - w) // 2, (im.height - h) // 2; return im.crop((x, y, x + w, y + h))
def rounded(im, r): m = Image.new("L", im.size, 0); ImageDraw.Draw(m).rounded_rectangle([0, 0, im.width - 1, im.height - 1], r, fill=255); im = im.convert("RGBA"); im.putalpha(m); return im
back = cover(Image.open(os.path.join(world, "wall.bmp")).convert("RGB"), w, h).filter(ImageFilter.GaussianBlur(22 * K)); back = Image.blend(back, Image.new("RGB", (w, h), (8, 20, 26)), 0.62).convert("RGBA")
icon = Image.open(os.path.join(os.path.dirname(os.path.abspath(__file__)), "../docs/icon.png")).convert("RGBA"); d = ImageDraw.Draw(back); wide = W / H > 1.2
if wide:
    ph = int(h * 0.80); p = Image.open(shot).convert("RGB"); p = p.resize((round(p.width * ph / p.height), ph), Image.LANCZOS); x, y = int(w * 0.475), (h - ph) // 2
    dark = Image.new("RGBA", (w, h), (0, 0, 0, 0)); ImageDraw.Draw(dark).rounded_rectangle([x, y + 10 * K, x + p.width, y + ph + 10 * K], 14 * K, fill=(0, 0, 0, 150)); back.alpha_composite(dark.filter(ImageFilter.GaussianBlur(24 * K)))
    p = rounded(p, 12 * K).crop((0, 0, min(p.width, w - x), ph)); back.alpha_composite(p, (x, y)); x, u = int(w * 0.06), H / 720; s = int(92 * u * K); t = [face(56 * u, True), face(24 * u)]
    y = int(h * 0.5 - 134 * u * K); back.alpha_composite(icon.resize((s, s), Image.LANCZOS), (x, y)); d.text((x, y + s + 14 * u * K), title, font=t[0], fill=(240, 244, 242))
    for i, l in enumerate(lines.split("|")): d.text((x, y + s + (102 + i * 34) * u * K), l, font=t[1], fill=(172, 192, 194))
else:
    s = int(w * 0.44); back.alpha_composite(icon.resize((s, s), Image.LANCZOS), ((w - s) // 2, int(h * 0.17))); d.text((w / 2, h * 0.76), title, font=face(W * 0.088, True), fill=(240, 244, 242), anchor="mm")
back.convert("RGB").resize((W, H), Image.LANCZOS).save(out, optimize=True)
