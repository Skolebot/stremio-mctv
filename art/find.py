import requests, io, base64, time, json, sys
from PIL import Image, ImageDraw
S = requests.Session(); S.headers['User-Agent'] = 'StremioTVpictures/1.0 (https://github.com/Skolebot/stremio-mctv)'
FILMS = """Big Buck Bunny|Sintel film|Tears of Steel|Elephants Dream|Cosmos Laundromat|Spring Blender open movie|Sprite Fright|Charge Blender open movie|Agent 327 Barbershop|Caminandes|Coffee Run Blender|Wing It Blender open movie|Night of the Living Dead 1968|Nosferatu 1922 film|Metropolis 1927 film|Cabinet of Dr. Caligari|Charade 1963 film|The General 1926 film|Voyage dans la lune Melies|Phantom of the Opera 1925 film|House on Haunted Hill 1959|Safety Last 1923|Sherlock Jr. 1924|His Girl Friday|The Lost World 1925 film|Carnival of Souls 1962|Detour 1945 film|Thief of Bagdad 1924|Haxan 1922|The Kid 1921 film|Plan 9 from Outer Space|Hitch-Hiker 1953 film|Little Shop of Horrors 1960|Gulliver's Travels 1939 film""".split('|')
api = 'https://commons.wikimedia.org/w/api.php'; free = ('public domain', 'cc by', 'cc0', 'pd', 'no restrictions')
rows = []
for n, film in enumerate(FILMS):
    seen = {}
    for q in (film + ' poster', film):
        for t in range(3):
            r = S.get(api, params=dict(action='query', format='json', generator='search', gsrnamespace=6, gsrlimit=16, gsrsearch=q + ' filetype:bitmap', prop='imageinfo', iiprop='url|size|extmetadata', iiurlwidth=330, iiextmetadatafilter='LicenseShortName|Artist'), timeout=30)
            if r.ok: break
            time.sleep(4)
        for p in sorted((r.json().get('query') or {}).get('pages', {}).values(), key=lambda p: p['index']):
            i = p['imageinfo'][0]; lic = i['extmetadata'].get('LicenseShortName', {}).get('value', '?')
            if i['width'] >= 500 and any(lic.lower().startswith(f) for f in free): seen.setdefault(p['title'], (i, lic))
        time.sleep(.3)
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
