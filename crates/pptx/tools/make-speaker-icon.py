# Regenerates crates/pptx/src/speaker.png, the speaker icon written as the picture of a sound
# clip that has no poster of its own (what PowerPoint shows for the clip). Same shape and blue as
# the glyph DeckCraft draws (crates/render/src/paint.rs media_glyph), drawn 8x larger and scaled
# down, then reduced to 16 colours. Usage: python3 make-speaker-icon.py crates/pptx/src/speaker.png
import math, io, sys
from PIL import Image, ImageDraw
S=96; SS=8; N=S*SS
img=Image.new("RGBA",(N,N),(0,0,0,0)); d=ImageDraw.Draw(img)
k=N/48.0; cx=cy=N/2
col=(0x2E,0x6F,0xD8,255)
poly=[(cx-14*k,cy-6*k),(cx-6*k,cy-6*k),(cx+4*k,cy-15*k),(cx+4*k,cy+15*k),(cx-6*k,cy+6*k),(cx-14*k,cy+6*k)]
d.polygon(poly,fill=col)
w=2.5*k
for r in (9,15):
    ax=cx+4*k; R=r*k
    steps=200
    for i in range(steps+1):
        a=-0.8+1.6*i/steps
        x=ax+R*math.cos(a); y=cy+R*math.sin(a)
        d.ellipse((x-w/2,y-w/2,x+w/2,y+w/2),fill=col)
img=img.resize((S,S),Image.LANCZOS).quantize(16, method=Image.Quantize.FASTOCTREE)
b=io.BytesIO(); img.save(b,"PNG",optimize=True); data=b.getvalue()
open(sys.argv[1],"wb").write(data); print(len(data))
