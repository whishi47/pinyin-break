from PIL import Image, ImageDraw

icon = Image.new("RGBA", (256, 256))
draw = ImageDraw.Draw(icon)
draw.rounded_rectangle((11, 11, 245, 245), radius=53, fill="#1E694C")
for row in range(3):
    for column in range(4):
        x = 50 + column * 41
        y = 63 + row * 35
        color = "#F8F7F0" if (row, column) != (1, 2) else "#AEE0A8"
        draw.rounded_rectangle((x, y, x + 31, y + 25), radius=6, fill=color)
draw.rounded_rectangle((77, 172, 179, 191), radius=7, fill="#AEE0A8")
icon.save("PinyinBreak.ico", sizes=[(16, 16), (24, 24), (32, 32), (48, 48), (64, 64), (128, 128), (256, 256)])
