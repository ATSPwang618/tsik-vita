"""Switch language tables and the Vita JA/ZC font and menu assets."""
import hashlib
import io
import struct

from PIL import Image, ImageDraw, ImageFont

KEEP = (0, 2)


def file_sha(path):
    with path.open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def commit(path, data):
    path.parent.mkdir(parents=True, exist_ok=True)
    temp = path.with_name(path.name + '.partial')
    temp.write_bytes(data); temp.replace(path)

def png_kimg(image, logical, encoding=7):
    out = io.BytesIO(); image.save(out, 'PNG', optimize=True, compress_level=6)
    payload = out.getvalue()
    return struct.pack('<4s7I', b'KIMG', 1, *logical, *image.size, encoding, len(payload)) + payload

def unpack_mzp(data):
    assert data[:6] == b'mrgd00'
    count, = struct.unpack_from('<H',data,6); base = 8+count*8; out=[]
    for i in range(count):
        sector, off, sectors, low = struct.unpack_from('<4H',data,8+i*8)
        start = base+(sector<<11)+(off&4095)+((off>>12)<<27)
        size = low if sectors == 0 else ((sectors-1)//32)*65536+low
        assert start+size <= len(data)
        out.append(data[start:start+size])
    return out

def pack_mzp(blocks):
    header = bytearray(b'mrgd00'+struct.pack('<H',len(blocks))+bytes(len(blocks)*8)); payload=bytearray()
    for i, block in enumerate(blocks):
        off, size = len(payload), len(block); large,low=divmod(size,65536)
        assert off < 134217728 and size < 134217728
        struct.pack_into('<4H',header,8+i*8,off//2048,off%2048,large*32+1 if large else 0,low)
        payload.extend(block)
    out=bytes(header+payload); assert unpack_mzp(out) == blocks
    return out

def select_script(raw):
    blocks=unpack_mzp(raw); assert len(blocks)==10
    return pack_mzp([blocks[2*k+j] for k in KEEP for j in (0,1)])

def sysmes_rows(raw):
    languages,count=struct.unpack_from('<II',raw); out=[]
    for slot in range(languages):
        table,=struct.unpack_from('<Q',raw,16+8*slot); rows=[]
        for i in range(count):
            off,=struct.unpack_from('<Q',raw,table+8*i); rows.append(raw[off:raw.index(0,off)])
        out.append(rows)
    return out

def pack_sysmes(header, rows):
    n,count=len(rows),len(rows[0]);out=bytearray(header[:16]+bytes(n*8+n*count*8))
    struct.pack_into('<II',out,0,n,count)
    for slot, row in enumerate(rows):
        assert len(row)==count
        table=16+n*8+slot*count*8;struct.pack_into('<Q',out,16+slot*8,table)
        for i,value in enumerate(row):
            struct.pack_into('<Q',out,table+8*i,len(out));out.extend(value+b'\0')
    return bytes(out)

def select_sysmes(raw):
    rows=sysmes_rows(raw);assert len(rows)==4
    out=pack_sysmes(raw,[rows[i] for i in KEEP]);assert sysmes_rows(out)==[rows[i] for i in KEEP]
    return out

def select_guide(raw):
    count,=struct.unpack_from('<H',raw)
    assert len(raw)>=8+count*8*4
    return raw[:8]+b''.join(raw[8+i*count*8:8+(i+1)*count*8] for i in KEEP)

def language_plate(raw, font_path):
    # Three original states, 256 px apart; two rows 88 px apart. Both atlases
    # deliberately show the same self-named language labels in the new font.
    assert struct.unpack_from('<4I',raw,8)==(760,344,760,344)
    im=Image.new('RGBA',(760,168));draw=ImageDraw.Draw(im);font=ImageFont.truetype(str(font_path),42)
    for row,text in enumerate(('简体中文','日本語')):
        for col,color in enumerate(((255,255,255,255),(0,220,255,255),(130,255,255,255))):
            x,y=col*256,row*88
            draw.ellipse((x+15,y+34,x+27,y+46),outline=color,width=2)
            draw.text((x+40,y+40),text,font=font,anchor='lm',fill=color)
    return png_kimg(im,im.size)

def make_fonts(source, output, primary):
    from fontTools import subset
    from fontTools.ttLib import TTFont
    main=TTFont(primary);fallback_source=source/'zc/arshanghaisonggbpro_lt.otf'
    options=subset.Options();options.recalc_timestamp=False
    fallback=subset.load_font(str(fallback_source),options)
    sub=subset.Subsetter(options=options);sub.populate(unicodes=[0x55de,0x89cd]);sub.subset(fallback)
    buffer=io.BytesIO();subset.save_font(fallback,buffer,options)
    commit(output/'fonts/main.ttf',primary.read_bytes());commit(output/'fonts/fallback.otf',buffer.getvalue())
    assert set(TTFont(output/'fonts/fallback.otf').getBestCmap())=={0x55de,0x89cd}
    return dict(primary=dict(path='fonts/main.ttf',sha256=file_sha(primary),bytes=primary.stat().st_size,
        internal_name=main['name'].getDebugName(1)),fallback=dict(path='fonts/fallback.otf',codepoints=['U+55DE','U+89CD'],
        source_sha256=file_sha(fallback_source),bytes=len(buffer.getvalue()),sha256=file_sha(output/'fonts/fallback.otf')))
