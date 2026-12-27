import requests, io, base64, time, json, sys
from PIL import Image, ImageDraw
S = requests.Session(); S.headers['User-Agent'] = 'StremioTVpictures/1.0 (https://github.com/Skolebot/stremio-mctv)'
FILMS = """Big Buck Bunny|Cosmos Laundromat|Sprite Fright|Agent 327|Night of the Living Dead|Metropolis poster 1927|Das Cabinet des Dr. Caligari|Charade 1963|Phantom of the Opera 1925|House on Haunted Hill|Safety Last|His Girl Friday|The Lost World 1925|Carnival of Souls|Detour 1945|Thief of Bagdad 1924|Hitch-Hiker 1953|Little Shop of Horrors|Gulliver Travels 1939|Glass Half Blender|Hero Blender Grease Pencil|Big Buck Bunny screenshot|Metropolis 1927|Nosferatu poster 1922|Mark of Zorro 1920|Gold Rush 1925 Chaplin|Steamboat Bill Jr|Wings 1927 film|Sunrise 1927 film|Dementia 13|Last Man on Earth 1964|Elephants Dream poster""".split('|')
api = 'https://commons.wikimedia.org/w/api.php'; free = ('public domain', 'cc by', 'cc0', 'pd', 'no restrictions')
rows = []
for n, film in enumerate(FILMS):
    seen = {}
    for q in (film, film + ' film poster'):
        for t in range(3):
            r = S.get(api, params=dict(action='query', format='json', generator='search', gsrnamespace=6, gsrlimit=16, gsrsearch=q + ' filetype:bitmap', prop='imageinfo', iiprop='url|size|extmetadata', iiurlwidth=330, maxlag=20, iiextmetadatafilter='LicenseShortName|Artist'), timeout=30)
            if r.ok and 'error' not in r.json(): break
            print('  again', r.status_code, r.text[:80].replace(chr(10), ' ')); time.sleep(8)
        for p in sorted((r.json().get('query') or {}).get('pages', {}).values(), key=lambda p: p['index']):
            i = p['imageinfo'][0]; lic = i['extmetadata'].get('LicenseShortName', {}).get('value', '?')
            if i['width'] >= 500 and any(lic.lower().startswith(f) for f in free): seen.setdefault(p['title'], (i, lic))
        time.sleep(1.2)
    items = list(seen.items())[:16]; row = Image.new('RGB', (1600, 178), (20, 20, 20)); d = ImageDraw.Draw(row); d.text((4, 2), f'{n} {film}', fill=(255, 255, 0)); x = 4
    print(f'FILM {n} {film}')
    for k, (title, (i, lic)) in enumerate(items):
        print(f"  {n}.{k} | {title} | {i['width']}x{i['height']} | {lic}")
        try:
            im = Image.open(io.BytesIO(S.get(i['thumburl'], timeout=30).content)).convert('RGB'); im.thumbnail((240, 150))
            if x + im.width > 1600: continue
            row.paste(im, (x, 24)); d.text((x + 2, 12), str(k), fill=(0, 255, 0)); x += im.width + 4
        except Exception as e: print('   ', e)
        time.sleep(.12)
    rows.append(row)
for s in range(0, len(rows), 9):
    part = rows[s:s + 9]; sheet = Image.new('RGB', (1600, 178 * len(part)))
    for j, r in enumerate(part): sheet.paste(r, (0, 178 * j))
    b = io.BytesIO(); sheet.save(b, 'JPEG', quality=72); t = base64.b64encode(b.getvalue()).decode(); print(f'PIC s{s // 9} {sheet.size}')
    for i in range(0, len(t), 4000): print('P|' + t[i:i + 4000])
    print('END', flush=True)
