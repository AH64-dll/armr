"""Build the fixed ARMR preview atlas from licensed DejaVu Sans at 24 px.
Font source and redistributable notice: see LICENSES/ARMR-preview-font.txt.
This is a fallback preview face; it does not claim an Android platform theme."""
from pathlib import Path
import sys
from PIL import Image,ImageDraw,ImageFont
root=Path(__file__).resolve().parents[1]/"crates/armr-dex/src"
font=ImageFont.truetype(sys.argv[1],24);widths=[];out=bytearray()
for n in range(32,127):
    c=chr(n);im=Image.new("L",(26,30));ImageDraw.Draw(im).text((0,0),c,font=font,fill=255)
    widths.append(round(font.getlength(c)));out+=im.tobytes()
(root/"text-glyphs.bin").write_bytes(out)
if "--atlas-only" not in sys.argv[2:]:
    (root/"text_glyphs.rs").write_text("// Generated ARMR preview atlas: see LICENSES/ARMR-preview-font.txt.\npub const WIDTHS:[u8;95]=["+','.join(map(str,widths))+"];\n")

