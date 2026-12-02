#!/usr/bin/env python3
"""Regenerate Doc4Me PNG/ICO/ICNS/TIFF and presentation frames for documentation screenshots.

Needs rsvg-convert, Pillow>=12, ds_store==1.3.3, mac_alias==2.2.3.
Run: python3 packaging/regenerate-artwork.py
Original screenshot pixels and pointer click positions are preserved.
"""
import importlib.util
import io
import struct
import subprocess
import xml.etree.ElementTree as ET
from pathlib import Path
from PIL import Image, PngImagePlugin

ROOT = Path(__file__).resolve().parents[1]
ICON = ROOT / "assets/app-icon"
DOCS = ROOT / "docs/images"
DMG = ROOT / "packaging/macos/dmg"
ID = "io.github.chatraweechai.doc4me"
SIZES = (16, 24, 32, 48, 64, 128, 256, 512)
ICO_SIZES = (16, 20, 24, 32, 40, 48, 64, 128, 256)
SLOTS = {"icp4":16,"icp5":32,"ic11":32,"icp6":64,"ic12":64,"ic07":128,
         "ic08":256,"ic13":256,"ic09":512,"ic14":512,"ic10":1024}
BLUE, INK, SOFT, LIGHT = "#3B5BDB", "#242424", "#DDE3F8", "#7A93F0"

def render(svg, width):
    data = subprocess.check_output(["rsvg-convert", "-w", str(width)], input=svg.encode())
    with Image.open(io.BytesIO(data)) as im:
        return im.convert("RGBA")

def png(im):
    buf = io.BytesIO()
    im.save(buf, "PNG", optimize=True)
    return buf.getvalue()

def write_ico(path, frames):
    offset = 6 + 16 * len(ICO_SIZES)
    entries, payload = [], []
    for n in ICO_SIZES:
        im = frames[n]
        if n == 256:
            data = png(im)
        else:
            flip = im.transpose(Image.Transpose.FLIP_TOP_BOTTOM)
            pixels = flip.tobytes("raw","BGRA")
            stride = ((n + 31) // 32) * 4
            mask = bytearray(stride*n)
            for y in range(n):
                for x in range(n):
                    if flip.getpixel((x,y))[3] == 0:
                        mask[y*stride+x//8] |= 0x80 >> (x%8)
            data = struct.pack("<IiiHHIIiiII",40,n,n*2,1,32,0,len(pixels)+len(mask),0,0,0,0)+pixels+mask
        entries.append(struct.pack("<BBBBHHII",n%256,n%256,0,0,1,32,len(data),offset))
        payload.append(data)
        offset += len(data)
    path.write_bytes(struct.pack("<HHH",0,1,len(entries))+b"".join(entries+payload))
    with Image.open(path) as im:
        assert im.ico.sizes()=={(n,n) for n in ICO_SIZES}
        for n in ICO_SIZES:
            frame=im.ico.getimage((n,n)).convert("RGBA")
            assert frame.size==(n,n) and frame.getpixel((0,0))[3]==0

def write_icns(path, frames):
    chunks=[]
    for tag,n in SLOTS.items():
        data=png(frames[n])
        chunks.append(tag.encode("ascii")+struct.pack(">I",len(data)+8)+data)
    payload=b"".join(chunks)
    path.write_bytes(b"icns"+struct.pack(">I",len(payload)+8)+payload)
    with Image.open(path) as im:
        assert im.size==(1024,1024)
        assert im.convert("RGBA").getpixel((0,0))[3]==0

def arrow(d, fill, stroke, width):
    return f'<path d="{d}" fill="{fill}" stroke="{stroke}" stroke-width="{width}" stroke-linejoin="round" stroke-linecap="round"/>'

def animal(body):
    # The small arrow tip at (6,6) is the existing 2pt click hotspot.
    return body+arrow("M6 6L33 31L22 31L27 41L21 44L16 33L6 42Z", "#FFFFFF", INK, 4)

def pointers():
    # White/black/gold/large retain their names, sizes and original hotspot positions.
    normal="M12 9L61 56L38 56L50 77L39 83L27 62L12 74Z"
    large="M9 6L70 61L44 61L57 84L44 91L29 66L9 81Z"
    variants={}
    for name,d,fill,stroke in [
        ("classic-white",normal,"#FFFFFF",INK),
        ("classic-black",normal,INK,"#FFFFFF"),
        ("gold",normal,"#FFCB2E","#584213"),
        ("big-white",large,"#FFFFFF",INK)]:
        variants[name]=arrow(d,fill,LIGHT,9)+arrow(d,fill,stroke,5)
    eye='<circle cx="53" cy="61" r="3.4" fill="#242424"/><circle cx="73" cy="61" r="3.4" fill="#242424"/>'
    variants["animal-cat"]=animal(
        '<path d="M39 50L37 29L53 41Q63 37 73 41L87 29L87 53" fill="#E9B878" stroke="#2B47B5" stroke-width="4" stroke-linejoin="round"/>'
        '<ellipse cx="63" cy="63" rx="27" ry="24" fill="#E9B878" stroke="#2B47B5" stroke-width="4"/>'
        '<path d="M41 37L48 44L42 48ZM82 37L76 44L82 48Z" fill="#F9D7B7"/>'+eye+
        '<path d="M59 70Q63 73 67 70M63 73Q58 78 54 73M63 73Q68 78 72 73" fill="none" stroke="#242424" stroke-width="2.4" stroke-linecap="round"/>')
    variants["animal-rabbit"]=animal(
        '<path d="M47 49Q34 12 47 9Q60 8 59 44M68 45Q68 9 80 9Q91 12 78 50" fill="#FFFFFF" stroke="#2B47B5" stroke-width="4"/>'
        '<path d="M48 18Q44 20 53 40M79 18Q83 20 74 40" fill="none" stroke="#F3B9C7" stroke-width="5" stroke-linecap="round"/>'
        '<ellipse cx="63" cy="66" rx="25" ry="23" fill="#FFFFFF" stroke="#2B47B5" stroke-width="4"/>'+eye+
        '<circle cx="48" cy="73" r="3" fill="#F3B9C7"/><circle cx="78" cy="73" r="3" fill="#F3B9C7"/>'
        '<path d="M60 71Q63 74 66 71M63 74Q59 79 55 75M63 74Q67 79 71 75" fill="none" stroke="#242424" stroke-width="2" stroke-linecap="round"/>')
    variants["animal-chick"]=animal(
        '<path d="M57 39Q52 30 61 28L65 39" fill="#FFCB2E" stroke="#2B47B5" stroke-width="3.5" stroke-linejoin="round"/>'
        '<ellipse cx="63" cy="64" rx="26" ry="24" fill="#FFDF77" stroke="#2B47B5" stroke-width="4"/>'+eye+
        '<path d="M59 69L67 69L63 75Z" fill="#E28D33" stroke="#242424" stroke-width="1.5"/>'
        '<circle cx="47" cy="72" r="4" fill="#F3B9A0"/><circle cx="79" cy="72" r="4" fill="#F3B9A0"/>')
    variants["animal-elephant"]=animal(
        '<ellipse cx="44" cy="59" rx="15" ry="19" fill="#9CB0F5" stroke="#2B47B5" stroke-width="4"/>'
        '<ellipse cx="80" cy="59" rx="13" ry="19" fill="#9CB0F5" stroke="#2B47B5" stroke-width="4"/>'
        '<ellipse cx="63" cy="59" rx="21" ry="22" fill="#DDE3F8" stroke="#2B47B5" stroke-width="4"/>'
        '<path d="M59 66Q53 82 68 88Q74 91 78 84" fill="none" stroke="#2B47B5" stroke-width="12" stroke-linecap="round"/>'
        '<path d="M59 66Q53 82 68 88Q74 91 78 84" fill="none" stroke="#DDE3F8" stroke-width="5" stroke-linecap="round"/>'
        '<circle cx="53" cy="54" r="3" fill="#242424"/><circle cx="73" cy="54" r="3" fill="#242424"/>')
    for name,body in variants.items():
        im=render(f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 96 96">{body}</svg>',96)
        assert im.size==(96,96) and im.getpixel((95,0))[3]==0
        tip=(9,6) if name=="big-white" else (6,6) if name.startswith("animal-") else (12,9)
        assert im.getpixel(tip)[3]>0
        (ROOT/"assets/pointers"/(name+".png")).write_bytes(png(im))

def screenshot_frame(path):
    # Add a reversible external frame only. Do not recolor, crop or resample UI pixels.
    with Image.open(path) as source:
        source.load()
        info=source.info.copy()
        original=source.convert("RGBA")
    old=info.get("doc4me_frame")
    if old:
        left,top,w,h=map(int,old.split(","))
        assert left>=0 and top>=0 and left+w<=original.width and top+h<=original.height
        original=original.crop((left,top,left+w,top+h))
    w,h=original.size
    pad=max(10,min(20,round(w*.009)))
    top=pad+6
    dark=path.stem.startswith("dark")
    frame=Image.new("RGBA",(w+2*pad,h+top+pad),"#262626" if dark else "#F9F9F9")
    from PIL import ImageDraw
    draw=ImageDraw.Draw(frame)
    draw.rectangle((0,0,frame.width-1,5),fill=BLUE)
    draw.rectangle((pad-1,top-1,pad+w,top+h),outline="#555555" if dark else "#C8C8C8",width=1)
    frame.paste(original,(pad,top))
    assert frame.crop((pad,top,pad+w,top+h)).tobytes()==original.tobytes()
    meta=PngImagePlugin.PngInfo()
    meta.add_text("doc4me_frame",f"{pad},{top},{w},{h}")
    opts={k:info[k] for k in ("icc_profile","dpi") if k in info}
    frame.save(path,"PNG",pnginfo=meta,optimize=True,**opts)

def main():
    svg=(ICON/"doc4me.svg").read_text()
    assert 'viewBox="0 0 512 512"' in svg
    mac=svg.replace('viewBox="0 0 512 512"','viewBox="-62.136 -62.136 636.272 636.272"')
    stable={n:render(svg,n) for n in sorted(set(SIZES+ICO_SIZES+(1024,)))}
    apple={n:render(mac,n) for n in sorted(set(SLOTS.values()))}
    (ICON/"doc4me-1024.png").write_bytes(png(stable[1024]))
    (ICON/"doc4me-macos-512.png").write_bytes(png(apple[512]))
    for n in SIZES:
        (ICON/f"hicolor/{n}x{n}/apps/{ID}.png").write_bytes(png(stable[n]))
    (ICON/f"hicolor/scalable/apps/{ID}.svg").write_text(svg)
    write_ico(ICON/"doc4me.ico",stable)
    write_icns(ICON/"doc4me.icns",apple)
    # Check macOS's original 824/1024 body grid, independent of other platforms.
    x0,y0,x1,y1=apple[1024].getbbox()
    assert abs((x1-x0)-824)<=2 and abs((y1-y0)-824)<=2
    pointers()
    for path in sorted(DOCS.glob("*.png")):
        screenshot_frame(path)
    spec=importlib.util.spec_from_file_location("dmg_generate",DMG/"generate.py")
    mod=importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    # Refresh the two embedded icon instances from the canonical SVG.
    import re
    artwork = svg[svg.index("  <rect"):svg.rindex("</svg>")].strip()
    for path, marker in [(DOCS/"cloud-storage.svg", "translate(24 25) scale(.10546875)"), (DMG/"background.svg", "translate(32 105) scale(.328125)")]:
        raw = path.read_text()
        begin = raw.index("<g transform=\""+marker+"\">")
        opening = raw.index(">",begin)+1
        depth=1
        for m in re.finditer(r"<g(?:\s[^>]*|)>|</g>",raw[opening:]):
            depth += -1 if m.group()=="</g>" else 1
            if depth==0:
                end=opening+m.start()
                break
        else:
            raise ValueError("Unclosed embedded icon: "+str(path))
        path.write_text(raw[:opening]+artwork+raw[end:]) if raw[opening:end].strip()!=artwork else None
    # Embedded SVG paths make the DMG independent of external files and fonts.
    mod.render=lambda svg,width,out:render(Path(svg).read_text(),width).convert("RGB")
    preview=render((DMG/"background.svg").read_text(),660)
    assert any(n>20 and max(c)-min(c)<12 and c[0]>210 for n,c in preview.crop((50,120,182,255)).convert("RGB").getcolors(660*400))
    mod.write_tiff(str(DMG/"background.svg"),str(DMG/"background.tiff"))
    with Image.open(DMG/"background.tiff") as im:
        assert im.n_frames==2 and im.size==(660,400) and im.info["dpi"]==(72,72)
        im.seek(1)
        assert im.size==(1320,800) and im.info["dpi"]==(144,144)
    for path in ROOT.rglob("*.svg"):
        if ".git" not in path.parts:
            ET.parse(path)
    print("Validated Doc4Me icons, eight pointers, screenshot frames, SVGs and two-resolution DMG TIFF.")

if __name__=="__main__":
    main()
